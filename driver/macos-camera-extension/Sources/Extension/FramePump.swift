import Foundation
import CoreMedia
import CoreMediaIO
import CoreVideo
import os.log

/// Drives a 30 fps source stream: either the latest YUY2 frame from the POSIX
/// shared-memory triple buffer, or the Standby/Reconnecting slate.
///
/// All mutable state and the `SHMReader` are confined to `queue`. Public methods
/// synchronize onto that queue, so CMIO callbacks may arrive on any thread.
final class CameraFramePump {
    private let queue: DispatchQueue
    private let formats: [CameraFormat]
    private let frameDuration: CMTime
    private let reader: SHMReader
    private let log = Logger(subsystem: FujiCamConfig.extensionBundleID, category: "FramePump")

    private var timer: DispatchSourceTimer?
    private var stream: CMIOExtensionStream?
    private var isRunning = false
    private var activeIndex = FujiCamConfig.defaultFormatIndex
    private var pools: [CVPixelBufferPool?]

    private var tick: UInt64 = 0
    private var lastPresentationTime = CMTime.invalid
    private var lastSlateSignature = ""
    private var liveFrames: UInt64 = 0
    private var slateFrames: UInt64 = 0
    private var poolFailures: UInt64 = 0
    private var sampleBufferFailures: UInt64 = 0

    init(queue: DispatchQueue,
         formats: [CameraFormat],
         frameDuration: CMTime,
         reader: SHMReader = SHMReader()) {
        self.queue = queue
        self.formats = formats
        self.frameDuration = frameDuration
        self.reader = reader
        self.pools = Array<CVPixelBufferPool?>(repeating: nil, count: formats.count)
    }

    // MARK: - Stream lifecycle

    func attach(stream: CMIOExtensionStream) {
        queue.sync {
            self.stream = stream
        }
    }

    var currentFormatIndex: Int {
        queue.sync { activeIndex }
    }

    func setActiveFormatIndex(_ index: Int) throws {
        try queue.sync {
            guard formats.indices.contains(index) else {
                throw cmioUnsupportedError("Format index \(index) is not supported.")
            }
            activeIndex = index
        }
    }

    func start() {
        queue.sync {
            guard !isRunning else { return }
            isRunning = true
            startTimerLocked()
        }
    }

    func stop() {
        queue.sync {
            guard isRunning else { return }
            isRunning = false
            stopTimerLocked()
        }
    }

    // MARK: - Timer (all helpers below run on `queue`)

    private func startTimerLocked() {
        guard timer == nil else { return }
        tick = 0
        liveFrames = 0
        slateFrames = 0
        poolFailures = 0
        sampleBufferFailures = 0
        lastPresentationTime = .invalid
        lastSlateSignature = ""
        pools = Array<CVPixelBufferPool?>(repeating: nil, count: formats.count)

        let intervalNs = 1_000_000_000 / Int(FujiCamConfig.frameRate)
        let source = DispatchSource.makeTimerSource(flags: [.strict], queue: queue)
        source.schedule(deadline: .now(), repeating: .nanoseconds(intervalNs), leeway: .milliseconds(1))
        source.setEventHandler { [weak self] in
            self?.tickLocked()
        }
        timer = source
        log.notice("Source stream starting at \(FujiCamConfig.frameRate, privacy: .public) fps; shm=\(FujiCamConfig.shmPath, privacy: .public)")
        source.resume()
    }

    private func stopTimerLocked() {
        if let timer = timer {
            timer.setEventHandler {}
            timer.cancel()
            self.timer = nil
        }
        // Drop pixel-buffer pools so memory is released promptly when the last
        // client closes the camera. The stream reference stays attached for reuse.
        pools = Array<CVPixelBufferPool?>(repeating: nil, count: formats.count)
        log.notice("Source stream stopped; live=\(self.liveFrames, privacy: .public) slate=\(self.slateFrames, privacy: .public) poolFailures=\(self.poolFailures, privacy: .public) sampleFailures=\(self.sampleBufferFailures, privacy: .public)")
    }

    private func tickLocked() {
        guard isRunning, timer != nil, let stream = stream else { return }
        let index = activeIndex
        guard formats.indices.contains(index) else { return }
        let format = formats[index]

        guard let pool = pixelBufferPoolLocked(for: index) else {
            poolFailures &+= 1
            logPoolFailureLocked()
            tick &+= 1
            return
        }

        var pixelBuffer: CVPixelBuffer?
        let auxAttributes: [String: Any] = [
            kCVPixelBufferPoolAllocationThresholdKey as String: 8,
        ]
        let createStatus = CVPixelBufferPoolCreatePixelBufferWithAuxAttributes(
            kCFAllocatorDefault,
            pool,
            auxAttributes as CFDictionary,
            &pixelBuffer
        )
        guard createStatus == kCVReturnSuccess, let pixelBuffer = pixelBuffer else {
            poolFailures &+= 1
            logPoolFailureLocked()
            tick &+= 1
            return
        }

        CVPixelBufferLockBaseAddress(pixelBuffer, [])
        guard let base = CVPixelBufferGetBaseAddress(pixelBuffer) else {
            CVPixelBufferUnlockBaseAddress(pixelBuffer, [])
            tick &+= 1
            return
        }
        let bytesPerRow = CVPixelBufferGetBytesPerRow(pixelBuffer)

        let outcome = reader.fillFrame(into: base,
                                       width: format.width,
                                       height: format.height,
                                       bytesPerRow: bytesPerRow)
        switch outcome {
        case .live(let frameSequence, let timestamp100ns, let sourceWidth, let sourceHeight):
            liveFrames &+= 1
            let signature = "live"
            if lastSlateSignature != signature {
                lastSlateSignature = signature
                log.notice("SHM streaming \(sourceWidth, privacy: .public)x\(sourceHeight, privacy: .public) -> \(format.width, privacy: .public)x\(format.height, privacy: .public) (seq=\(frameSequence, privacy: .public) writer_ts_100ns=\(timestamp100ns, privacy: .public))")
            }
        case .standby(let reason):
            slateFrames &+= 1
            SlateRenderer.render(into: base,
                                 width: format.width,
                                 height: format.height,
                                 bytesPerRow: bytesPerRow,
                                 kind: .standby,
                                 tick: tick)
            logSlateLocked(kind: "standby", reason: reason)
        case .reconnecting(let reason):
            slateFrames &+= 1
            SlateRenderer.render(into: base,
                                 width: format.width,
                                 height: format.height,
                                 bytesPerRow: bytesPerRow,
                                 kind: .reconnecting,
                                 tick: tick)
            logSlateLocked(kind: "reconnecting", reason: reason)
        }

        CVPixelBufferUnlockBaseAddress(pixelBuffer, [])

        let presentationTime = nextPresentationTimeLocked()
        var timing = CMSampleTimingInfo(
            duration: frameDuration,
            presentationTimeStamp: presentationTime,
            decodeTimeStamp: .invalid
        )
        var sampleBuffer: CMSampleBuffer?
        let sampleStatus = CMSampleBufferCreateReadyWithImageBuffer(
            allocator: kCFAllocatorDefault,
            imageBuffer: pixelBuffer,
            formatDescription: format.formatDescription,
            sampleTiming: &timing,
            sampleBufferOut: &sampleBuffer
        )
        guard sampleStatus == noErr, let sampleBuffer = sampleBuffer else {
            sampleBufferFailures &+= 1
            if sampleBufferFailures == 1 || sampleBufferFailures % 300 == 0 {
                log.error("CMSampleBufferCreateReadyWithImageBuffer failed: \(sampleStatus, privacy: .public)")
            }
            tick &+= 1
            return
        }

        let hostTimeNs = UInt64(max(0.0, CMTimeGetSeconds(presentationTime)) * 1_000_000_000.0)
        stream.send(sampleBuffer, discontinuity: [], hostTimeInNanoseconds: hostTimeNs)

        tick &+= 1
        if tick % 300 == 0 {
            log.debug("Source frames: live=\(self.liveFrames, privacy: .public) slate=\(self.slateFrames, privacy: .public) format=\(format.width, privacy: .public)x\(format.height, privacy: .public)")
        }
    }

    private func pixelBufferPoolLocked(for index: Int) -> CVPixelBufferPool? {
        if let existing = pools[index] {
            return existing
        }
        let format = formats[index]
        let attributes: [String: Any] = [
            kCVPixelBufferWidthKey as String: format.width,
            kCVPixelBufferHeightKey as String: format.height,
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_422YpCbCr8_yuvs,
            kCVPixelBufferIOSurfacePropertiesKey as String: [:] as [String: Any],
        ]
        var pool: CVPixelBufferPool?
        let status = CVPixelBufferPoolCreate(kCFAllocatorDefault,
                                             nil,
                                             attributes as CFDictionary,
                                             &pool)
        guard status == kCVReturnSuccess, let pool = pool else {
            log.error("CVPixelBufferPoolCreate failed for \(format.width, privacy: .public)x\(format.height, privacy: .public): \(status, privacy: .public)")
            return nil
        }
        pools[index] = pool
        return pool
    }

    private func nextPresentationTimeLocked() -> CMTime {
        var now = CMClockGetTime(CMClockGetHostTimeClock())
        if !now.isValid {
            now = CMTime(value: 1, timescale: 1_000_000_000)
        }
        if lastPresentationTime.isValid && CMTimeCompare(now, lastPresentationTime) <= 0 {
            now = CMTimeAdd(lastPresentationTime, CMTime(value: 1, timescale: 1_000_000_000))
        }
        lastPresentationTime = now
        return now
    }

    private func logPoolFailureLocked() {
        if poolFailures == 1 || poolFailures % 300 == 0 {
            log.error("No free YUY2 pixel buffer from pool (clients may be holding frames); failures=\(self.poolFailures, privacy: .public)")
        }
    }

    private func logSlateLocked(kind: String, reason: String?) {
        let signature = "\(kind):\(reason ?? "")"
        if signature != lastSlateSignature {
            lastSlateSignature = signature
            if let reason = reason {
                log.notice("Showing \(kind, privacy: .public) slate: \(reason, privacy: .public)")
            } else {
                log.notice("Showing \(kind, privacy: .public) slate")
            }
        } else if tick > 0 && tick % 300 == 0 {
            log.debug("Still showing \(kind, privacy: .public) slate")
        }
    }
}
