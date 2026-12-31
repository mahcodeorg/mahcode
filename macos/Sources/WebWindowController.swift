import AppKit
import WebKit

/// The single app window hosting the frontend in a WKWebView.
final class WebWindowController: NSWindowController, NSWindowDelegate, WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate {
    private static let maxCrashReloads = 3
    private static let crashWindow: TimeInterval = 60

    private let webView: WKWebView
    private let links: DeepLinkQueue
    private let pushService: PushService
    private var crashTimestamps: [Date] = []

    init(webRoot: URL, keychain: Keychain, links: DeepLinkQueue, push pushService: PushService) {
        self.links = links
        self.pushService = pushService
        let config = WKWebViewConfiguration()
        config.setURLSchemeHandler(SchemeHandler(root: webRoot), forURLScheme: WebAssets.scheme)
        config.userContentController.addScriptMessageHandler(
            Bridge(keychain: keychain, links: links, push: pushService), contentWorld: .page, name: Bridge.name)
        config.websiteDataStore = .default()
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        webView = WKWebView(frame: .zero, configuration: config)
        webView.allowsBackForwardNavigationGestures = false
        webView.allowsMagnification = false
        webView.setValue(false, forKey: "drawsBackground")
        if #available(macOS 13.3, *) { webView.isInspectable = Self.inspectorEnabled }

        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1200, height: 800),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered, defer: false)
        window.title = "mahcode"
        window.contentMinSize = NSSize(width: 420, height: 480)
        window.isReleasedWhenClosed = false
        window.tabbingMode = .disallowed
        window.contentView = webView
        window.center()
        window.setFrameAutosaveName("MainWindow")
        super.init(window: window)
        window.initialFirstResponder = webView
        window.delegate = self

        webView.navigationDelegate = self
        webView.uiDelegate = self
        links.deliver = { [weak self] link in self?.push(link) }
        pushService.queue.deliver = { [weak self] event in self?.deliver(event) }
        webView.load(URLRequest(url: WebAssets.startURL))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// Web Inspector only with `MAHCODE_WEB_INSPECTOR=1` or
    /// `defaults write dev.mahcode.app WebInspector -bool YES`.
    static var inspectorEnabled: Bool {
        ProcessInfo.processInfo.environment["MAHCODE_WEB_INSPECTOR"] == "1"
            || UserDefaults.standard.bool(forKey: "WebInspector")
    }

    private func push(_ link: String) {
        webView.callAsyncJavaScript(
            "window.dispatchEvent(new CustomEvent('mahcode:deeplink', { detail: url })); return true;",
            arguments: ["url": link], in: nil, in: .page
        ) { [weak self] result in
            if case .failure = result { self?.links.requeue(link) }
        }
    }

    private func deliver(_ event: PushEvent) {
        webView.callAsyncJavaScript(
            "window.dispatchEvent(new CustomEvent(name, { detail: detail })); return true;",
            arguments: ["name": event.name, "detail": event.detail], in: nil, in: .page
        ) { [weak self] result in
            if case .failure = result { self?.pushService.queue.requeue(event) }
        }
    }

    /// The page is going away: it must drain again, and shows no session.
    private func pageWillLoad() {
        links.pageWillLoad()
        pushService.queue.pageWillLoad()
        pushService.openSession = nil
    }

    /// Also after a tapped notification brought the window forward.
    func focusPage() {
        guard let window else { return }
        WindowFocus.give(to: webView, in: window)
    }

    func windowDidBecomeKey(_ notification: Notification) {
        focusPage()
    }

    // MARK: Menu actions

    @objc func reloadPage(_ sender: Any?) {
        crashTimestamps.removeAll()
        performReload()
    }

    private func performReload() {
        pageWillLoad()
        if webView.url == nil { webView.load(URLRequest(url: WebAssets.startURL)) } else { webView.reload() }
    }

    @objc func zoomIn(_ sender: Any?) { webView.pageZoom = min(webView.pageZoom + 0.1, 3) }
    @objc func zoomOut(_ sender: Any?) { webView.pageZoom = max(webView.pageZoom - 0.1, 0.5) }
    @objc func resetZoom(_ sender: Any?) { webView.pageZoom = 1 }

    // MARK: WKNavigationDelegate

    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        pageWillLoad()
    }

    func webView(
        _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
        decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
        guard let url = action.request.url else { return decisionHandler(.cancel) }
        let scheme = url.scheme?.lowercased() ?? ""
        if action.shouldPerformDownload {
            if (scheme == WebAssets.scheme && url.host?.lowercased() == WebAssets.host)
                || scheme == "blob" || scheme == "data" || scheme == "http" || scheme == "https" {
                return decisionHandler(.download)
            }
            return decisionHandler(.cancel)
        }
        if scheme == WebAssets.scheme, url.host?.lowercased() == WebAssets.host {
            return decisionHandler(.allow)
        }
        let isMainFrame = action.targetFrame?.isMainFrame ?? true
        if !isMainFrame, scheme == "about" || scheme == "blob" || scheme == "data" {
            return decisionHandler(.allow)
        }
        if isMainFrame, let external = BridgeRequest.openableExternalURL(url.absoluteString) {
            NSWorkspace.shared.open(external)
        }
        decisionHandler(.cancel)
    }

    func webView(
        _ webView: WKWebView, decidePolicyFor navigationResponse: WKNavigationResponse,
        decisionHandler: @escaping (WKNavigationResponsePolicy) -> Void
    ) {
        decisionHandler(navigationResponse.canShowMIMEType ? .allow : .download)
    }

    func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
        download.delegate = self
    }

    func webView(_ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload) {
        download.delegate = self
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        let now = Date()
        crashTimestamps = crashTimestamps.filter { now.timeIntervalSince($0) < Self.crashWindow }
        if crashTimestamps.count >= Self.maxCrashReloads {
            let alert = NSAlert()
            alert.alertStyle = .critical
            alert.messageText = "Web content process terminated repeatedly"
            alert.informativeText = "Automatic reload has been paused after \(Self.maxCrashReloads) crashes in \(Int(Self.crashWindow)) seconds. Use View → Reload Page (⌘R) to try again."
            alert.runModal()
            return
        }
        crashTimestamps.append(now)
        let delay = 0.5 * pow(2.0, Double(crashTimestamps.count - 1))
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
            self?.performReload()
        }
    }

    // MARK: WKDownloadDelegate

    func download(
        _ download: WKDownload, decideDestinationUsing response: URLResponse,
        suggestedFilename: String, completionHandler: @escaping (URL?) -> Void
    ) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = suggestedFilename
        panel.canCreateDirectories = true
        guard let window = webView.window else {
            completionHandler(panel.runModal() == .OK ? panel.url : nil)
            return
        }
        panel.beginSheetModal(for: window) { response in
            completionHandler(response == .OK ? panel.url : nil)
        }
    }

    func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        NSLog("mahcode: download failed: %@", error.localizedDescription)
    }

    // MARK: WKUIDelegate

    /// `target=_blank` / `window.open`: never open inside the app.
    func webView(
        _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
        for action: WKNavigationAction, windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        if let url = action.request.url, let external = BridgeRequest.openableExternalURL(url.absoluteString) {
            NSWorkspace.shared.open(external)
        }
        return nil
    }

    func webView(
        _ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping () -> Void
    ) {
        let alert = NSAlert()
        alert.messageText = message
        alert.runModal()
        completionHandler()
    }

    func webView(
        _ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping (Bool) -> Void
    ) {
        let alert = NSAlert()
        alert.messageText = message
        alert.addButton(withTitle: "OK")
        alert.addButton(withTitle: "Cancel")
        completionHandler(alert.runModal() == .alertFirstButtonReturn)
    }

    func webView(
        _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String,
        defaultText: String?, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping (String?) -> Void
    ) {
        let alert = NSAlert()
        alert.messageText = prompt
        alert.addButton(withTitle: "OK")
        alert.addButton(withTitle: "Cancel")
        let input = NSTextField(frame: NSRect(x: 0, y: 0, width: 280, height: 24))
        input.stringValue = defaultText ?? ""
        alert.accessoryView = input
        alert.window.initialFirstResponder = input
        completionHandler(alert.runModal() == .alertFirstButtonReturn ? input.stringValue : nil)
    }

    /// `<input type="file">`: without this delegate WKWebView ignores file inputs.
    func webView(
        _ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
        initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping ([URL]?) -> Void
    ) {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = parameters.allowsDirectories
        panel.allowsMultipleSelection = parameters.allowsMultipleSelection
        panel.resolvesAliases = true
        guard let window = webView.window else {
            completionHandler(panel.runModal() == .OK ? panel.urls : nil)
            return
        }
        panel.beginSheetModal(for: window) { response in
            completionHandler(response == .OK ? panel.urls : nil)
        }
    }
}
