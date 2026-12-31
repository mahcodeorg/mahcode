import AppKit

/// Owns the window, the Keychain store, the deep-link queue and push.
final class AppDelegate: NSObject, NSApplicationDelegate {
    private let links = DeepLinkQueue()
    private let keychain = Keychain()
    private let push = PushService()
    private var controller: WebWindowController?

    /// The notification delegate is set here, so a tap that starts the app arrives.
    func applicationWillFinishLaunching(_ notification: Notification) {
        push.isWindowVisible = { [weak self] in
            guard let window = self?.controller?.window else { return false }
            return window.isVisible && !window.isMiniaturized
        }
        push.showWindow = { [weak self] in self?.bringForward() }
        push.activate()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        guard let webRoot = Bundle.main.resourceURL?.appendingPathComponent("web", isDirectory: true),
              FileManager.default.fileExists(atPath: webRoot.appendingPathComponent("index.html").path)
        else {
            let alert = NSAlert()
            alert.messageText = "mahcode is incomplete"
            alert.informativeText = "The bundled web UI (Contents/Resources/web) is missing. Rebuild with scripts/macos-app.sh."
            alert.runModal()
            NSApp.terminate(nil)
            return
        }
        let controller = WebWindowController(webRoot: webRoot, keychain: keychain, links: links, push: push)
        self.controller = controller
        NSApp.mainMenu = MainMenu.build(web: controller)
        controller.showWindow(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    /// Deep links, both on cold launch (buffered until the page drains them)
    /// and while running.
    func application(_ application: NSApplication, open urls: [URL]) {
        urls.forEach(open)
    }

    private func open(_ url: URL) {
        guard links.receive(url) else { return }
        bringForward()
    }

    private func bringForward() {
        controller?.window?.deminiaturize(nil)
        controller?.showWindow(nil)
        NSApp.activate(ignoringOtherApps: true)
        // An already key window reports nothing new.
        controller?.focusPage()
    }

    func application(_ application: NSApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        push.queue.receive(.token(PushSupport.hexToken(deviceToken)))
    }

    func application(_ application: NSApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        push.queue.receive(.error(error.localizedDescription))
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag { controller?.showWindow(nil) }
        return true
    }

    func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool { true }
}
