import AppKit

/// Owns the window, the Keychain store and the deep-link queue.
final class AppDelegate: NSObject, NSApplicationDelegate {
    private let links = DeepLinkQueue()
    private let keychain = Keychain()
    private var controller: WebWindowController?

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
        let controller = WebWindowController(webRoot: webRoot, keychain: keychain, links: links)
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
        controller?.showWindow(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag { controller?.showWindow(nil) }
        return true
    }

    func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool { true }
}
