import Foundation
import Darwin

/// Result of polling the shared-memory file for one output frame.
enum SHMFrameKind {
    case live(frameSequence: UInt64, timestamp100ns: UInt64, sourceWidth: Int, sourceHeight: Int)
    case standby(reason: String?)
    case reconnecting(reason: String?)
}

/// Read-only mmap reader for `SharedVideoHeader` + triple-buffered YUY2 slots.
///
/// This type performs no locking and is meant to be used from a single serial queue
/// (the camera extension's frame-pump queue). Missing, truncated, recreated, and
/// incompatible files are treated as non-fatal conditions that select the slate.
final class SHMReader {
    private let path: String
    private let expectedFileSize: Int

    private var fd: Int32 = -1
    private var mapped: UnsafeMutableRawPointer?
    private var mappedSize: Int = 0
    private var mappedDevice: dev_t = 0
    private var mappedInode: ino_t = 0

    private var nextOpenAttemptNs: UInt64 = 0
    private var nextIdentityCheckNs: UInt64 = 0
    private(set) var diagnostic: String?

    private let reopenIntervalNs: UInt64 = 250_000_000
    private let identityCheckIntervalNs: UInt64 = 1_000_000_000

    init(path: String = FujiCamConfig.shmPath,
         expectedFileSize: Int = FujiCamConfig.shmTotalBytes) {
        self.path = path
        self.expectedFileSize = expectedFileSize
    }

    deinit {
        closeMappingLocked()
    }

    /// Reads the newest live YUY2 frame into `dst` when the writer is streaming and
    /// the header is valid. Otherwise returns `.standby` or `.reconnecting` without
    /// touching `dst` so the caller can paint the slate.
    ///
    /// - Parameters:
    ///   - dst: Destination pixel-buffer base address.
    ///   - width: Output width in pixels (even).
    ///   - height: Output height in pixels.
    ///   - bytesPerRow: Destination row stride in bytes.
    func fillFrame(into dst: UnsafeMutableRawPointer,
                   width: Int,
                   height: Int,
                   bytesPerRow: Int) -> SHMFrameKind {
        let now = DispatchTime.now().uptimeNanoseconds

        if mapped == nil {
            guard openMappingIfNeededLocked(now: now) else {
                return .standby(reason: diagnostic)
            }
        } else if !mappingStillCurrentLocked(now: now) {
            guard openMappingIfNeededLocked(now: now) else {
                return .standby(reason: diagnostic)
            }
        }

        guard let base = mapped.map({ UnsafeRawPointer($0) }) else {
            diagnostic = "shared memory mapping unavailable"
            return .standby(reason: diagnostic)
        }

        let magic = readU32(base, 0)
        let version = readU32(base, 4)
        let state = readU32(base, 8)

        guard magic == FujiCamConfig.shmMagic else {
            diagnostic = String(format: "invalid shared memory magic 0x%08X (expected 0x%08X)",
                                magic, FujiCamConfig.shmMagic)
            return .standby(reason: diagnostic)
        }
        guard version == FujiCamConfig.shmVersion else {
            diagnostic = "unsupported shared memory version \(version) (expected \(FujiCamConfig.shmVersion))"
            return .standby(reason: diagnostic)
        }

        if state == FujiCamConfig.stateReconnecting {
            diagnostic = nil
            return .reconnecting(reason: nil)
        }
        guard state == FujiCamConfig.stateStreaming else {
            diagnostic = (state == FujiCamConfig.stateStandby) ? nil : "unknown shared memory state \(state)"
            return .standby(reason: diagnostic)
        }

        let writeIndex = readU32(base, 12)
        let frameSequence = readU64(base, 16)
        let timestamp100ns = readU64(base, 24)
        let srcWidthU32 = readU32(base, 32)
        let srcHeightU32 = readU32(base, 36)
        let pixelFormat = readU32(base, 48)

        guard pixelFormat == FujiCamConfig.pixelFormatYUY2 else {
            diagnostic = "unsupported shared memory pixel format \(pixelFormat) (expected YUY2 = 1)"
            return .standby(reason: diagnostic)
        }
        guard srcWidthU32 > 0, srcHeightU32 > 0,
              srcWidthU32 <= FujiCamConfig.shmMaxWidth,
              srcHeightU32 <= FujiCamConfig.shmMaxHeight,
              srcWidthU32 % 2 == 0, srcHeightU32 % 2 == 0 else {
            diagnostic = "invalid shared memory frame size \(srcWidthU32)x\(srcHeightU32)"
            return .standby(reason: diagnostic)
        }
        let srcWidth = Int(srcWidthU32)
        let srcHeight = Int(srcHeightU32)
        guard srcWidth * srcHeight * 2 <= FujiCamConfig.shmSlotBytes else {
            diagnostic = "shared memory frame \(srcWidth)x\(srcHeight) exceeds slot size"
            return .standby(reason: diagnostic)
        }
        guard writeIndex < UInt32(FujiCamConfig.shmNumSlots) else {
            diagnostic = "invalid shared memory write_index \(writeIndex)"
            return .standby(reason: diagnostic)
        }

        // Re-check state just before copying so a concurrent transition to Standby
        // does not get a stale frame presented as live.
        let stateBeforeCopy = readU32(base, 8)
        if stateBeforeCopy == FujiCamConfig.stateReconnecting {
            diagnostic = nil
            return .reconnecting(reason: nil)
        }
        guard stateBeforeCopy == FujiCamConfig.stateStreaming else {
            diagnostic = nil
            return .standby(reason: diagnostic)
        }

        let slotOffset = FujiCamConfig.shmHeaderBytes + Int(writeIndex) * FujiCamConfig.shmSlotBytes
        let src = base.advanced(by: slotOffset)
        copyFrame(from: src,
                  srcWidth: srcWidth,
                  srcHeight: srcHeight,
                  to: dst,
                  dstWidth: width,
                  dstHeight: height,
                  dstBytesPerRow: bytesPerRow)

        diagnostic = nil
        return .live(frameSequence: frameSequence,
                     timestamp100ns: timestamp100ns,
                     sourceWidth: srcWidth,
                     sourceHeight: srcHeight)
    }

    // MARK: - Mapping lifecycle

    private func openMappingIfNeededLocked(now: UInt64) -> Bool {
        if mapped != nil { return true }
        if now < nextOpenAttemptNs { return false }
        nextOpenAttemptNs = now &+ reopenIntervalNs

        var st = stat()
        guard stat(path, &st) == 0 else {
            closeMappingLocked()
            diagnostic = "shared memory not available at \(path)"
            return false
        }
        guard (st.st_mode & mode_t(S_IFMT)) == mode_t(S_IFREG) else {
            closeMappingLocked()
            diagnostic = "shared memory path is not a regular file: \(path)"
            return false
        }
        guard Int(st.st_size) >= expectedFileSize else {
            closeMappingLocked()
            diagnostic = "shared memory file is too small (\(st.st_size) < \(expectedFileSize) bytes)"
            return false
        }

        let newFD = open(path, O_RDONLY | O_CLOEXEC)
        guard newFD >= 0 else {
            closeMappingLocked()
            diagnostic = "open(\(path)) failed: errno \(errno)"
            return false
        }
        guard let raw = mmap(nil, expectedFileSize, PROT_READ, MAP_SHARED, newFD, 0),
              raw != MAP_FAILED else {
            close(newFD)
            closeMappingLocked()
            diagnostic = "mmap(\(path)) failed: errno \(errno)"
            return false
        }

        fd = newFD
        mapped = raw
        mappedSize = expectedFileSize
        mappedDevice = st.st_dev
        mappedInode = st.st_ino
        nextIdentityCheckNs = now &+ identityCheckIntervalNs
        diagnostic = nil
        return true
    }

    /// Detects deletion or replacement of the file at `path` (for example after
    /// FujiCam Studio restarts and recreates its shared-memory file).
    private func mappingStillCurrentLocked(now: UInt64) -> Bool {
        if now < nextIdentityCheckNs { return true }
        nextIdentityCheckNs = now &+ identityCheckIntervalNs
        var st = stat()
        guard stat(path, &st) == 0,
              st.st_dev == mappedDevice,
              st.st_ino == mappedInode,
              Int(st.st_size) >= expectedFileSize else {
            closeMappingLocked()
            diagnostic = "shared memory file was removed or replaced at \(path)"
            return false
        }
        return true
    }

    private func closeMappingLocked() {
        if let ptr = mapped {
            _ = munmap(ptr, mappedSize)
        }
        mapped = nil
        mappedSize = 0
        if fd >= 0 {
            _ = close(fd)
        }
        fd = -1
        mappedDevice = 0
        mappedInode = 0
    }

    // MARK: - Header field reads (little-endian host layout)

    private func readU32(_ base: UnsafeRawPointer, _ offset: Int) -> UInt32 {
        UInt32(littleEndian: base.load(fromByteOffset: offset, as: UInt32.self))
    }

    private func readU64(_ base: UnsafeRawPointer, _ offset: Int) -> UInt64 {
        UInt64(littleEndian: base.load(fromByteOffset: offset, as: UInt64.self))
    }

    // MARK: - YUY2 copy / nearest-macropixel scale

    private func copyFrame(from src: UnsafeRawPointer,
                           srcWidth: Int,
                           srcHeight: Int,
                           to dst: UnsafeMutableRawPointer,
                           dstWidth: Int,
                           dstHeight: Int,
                           dstBytesPerRow: Int) {
        let srcRowBytes = srcWidth * 2
        let dstRowBytesUsed = dstWidth * 2

        if srcWidth == dstWidth && srcHeight == dstHeight {
            for y in 0..<dstHeight {
                memcpy(dst.advanced(by: y * dstBytesPerRow),
                       src.advanced(by: y * srcRowBytes),
                       dstRowBytesUsed)
            }
            return
        }

        // Each YUY2 macropixel is 4 bytes (Y0 U Y1 V). Scale in whole macropixels
        // so chroma samples stay paired, matching the Windows DirectShow reader.
        for y in 0..<dstHeight {
            let sy = min(srcHeight - 1, (y * srcHeight) / dstHeight)
            let srcRow = src.advanced(by: sy * srcRowBytes)
            let dstRow = dst.advanced(by: y * dstBytesPerRow)
            var x = 0
            while x < dstWidth {
                let sx = min(srcWidth - 2, ((x * srcWidth) / dstWidth) & ~1)
                memcpy(dstRow.advanced(by: x * 2), srcRow.advanced(by: sx * 2), 4)
                x += 2
            }
        }
    }
}
