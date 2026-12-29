import Foundation
import CoreMediaIO

let providerSource = CameraProviderSource(clientQueue: nil)
CMIOExtensionProvider.startService(provider: providerSource.provider)
withExtendedLifetime(providerSource) {
    _ = CFRunLoopRun()
}
