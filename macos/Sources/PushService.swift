import AppKit
import Security
import SystemConfiguration
import UserNotifications

/// Push notifications of the Mac app. Without the push entitlement (ad-hoc and
/// other people's builds) neither the notification centre nor remote
/// registration is ever touched. Main thread only.
final class PushService: NSObject, UNUserNotificationCenterDelegate {
    let environment = PushService.entitledEnvironment()
    let queue = PushQueue()
    /// The session on screen, as the page reports it.
    var openSession: String?
    var isWindowVisible: () -> Bool = { false }
    var showWindow: () -> Void = {}

    private var configured: Bool { environment != nil }

    private static func entitledEnvironment() -> String? {
        guard let task = SecTaskCreateFromSelf(nil) else { return nil }
        let value = SecTaskCopyValueForEntitlement(task, PushSupport.entitlement as CFString, nil)
        return PushSupport.environment(entitlementValue: value)
    }

    /// Must run before the app finished launching, or the tap that started it is lost.
    func activate() {
        guard configured else { return }
        UNUserNotificationCenter.current().delegate = self
    }

    func info() -> [String: Any] {
        let name = SCDynamicStoreCopyComputerName(nil, nil) as String?
        return [
            "configured": configured,
            "environment": environment ?? "production",
            "appId": Bundle.main.bundleIdentifier ?? "dev.mahcode.app",
            "deviceName": name ?? "Mac",
        ]
    }

    func permission(_ reply: @escaping (String) -> Void) {
        guard configured else { return reply("prompt") }
        UNUserNotificationCenter.current().getNotificationSettings { settings in
            let state: String
            switch settings.authorizationStatus {
            case .authorized, .provisional: state = "granted"
            case .notDetermined: state = "prompt"
            default: state = "denied"
            }
            DispatchQueue.main.async { reply(state) }
        }
    }

    /// Shows the system's question; the page calls this only from the switch.
    func requestPermission(_ reply: @escaping (String) -> Void) {
        guard configured else { return reply("denied") }
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { granted, _ in
            DispatchQueue.main.async { reply(granted ? "granted" : "denied") }
        }
    }

    func register() {
        guard configured else { return }
        NSApplication.shared.registerForRemoteNotifications()
    }

    func unregister() {
        guard configured else { return }
        NSApplication.shared.unregisterForRemoteNotifications()
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        let fields = PushSupport.fields(notification.request.content.userInfo)
        DispatchQueue.main.async { [self] in
            let banner = PushSupport.showsBanner(
                sessionId: fields["session_id"], openSession: openSession,
                appActive: NSApp.isActive, windowVisible: isWindowVisible())
            completionHandler(banner ? [.banner, .list, .sound] : [])
        }
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let tapped = response.actionIdentifier == UNNotificationDefaultActionIdentifier
        let fields = PushSupport.fields(response.notification.request.content.userInfo)
        DispatchQueue.main.async { [self] in
            if tapped {
                queue.receive(.tap(fields))
                showWindow()
            }
            completionHandler()
        }
    }
}
