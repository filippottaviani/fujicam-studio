import AppKit

let arguments = Array(CommandLine.arguments.dropFirst())
setvbuf(stdout, nil, _IOLBF, 0)

if arguments.contains("--help") || arguments.contains("-h") {
    print("""
    Usage: FujiCamStudioVcam [--activate | --deactivate | --status]

      (no arguments)   Open the FujiCam Virtual Camera host window
      --activate       Submit the Camera Extension activation request and wait for the result
      --deactivate     Submit the Camera Extension deactivation request and wait for the result
      --status         Print the installed Camera Extension properties
      --help, -h       Show this help

    The host app must be installed in /Applications (scripts/install-macos-vcam.sh does this).
    """)
    exit(0)
}

let requestedAction: ExtensionInstaller.Action?
switch arguments.first ?? "" {
case "--activate": requestedAction = .activate
case "--deactivate": requestedAction = .deactivate
case "--status": requestedAction = .status
default: requestedAction = nil
}

if let action = requestedAction {
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    let installer = ExtensionInstaller(action: action, completion: { code in exit(code) })
    DispatchQueue.main.async { installer.start() }
    // User approval can take a while; mirror the host's 10-minute wait.
    DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(600)) {
        print("Timed out waiting for the system extension request (the request may still be pending approval).")
        exit(2)
    }
    withExtendedLifetime(installer) { app.run() }
} else {
    let app = NSApplication.shared
    app.setActivationPolicy(.regular)
    let delegate = AppDelegate()
    app.delegate = delegate
    withExtendedLifetime(delegate) { app.run() }
}
