import Foundation

/// Constants shared by the camera extension, its host app, and the offline self-test.
///
/// The shared-memory values below mirror `crates/fujicam-vcam/src/lib.rs` and the
/// Windows DirectShow reader byte for byte. Do not change offsets or constants
/// without bumping `shmVersion` on both sides and updating docs/ARCHITECTURE.md.
enum FujiCamConfig {
    // Bundle identity. These are also substituted into the generated Info.plist files
    // by scripts/build-macos-vcam.sh.
    static let hostBundleID = "org.fujicam.studio.vcam"
    static let extensionBundleID = "org.fujicam.studio.vcam.camera"
    static let hostExecutableName = "FujiCamStudioVcam"
    static let extensionExecutableName = "FujiCamCameraExtension"

    // Stable device/stream IDs so apps remember "FujiCam Virtual Camera" across rebuilds.
    static let deviceName = "FujiCam Virtual Camera"
    static let deviceUID = "8F4C7F92-4E3B-4A91-9D6B-2F1E8A30C5D1"
    static let streamUID = "8F4C7F92-4E3B-4A91-9D6B-2F1E8A30C5D2"

    static let shmPath = "/tmp/fujicam_studio_video.shm"

    struct Format {
        let width: Int
        let height: Int

        var label: String { "\(width)x\(height)" }
    }

    /// Advertised source formats. Index 0 is the default.
    static let formats: [Format] = [
        Format(width: 1920, height: 1080),
        Format(width: 1280, height: 720),
    ]
    static let defaultFormatIndex = 0
    static let frameRate: Int32 = 30

    // SharedVideoHeader layout (little-endian, 72 bytes).
    //   0  magic            u32
    //   4  version          u32
    //   8  state            u32   0 standby, 1 streaming, 2 reconnecting
    //  12  write_index      u32   0..2
    //  16  frame_seq        u64
    //  24  timestamp_100ns  u64
    //  32  width            u32
    //  36  height           u32
    //  40  fps_num          u32
    //  44  fps_den          u32
    //  48  pixel_format     u32   1 = YUY2
    //  52  reserved[5]      u32
    static let shmMagic: UInt32 = 0x4655_4A49 // "FUJI"
    static let shmVersion: UInt32 = 1
    static let shmMaxWidth: UInt32 = 1920
    static let shmMaxHeight: UInt32 = 1080
    static let shmSlotBytes = 1920 * 1080 * 2
    static let shmNumSlots = 3
    static let shmHeaderBytes = 72
    static let shmTotalBytes = shmHeaderBytes + shmSlotBytes * shmNumSlots

    static let stateStandby: UInt32 = 0
    static let stateStreaming: UInt32 = 1
    static let stateReconnecting: UInt32 = 2
    static let pixelFormatYUY2: UInt32 = 1

    /// FourCC 'yuvs' == kCVPixelFormatType_422YpCbCr8_yuvs (YUY2: Y0 U Y1 V).
    static let pixelFormatFourCC: UInt32 = 0x7975_7673
}
