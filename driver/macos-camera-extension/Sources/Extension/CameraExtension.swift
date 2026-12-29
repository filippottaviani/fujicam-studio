import Foundation
import CoreMedia
import CoreMediaIO
import CoreVideo
import IOKit.audio
import os.log

private let extensionLog = Logger(subsystem: FujiCamConfig.extensionBundleID, category: "Provider")

func cmioUnsupportedError(_ message: String) -> NSError {
    NSError(
        domain: NSOSStatusErrorDomain,
        code: Int(kCMIOHardwareIllegalOperationError),
        userInfo: [NSLocalizedDescriptionKey: message]
    )
}

/// One advertised CMIO source format. FujiCam publishes packed YUY2 as
/// `kCVPixelFormatType_422YpCbCr8_yuvs` ('yuvs'), which uses the same
/// Y0 U Y1 V byte order as the shared-memory contract.
struct CameraFormat {
    let width: Int
    let height: Int
    let formatDescription: CMFormatDescription
    let streamFormat: CMIOExtensionStreamFormat

    init(width: Int, height: Int, frameDuration: CMTime) {
        self.width = width
        self.height = height

        var description: CMFormatDescription?
        let status = CMVideoFormatDescriptionCreate(
            allocator: kCFAllocatorDefault,
            codecType: kCVPixelFormatType_422YpCbCr8_yuvs,
            width: Int32(width),
            height: Int32(height),
            extensions: nil,
            formatDescriptionOut: &description
        )
        guard status == noErr, let description = description else {
            fatalError("CMVideoFormatDescriptionCreate failed for \(width)x\(height) YUY2 (status \(status))")
        }
        self.formatDescription = description
        self.streamFormat = CMIOExtensionStreamFormat(
            formatDescription: description,
            maxFrameDuration: frameDuration,
            minFrameDuration: frameDuration,
            validFrameDurations: nil
        )
    }
}

// MARK: - Stream source

final class CameraStreamSource: NSObject, CMIOExtensionStreamSource {
    private(set) var stream: CMIOExtensionStream!
    private let pump: CameraFramePump
    // `formats` and `stream` satisfy CMIOExtensionStreamSource requirements, so keep
    // their getters at least internal.
    let formats: [CMIOExtensionStreamFormat]
    private let frameDuration: CMTime
    private let log = Logger(subsystem: FujiCamConfig.extensionBundleID, category: "Stream")

    init(pump: CameraFramePump,
         localizedName: String,
         streamID: UUID,
         formats: [CameraFormat],
         frameDuration: CMTime) {
        self.pump = pump
        self.formats = formats.map { $0.streamFormat }
        self.frameDuration = frameDuration
        super.init()
        self.stream = CMIOExtensionStream(
            localizedName: localizedName,
            streamID: streamID,
            direction: .source,
            clockType: .hostTime,
            source: self
        )
    }

    var activeFormatIndex: Int {
        get { pump.currentFormatIndex }
        set { try? pump.setActiveFormatIndex(newValue) }
    }

    var availableProperties: Set<CMIOExtensionProperty> {
        [.streamActiveFormatIndex, .streamFrameDuration]
    }

    func streamProperties(forProperties properties: Set<CMIOExtensionProperty>) throws -> CMIOExtensionStreamProperties {
        let streamProperties = CMIOExtensionStreamProperties(dictionary: [:])
        if properties.contains(.streamActiveFormatIndex) {
            streamProperties.activeFormatIndex = pump.currentFormatIndex
        }
        if properties.contains(.streamFrameDuration) {
            streamProperties.frameDuration = frameDuration
        }
        return streamProperties
    }

    func setStreamProperties(_ streamProperties: CMIOExtensionStreamProperties) throws {
        if let index = streamProperties.activeFormatIndex {
            guard formats.indices.contains(index) else {
                throw cmioUnsupportedError("Format index \(index) is not supported; expected 0 (1920x1080) or 1 (1280x720).")
            }
            try pump.setActiveFormatIndex(index)
            log.notice("Client selected source format index \(index, privacy: .public)")
        }
        if let duration = streamProperties.frameDuration {
            guard CMTimeCompare(duration, frameDuration) == 0 else {
                throw cmioUnsupportedError("Frame duration \(duration.seconds)s is not supported; only 1/\(FujiCamConfig.frameRate) s is offered.")
            }
        }
    }

    func authorizedToStartStream(for client: CMIOExtensionClient) -> Bool {
        log.info("Authorized camera client pid=\(client.pid, privacy: .public)")
        return true
    }

    func startStream() throws {
        log.notice("startStream")
        pump.start()
    }

    func stopStream() throws {
        log.notice("stopStream")
        pump.stop()
    }
}

// MARK: - Device source

final class CameraDeviceSource: NSObject, CMIOExtensionDeviceSource {
    private(set) var device: CMIOExtensionDevice!
    private var streamSource: CameraStreamSource!
    private let formats: [CameraFormat]
    private let queue: DispatchQueue
    private let pump: CameraFramePump

    override init() {
        let frameDuration = CMTime(value: 1, timescale: FujiCamConfig.frameRate)
        let formats = FujiCamConfig.formats.map {
            CameraFormat(width: $0.width, height: $0.height, frameDuration: frameDuration)
        }
        let queue = DispatchQueue(label: "org.fujicam.studio.vcam.camera.frame-pump",
                                  qos: .userInteractive)
        self.formats = formats
        self.queue = queue
        self.pump = CameraFramePump(queue: queue, formats: formats, frameDuration: frameDuration)
        super.init()

        let deviceID = UUID(uuidString: FujiCamConfig.deviceUID) ?? UUID()
        self.device = CMIOExtensionDevice(
            localizedName: FujiCamConfig.deviceName,
            deviceID: deviceID,
            legacyDeviceID: deviceID.uuidString,
            source: self
        )

        let streamID = UUID(uuidString: FujiCamConfig.streamUID) ?? UUID()
        let streamSource = CameraStreamSource(
            pump: pump,
            localizedName: "\(FujiCamConfig.deviceName).Video",
            streamID: streamID,
            formats: formats,
            frameDuration: frameDuration
        )
        self.streamSource = streamSource
        pump.attach(stream: streamSource.stream)

        do {
            try device.addStream(streamSource.stream)
        } catch {
            fatalError("addStream failed: \(error.localizedDescription)")
        }
        extensionLog.notice("Publishing \(FujiCamConfig.deviceName, privacy: .public) with \(formats.count, privacy: .public) YUY2 formats")
    }

    var availableProperties: Set<CMIOExtensionProperty> {
        [.deviceTransportType, .deviceModel]
    }

    func deviceProperties(forProperties properties: Set<CMIOExtensionProperty>) throws -> CMIOExtensionDeviceProperties {
        let deviceProperties = CMIOExtensionDeviceProperties(dictionary: [:])
        if properties.contains(.deviceTransportType) {
            deviceProperties.transportType = kIOAudioDeviceTransportTypeVirtual
        }
        if properties.contains(.deviceModel) {
            deviceProperties.model = "FujiCam Virtual Camera (macOS)"
        }
        return deviceProperties
    }

    func setDeviceProperties(_ deviceProperties: CMIOExtensionDeviceProperties) throws {
        // No settable device properties.
    }
}

// MARK: - Provider source

final class CameraProviderSource: NSObject, CMIOExtensionProviderSource {
    private(set) var provider: CMIOExtensionProvider!
    private var deviceSource: CameraDeviceSource!

    init(clientQueue: DispatchQueue?) {
        super.init()
        provider = CMIOExtensionProvider(source: self, clientQueue: clientQueue)
        deviceSource = CameraDeviceSource()
        do {
            try provider.addDevice(deviceSource.device)
        } catch {
            fatalError("addDevice failed: \(error.localizedDescription)")
        }
    }

    func connect(to client: CMIOExtensionClient) throws {
        extensionLog.info("Client connected pid=\(client.pid, privacy: .public)")
    }

    func disconnect(from client: CMIOExtensionClient) {
        extensionLog.info("Client disconnected pid=\(client.pid, privacy: .public)")
    }

    var availableProperties: Set<CMIOExtensionProperty> {
        [.providerManufacturer]
    }

    func providerProperties(forProperties properties: Set<CMIOExtensionProperty>) throws -> CMIOExtensionProviderProperties {
        let providerProperties = CMIOExtensionProviderProperties(dictionary: [:])
        if properties.contains(.providerManufacturer) {
            providerProperties.manufacturer = "FujiCam Studio"
        }
        return providerProperties
    }

    func setProviderProperties(_ providerProperties: CMIOExtensionProviderProperties) throws {
        // No settable provider properties.
    }
}
