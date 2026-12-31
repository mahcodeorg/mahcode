import UIKit
import Capacitor
import UserNotifications

/// The app's bridge controller: adds the local plugins to Capacitor.
class MainViewController: CAPBridgeViewController {
    override func capacitorDidLoad() {
        bridge?.registerPluginInstance(PushSupportPlugin())
    }
}

/// What the push plugin does not do: say which push environment this build
/// uses, and keep back the banner of the session on screen.
@objc(PushSupportPlugin)
public class PushSupportPlugin: CAPPlugin, CAPBridgedPlugin, NotificationHandlerProtocol {
    public let identifier = "PushSupportPlugin"
    public let jsName = "PushSupport"
    public let pluginMethods: [CAPPluginMethod] = [
        CAPPluginMethod(name: "info", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "setOpenSession", returnType: CAPPluginReturnPromise)
    ]

    /// The push plugin's handler, which this one wraps.
    private var inner: NotificationHandlerProtocol?
    private var openSession: String?

    override public func load() {
        // Plugins from packages are loaded first, so the push plugin is in place.
        inner = bridge?.notificationRouter.pushNotificationHandler
        bridge?.notificationRouter.pushNotificationHandler = self
    }

    public func willPresent(notification: UNNotification) -> UNNotificationPresentationOptions {
        // The inner handler also tells the page about the notification.
        let options = inner?.willPresent(notification: notification) ?? []
        let session = notification.request.content.userInfo["session_id"] as? String
        return session != nil && session == openSession ? [] : options
    }

    public func didReceive(response: UNNotificationResponse) {
        inner?.didReceive(response: response)
    }

    @objc func info(_ call: CAPPluginCall) {
        let profile = Self.entitlementsOfProfile()
        DispatchQueue.main.async {
            call.resolve([
                // A profile without the entitlement was signed without push.
                "configured": profile.map { $0["aps-environment"] != nil } ?? true,
                "environment": Self.environment(profile),
                "appId": Bundle.main.bundleIdentifier ?? "",
                "deviceName": UIDevice.current.name
            ])
        }
    }

    @objc func setOpenSession(_ call: CAPPluginCall) {
        let session = call.getString("sessionId")
        DispatchQueue.main.async {
            self.openSession = session
            call.resolve()
        }
    }

    /// TestFlight and App Store builds carry no profile and use production; a
    /// build signed for development or ad hoc says which one in its profile.
    private static func environment(_ profile: [String: Any]?) -> String {
        #if targetEnvironment(simulator)
        return "sandbox"
        #else
        return profile?["aps-environment"] as? String == "development" ? "sandbox" : "production"
        #endif
    }

    /// The entitlements in `embedded.mobileprovision`, a property list inside a signed envelope.
    private static func entitlementsOfProfile() -> [String: Any]? {
        guard let url = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"),
              let data = try? Data(contentsOf: url),
              let start = data.range(of: Data("<?xml".utf8)),
              let end = data.range(of: Data("</plist>".utf8), in: start.lowerBound..<data.endIndex),
              let plist = try? PropertyListSerialization.propertyList(
                  from: data.subdata(in: start.lowerBound..<end.upperBound), format: nil) as? [String: Any]
        else { return nil }
        return plist["Entitlements"] as? [String: Any]
    }
}
