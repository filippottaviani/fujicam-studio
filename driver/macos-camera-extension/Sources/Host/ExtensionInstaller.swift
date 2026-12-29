import Foundation
import SystemExtensions

/// Submits an activation, deactivation, or status request for the embedded
/// Camera Extension and reports the result through a callback.
final class ExtensionInstaller: NSObject, OSSystemExtensionRequestDelegate {
    enum Action {
        case activate
        case deactivate
        case status

        var verb: String {
            switch self {
            case .activate: return "activation"
            case .deactivate: return "deactivation"
            case .status: return "status"
            }
        }
    }

    private let action: Action
    private let log: (String) -> Void
    private let completion: (Int32) -> Void
    private var finished = false
    private var statusDelivered = false
    private var request: OSSystemExtensionRequest?

    init(action: Action,
         log: @escaping (String) -> Void = { print($0) },
         completion: @escaping (Int32) -> Void) {
        self.action = action
        self.log = log
        self.completion = completion
        super.init()
    }

    func start() {
        let id = FujiCamConfig.extensionBundleID
        let req: OSSystemExtensionRequest
        switch action {
        case .activate:
            req = .activationRequest(forExtensionWithIdentifier: id, queue: .main)
        case .deactivate:
            req = .deactivationRequest(forExtensionWithIdentifier: id, queue: .main)
        case .status:
            req = .propertiesRequest(forExtensionWithIdentifier: id, queue: .main)
        }
        request = req
        req.delegate = self
        log("Submitting \(action.verb) request for \(id)...")
        OSSystemExtensionManager.shared.submitRequest(req)
    }

    private func finish(_ code: Int32) {
        guard !finished else { return }
        finished = true
        completion(code)
    }

    // MARK: - OSSystemExtensionRequestDelegate

    func request(_ request: OSSystemExtensionRequest,
                 actionForReplacingExtension existing: OSSystemExtensionProperties,
                 withExtension ext: OSSystemExtensionProperties) -> OSSystemExtensionRequest.ReplacementAction {
        log("Replacing installed extension \(existing.bundleShortVersion) (\(existing.bundleVersion)) with \(ext.bundleShortVersion) (\(ext.bundleVersion)).")
        return .replace
    }

    func requestNeedsUserApproval(_ request: OSSystemExtensionRequest) {
        log("User approval is required.")
        log("Open System Settings > General > Login Items & Extensions > Camera Extensions (or Privacy & Security) and allow \"FujiCam Studio\" / \"FujiCam Virtual Camera\".")
        log("Waiting for approval (the request may stay pending after this tool exits)...")
    }

    func request(_ request: OSSystemExtensionRequest,
                 didFinishWithResult result: OSSystemExtensionRequest.Result) {
        switch result {
        case .completed:
            log("Request completed.")
        case .willCompleteAfterReboot:
            log("Request will complete after reboot.")
        @unknown default:
            log("Request finished with result \(result.rawValue).")
        }
        if action == .status && !statusDelivered {
            log("No extension properties were returned (it may not be installed or approved yet).")
        }
        finish(0)
    }

    func request(_ request: OSSystemExtensionRequest, didFailWithError error: Error) {
        let nsError = error as NSError
        log("Request failed: \(nsError.domain) code \(nsError.code): \(nsError.localizedDescription)")
        if action == .activate {
            log("If this is an ad-hoc signed build on stock macOS, activation is expected to fail: system extensions require Developer ID signing and notarization (or reduced SIP for local experiments). See driver/macos-camera-extension/README.md.")
        }
        finish(1)
    }

    func request(_ request: OSSystemExtensionRequest,
                 foundProperties properties: [OSSystemExtensionProperties]) {
        guard action == .status else { return }
        statusDelivered = true
        if properties.isEmpty {
            log("Status: extension is not installed (or it has not been approved yet).")
        } else {
            for p in properties {
                log("Status: \(p.bundleIdentifier) v\(p.bundleShortVersion) (\(p.bundleVersion)) enabled=\(p.isEnabled) awaitingUserApproval=\(p.isAwaitingUserApproval) uninstalling=\(p.isUninstalling)")
            }
        }
        finish(0)
    }
}
