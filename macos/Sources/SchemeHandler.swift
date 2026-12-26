import Foundation
import WebKit

/// Serves the bundled frontend on `mahcode-app://app/` so the page has a real,
/// stable origin (`mahcode-app://app`) instead of file:// (origin "null").
final class SchemeHandler: NSObject, WKURLSchemeHandler {
    private let assets: WebAssets
    private let queue = DispatchQueue(label: "dev.mahcode.app.scheme", qos: .userInitiated)
    private var activeTasks = Set<ObjectIdentifier>()

    init(root: URL) {
        assets = WebAssets(root: root)
    }

    func webView(_ webView: WKWebView, start task: WKURLSchemeTask) {
        guard let url = task.request.url else {
            task.didFailWithError(URLError(.badURL))
            return
        }
        let taskID = ObjectIdentifier(task)
        activeTasks.insert(taskID)
        let assets = self.assets
        queue.async { [weak self] in
            let resolution = assets.resolve(url)
            let fileData: Data?
            if case let .file(file, _) = resolution {
                fileData = try? Data(contentsOf: file)
            } else {
                fileData = nil
            }
            DispatchQueue.main.async { [weak self] in
                guard let self, self.activeTasks.remove(taskID) != nil else { return }
                switch resolution {
                case let .file(_, mime):
                    if let data = fileData {
                        self.respond(task, url: url, status: 200, mime: mime, body: data)
                    } else {
                        self.respond(task, url: url, status: 500, mime: "text/plain", body: Data("read error".utf8))
                    }
                case .notFound:
                    self.respond(task, url: url, status: 404, mime: "text/plain", body: Data("not found".utf8))
                case .forbidden:
                    self.respond(task, url: url, status: 403, mime: "text/plain", body: Data("forbidden".utf8))
                }
            }
        }
    }

    func webView(_ webView: WKWebView, stop task: WKURLSchemeTask) {
        activeTasks.remove(ObjectIdentifier(task))
    }

    private func respond(_ task: WKURLSchemeTask, url: URL, status: Int, mime: String, body: Data) {
        let headers = [
            "Content-Type": mime,
            "Content-Length": String(body.count),
            "Cache-Control": "no-cache",
            "X-Content-Type-Options": "nosniff",
        ]
        guard let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: "HTTP/1.1", headerFields: headers) else {
            task.didFailWithError(URLError(.cannotParseResponse))
            return
        }
        task.didReceive(response)
        task.didReceive(body)
        task.didFinish()
    }
}
