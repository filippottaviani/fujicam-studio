import AppKit

/// Minimal host window: activate/deactivate the embedded Camera Extension, query
/// its status, and jump to System Settings where macOS asks for approval.
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var window: NSWindow!
    private var statusLabel: NSTextField!
    private var activeInstaller: ExtensionInstaller?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let contentRect = NSRect(x: 0, y: 0, width: 620, height: 320)
        window = NSWindow(contentRect: contentRect,
                          styleMask: [.titled, .closable, .miniaturizable],
                          backing: .buffered,
                          defer: false)
        window.title = "FujiCam Virtual Camera"
        window.isReleasedWhenClosed = false
        window.center()

        let content = NSView(frame: contentRect)
        window.contentView = content

        let heading = NSTextField(labelWithString: "FujiCam Virtual Camera")
        heading.font = NSFont.systemFont(ofSize: 18, weight: .semibold)

        let subtitle = NSTextField(wrappingLabelWithString: "Installs the embedded CoreMediaIO Camera Extension. It reads YUY2 frames from /tmp/fujicam_studio_video.shm and shows Standby or Reconnecting when FujiCam Studio is not streaming.")
        subtitle.font = NSFont.systemFont(ofSize: 12)
        subtitle.textColor = .secondaryLabelColor

        let activateButton = makeButton("Activate", action: #selector(activateExtension))
        let deactivateButton = makeButton("Deactivate", action: #selector(deactivateExtension))
        let statusButton = makeButton("Status", action: #selector(refreshStatus))
        let buttons = NSStackView(views: [activateButton, deactivateButton, statusButton])
        buttons.orientation = .horizontal
        buttons.spacing = 8

        let settingsButton = makeButton("Open Login Items & Extensions", action: #selector(openLoginItemsSettings))
        let quitButton = makeButton("Quit", action: #selector(quit))
        let secondRow = NSStackView(views: [settingsButton, quitButton])
        secondRow.orientation = .horizontal
        secondRow.spacing = 8

        statusLabel = NSTextField(wrappingLabelWithString: "Checking extension status...")
        statusLabel.font = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
        statusLabel.isSelectable = true
        statusLabel.maximumNumberOfLines = 0

        let stack = NSStackView(views: [heading, subtitle, buttons, secondRow, statusLabel])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.translatesAutoresizingMaskIntoConstraints = false
        content.addSubview(stack)

        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 20),
            stack.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -20),
            stack.topAnchor.constraint(equalTo: content.topAnchor, constant: 20),
            stack.bottomAnchor.constraint(lessThanOrEqualTo: content.bottomAnchor, constant: -20),
            subtitle.widthAnchor.constraint(equalToConstant: 580),
            statusLabel.widthAnchor.constraint(equalToConstant: 580),
        ])

        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        run(.status)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    private func makeButton(_ title: String, action: Selector) -> NSButton {
        let button = NSButton(title: title, target: self, action: action)
        button.bezelStyle = .rounded
        return button
    }

    private func run(_ action: ExtensionInstaller.Action) {
        statusLabel.stringValue = "Submitting \(action.verb) request..."
        activeInstaller = ExtensionInstaller(
            action: action,
            log: { [weak self] line in
                guard let self = self else { return }
                if self.statusLabel.stringValue.isEmpty {
                    self.statusLabel.stringValue = line
                } else {
                    self.statusLabel.stringValue += "\n" + line
                }
            },
            completion: { [weak self] code in
                guard let self = self else { return }
                self.statusLabel.stringValue += "\nRequest finished (exit \(code))."
            }
        )
        activeInstaller?.start()
    }

    @objc private func activateExtension() { run(.activate) }
    @objc private func deactivateExtension() { run(.deactivate) }
    @objc private func refreshStatus() { run(.status) }

    @objc private func openLoginItemsSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.LoginItems-Settings.extension") {
            NSWorkspace.shared.open(url)
        }
    }

    @objc private func quit() {
        NSApp.terminate(nil)
    }
}
