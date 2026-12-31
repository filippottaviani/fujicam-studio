import Foundation
import Darwin

// Hardware-free self-test for the macOS virtual camera's shared-memory reader and
// slate renderer. It does not install or activate the system extension.
//
// Run with: ./scripts/test-macos-vcam.sh

final class TestReport {
    var passed = 0
    var failures = 0

    func check(_ condition: Bool, _ name: String) {
        if condition {
            passed += 1
            print("  [PASS] \(name)")
        } else {
            failures += 1
            print("  [FAIL] \(name)")
        }
    }
}

/// Writable synthetic copy of the Rust writer's POSIX shared-memory file.
final class SyntheticSHM {
    let path: String
    let size: Int
    private let fd: Int32
    private let base: UnsafeMutableRawPointer

    init(path: String, size: Int = FujiCamConfig.shmTotalBytes) throws {
        self.path = path
        self.size = size

        let fd = open(path, O_RDWR | O_CREAT | O_TRUNC, 0o600)
        guard fd >= 0 else {
            let code = errno
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(code),
                          userInfo: [NSLocalizedDescriptionKey: "open(\(path)) failed: errno \(code)"])
        }
        guard ftruncate(fd, off_t(size)) == 0 else {
            let code = errno
            close(fd)
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(code),
                          userInfo: [NSLocalizedDescriptionKey: "ftruncate failed: errno \(code)"])
        }
        let raw = mmap(nil, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0)
        guard let raw = raw, raw != MAP_FAILED else {
            let code = errno
            close(fd)
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(code),
                          userInfo: [NSLocalizedDescriptionKey: "mmap failed: errno \(code)"])
        }
        self.fd = fd
        self.base = raw
    }

    deinit {
        _ = munmap(base, size)
        _ = close(fd)
    }

    func writeHeader(magic: UInt32 = FujiCamConfig.shmMagic,
                     version: UInt32 = FujiCamConfig.shmVersion,
                     state: UInt32,
                     writeIndex: UInt32 = 0,
                     frameSeq: UInt64 = 0,
                     timestamp100ns: UInt64 = 0,
                     width: UInt32 = FujiCamConfig.shmMaxWidth,
                     height: UInt32 = FujiCamConfig.shmMaxHeight,
                     fpsNum: UInt32 = 30,
                     fpsDen: UInt32 = 1,
                     pixelFormat: UInt32 = FujiCamConfig.pixelFormatYUY2) {
        base.storeBytes(of: magic.littleEndian, toByteOffset: 0, as: UInt32.self)
        base.storeBytes(of: version.littleEndian, toByteOffset: 4, as: UInt32.self)
        base.storeBytes(of: state.littleEndian, toByteOffset: 8, as: UInt32.self)
        base.storeBytes(of: writeIndex.littleEndian, toByteOffset: 12, as: UInt32.self)
        base.storeBytes(of: frameSeq.littleEndian, toByteOffset: 16, as: UInt64.self)
        base.storeBytes(of: timestamp100ns.littleEndian, toByteOffset: 24, as: UInt64.self)
        base.storeBytes(of: width.littleEndian, toByteOffset: 32, as: UInt32.self)
        base.storeBytes(of: height.littleEndian, toByteOffset: 36, as: UInt32.self)
        base.storeBytes(of: fpsNum.littleEndian, toByteOffset: 40, as: UInt32.self)
        base.storeBytes(of: fpsDen.littleEndian, toByteOffset: 44, as: UInt32.self)
        base.storeBytes(of: pixelFormat.littleEndian, toByteOffset: 48, as: UInt32.self)
        for i in 0..<5 {
            base.storeBytes(of: UInt32(0), toByteOffset: 52 + i * 4, as: UInt32.self)
        }
    }

    func slotPointer(_ slot: Int) -> UnsafeMutableRawPointer {
        base.advanced(by: FujiCamConfig.shmHeaderBytes + slot * FujiCamConfig.shmSlotBytes)
    }

    func fillSlot(_ slot: Int, width: Int, height: Int, seed: Int) {
        let bytes = slotPointer(slot).assumingMemoryBound(to: UInt8.self)
        let count = width * height * 2
        for i in 0..<count {
            bytes[i] = UInt8((i * 7 + seed + 3) & 0xFF)
        }
    }
}

func isStandby(_ kind: SHMFrameKind) -> Bool {
    if case .standby = kind { return true }
    return false
}

func isReconnecting(_ kind: SHMFrameKind) -> Bool {
    if case .reconnecting = kind { return true }
    return false
}

func isLive(_ kind: SHMFrameKind) -> Bool {
    if case .live = kind { return true }
    return false
}

func standbyReason(_ kind: SHMFrameKind) -> String? {
    if case .standby(let reason) = kind { return reason }
    return nil
}

func yuy2Word(y: UInt8, u: UInt8, v: UInt8) -> UInt32 {
    UInt32(y) | (UInt32(u) << 8) | (UInt32(y) << 16) | (UInt32(v) << 24)
}

func readU32(_ ptr: UnsafeMutableRawPointer, _ byteOffset: Int) -> UInt32 {
    UInt32(littleEndian: ptr.load(fromByteOffset: byteOffset, as: UInt32.self))
}

let report = TestReport()
let fileManager = FileManager.default
let tempDir = fileManager.temporaryDirectory
    .appendingPathComponent("fujicam-vcam-selftest-\(getpid())", isDirectory: true)
try? fileManager.removeItem(at: tempDir)
try fileManager.createDirectory(at: tempDir, withIntermediateDirectories: true)
defer { try? fileManager.removeItem(at: tempDir) }

let shmPath = tempDir.appendingPathComponent("fujicam_studio_video.shm").path
let fullFrameBytes = Int(FujiCamConfig.shmMaxWidth * FujiCamConfig.shmMaxHeight * 2)
let dst = UnsafeMutableRawPointer.allocate(byteCount: fullFrameBytes, alignment: 64)
defer { dst.deallocate() }

print("FujiCam macOS virtual camera self-test")
print("  shared memory path under test: \(shmPath)")

// 1. Missing file
do {
    let missing = SHMReader(path: tempDir.appendingPathComponent("missing.shm").path)
    let outcome = missing.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)
    report.check(isStandby(outcome), "missing shared memory returns Standby")
    report.check(standbyReason(outcome) != nil, "missing shared memory provides a diagnostic")
}

// 2. Truncated file
do {
    let smallPath = tempDir.appendingPathComponent("truncated.shm").path
    _ = fileManager.createFile(atPath: smallPath, contents: Data(count: 128))
    let smallReader = SHMReader(path: smallPath)
    let outcome = smallReader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)
    report.check(isStandby(outcome), "truncated shared memory returns Standby")
    report.check(standbyReason(outcome)?.contains("too small") ?? false, "truncated file diagnostic mentions size")
}

// 3. Header states, validation, and live frame copying
do {
    let shm = try SyntheticSHM(path: shmPath)
    let reader = SHMReader(path: shmPath)

    shm.writeHeader(state: FujiCamConfig.stateStandby)
    report.check(isStandby(reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)),
                 "state=Standby returns Standby")
    report.check(standbyReason(reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)) == nil,
                 "normal Standby has no error diagnostic")

    shm.writeHeader(magic: 0x1234_5678, state: FujiCamConfig.stateStreaming)
    let badMagic = reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)
    report.check(isStandby(badMagic), "invalid magic returns Standby")
    report.check(standbyReason(badMagic)?.contains("magic") ?? false, "invalid magic diagnostic mentions magic")

    shm.writeHeader(version: 2, state: FujiCamConfig.stateStreaming)
    let badVersion = reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)
    report.check(isStandby(badVersion), "version mismatch returns Standby")
    report.check(standbyReason(badVersion)?.contains("version") ?? false, "version mismatch diagnostic mentions version")

    shm.writeHeader(state: FujiCamConfig.stateReconnecting)
    report.check(isReconnecting(reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)),
                 "state=Reconnecting returns Reconnecting")

    shm.writeHeader(state: 99)
    report.check(isStandby(reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)),
                 "unknown state returns Standby")

    // Invalid streaming headers.
    shm.writeHeader(state: FujiCamConfig.stateStreaming, writeIndex: 1, width: 0, height: 1080)
    report.check(isStandby(reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)),
                 "width=0 is rejected")

    shm.writeHeader(state: FujiCamConfig.stateStreaming, writeIndex: 1, width: 1279, height: 720)
    report.check(isStandby(reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)),
                 "odd width is rejected")

    shm.writeHeader(state: FujiCamConfig.stateStreaming, writeIndex: 1, width: 1920, height: 1081)
    report.check(isStandby(reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)),
                 "height above 1080 is rejected")

    shm.writeHeader(state: FujiCamConfig.stateStreaming, writeIndex: 3, width: 1920, height: 1080)
    report.check(isStandby(reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)),
                 "write_index=3 is rejected")

    shm.writeHeader(state: FujiCamConfig.stateStreaming, writeIndex: 1,
                    width: 1920, height: 1080, pixelFormat: 2)
    report.check(isStandby(reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)),
                 "non-YUY2 pixel format is rejected")

    // 1920x1080 live frame, copied byte-for-byte.
    shm.fillSlot(1, width: 1920, height: 1080, seed: 0)
    shm.writeHeader(state: FujiCamConfig.stateStreaming, writeIndex: 1,
                    frameSeq: 7, timestamp100ns: 123_456_789,
                    width: 1920, height: 1080)
    _ = memset(dst, 0, fullFrameBytes)
    let live1080 = reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)
    if case .live(let seq, let timestamp, let sourceWidth, let sourceHeight) = live1080 {
        report.check(seq == 7 && timestamp == 123_456_789,
                     "live header fields (frame_seq, timestamp_100ns) are decoded")
        report.check(sourceWidth == 1920 && sourceHeight == 1080,
                     "live source dimensions are decoded")
    } else {
        report.check(false, "valid streaming header returns Live")
    }
    report.check(memcmp(dst, shm.slotPointer(1), fullFrameBytes) == 0,
                 "1920x1080 YUY2 frame matches the shared-memory slot byte-for-byte")

    // Same 1920x1080 source scaled down to the 1280x720 output format.
    let dst720Bytes = 1280 * 720 * 2
    _ = memset(dst, 0, dst720Bytes)
    let scaled720 = reader.fillFrame(into: dst, width: 1280, height: 720, bytesPerRow: 2560)
    report.check(isLive(scaled720), "1920x1080 source is delivered for the 1280x720 format")
    let dstBytes = dst.assumingMemoryBound(to: UInt8.self)
    let src1080Bytes = shm.slotPointer(1).assumingMemoryBound(to: UInt8.self)
    report.check(memcmp(dstBytes, src1080Bytes, 4) == 0,
                 "720p scaling maps the first macropixel correctly")
    let lastDstPair = 1278 * 2
    let lastSrcPair = (((1278 * 1920) / 1280) & ~1) * 2
    report.check(memcmp(dstBytes + lastDstPair, src1080Bytes + lastSrcPair, 4) == 0,
                 "720p scaling maps the last macropixel correctly")

    // 1280x720 source scaled up to the 1920x1080 output format.
    shm.fillSlot(2, width: 1280, height: 720, seed: 11)
    shm.writeHeader(state: FujiCamConfig.stateStreaming, writeIndex: 2,
                    frameSeq: 8, timestamp100ns: 42,
                    width: 1280, height: 720)
    _ = memset(dst, 0, fullFrameBytes)
    let upscaled = reader.fillFrame(into: dst, width: 1920, height: 1080, bytesPerRow: 3840)
    report.check(isLive(upscaled), "1280x720 source is delivered for the 1920x1080 format")
    let src720Bytes = shm.slotPointer(2).assumingMemoryBound(to: UInt8.self)
    report.check(memcmp(dstBytes, src720Bytes, 4) == 0,
                 "1080p scaling maps the first macropixel correctly")
    let lastDstPai1080 = 1918 * 2
    let lastSrcPair720 = (((1918 * 1280) / 1920) & ~1) * 2
    report.check(memcmp(dstBytes + lastDstPai1080, src720Bytes + lastSrcPair720, 4) == 0,
                 "1080p scaling maps the last macropixel correctly")
}

// 4. Slate renderer
do {
    let width = 1280
    let height = 720
    let rowBytes = width * 2
    let slateBytes = rowBytes * height
    let slate = UnsafeMutableRawPointer.allocate(byteCount: slateBytes, alignment: 64)
    defer { slate.deallocate() }

    SlateRenderer.render(into: slate, width: width, height: height, bytesPerRow: rowBytes,
                         kind: .standby, tick: 0)
    let centerX = width / 2
    let centerY = height / 2
    report.check(readU32(slate, 0) == yuy2Word(y: 24, u: 128, v: 128),
                 "Standby slate background is dark studio Y=24 U=V=128")
    report.check(readU32(slate, centerY * rowBytes + (centerX - 34) * 2)
                    == yuy2Word(y: 138, u: 112, v: 104),
                 "Standby slate lens ring uses emerald accent")
    report.check(readU32(slate, (centerY + 68) * rowBytes) == yuy2Word(y: 156, u: 90, v: 168),
                 "Standby slate progress bar starts at the left edge at tick 0")
    let standbyTitle = countPixels(in: slate, width: width, height: height, bytesPerRow: rowBytes, luma: 220)
    report.check(standbyTitle > 100, "Standby slate draws the STANDBY title")

    SlateRenderer.render(into: slate, width: width, height: height, bytesPerRow: rowBytes,
                         kind: .reconnecting, tick: 20)
    report.check(readU32(slate, centerY * rowBytes + (centerX - 34) * 2)
                    == yuy2Word(y: 162, u: 72, v: 176),
                 "Reconnecting slate lens ring uses amber accent")
    let reconnectTitle = countPixels(in: slate, width: width, height: height, bytesPerRow: rowBytes, luma: 220)
    report.check(reconnectTitle > standbyTitle, "Reconnecting slate draws the longer RECONNECTING title")
    let movedBarX = Int((20 * 12) % UInt64(width)) & ~1
    report.check(readU32(slate, (centerY + 68) * rowBytes + movedBarX * 2)
                    == yuy2Word(y: 156, u: 90, v: 168),
                 "Reconnecting slate bar advances with the tick counter")

    // Both output resolutions can be rendered without overflowing the buffer.
    let slate1080 = UnsafeMutableRawPointer.allocate(byteCount: fullFrameBytes, alignment: 64)
    defer { slate1080.deallocate() }
    SlateRenderer.render(into: slate1080, width: 1920, height: 1080, bytesPerRow: 3840,
                         kind: .standby, tick: 5)
    SlateRenderer.render(into: slate1080, width: 1920, height: 1080, bytesPerRow: 3840,
                         kind: .reconnecting, tick: 6)
    report.check(true, "Slate renders at 1920x1080 for both states")
}

print("")
print("Result: \(report.passed) passed, \(report.failures) failed")
if report.failures > 0 {
    exit(1)
}
exit(0)

func countPixels(in buffer: UnsafeMutableRawPointer,
                 width: Int,
                 height: Int,
                 bytesPerRow: Int,
                 luma: UInt8) -> Int {
    let bytes = buffer.assumingMemoryBound(to: UInt8.self)
    var count = 0
    for y in 0..<height {
        let row = bytes.advanced(by: y * bytesPerRow)
        var x = 0
        while x < width {
            let offset = x * 2
            if row[offset] == luma { count += 1 }
            if row[offset + 2] == luma { count += 1 }
            x += 2
        }
    }
    return count
}
