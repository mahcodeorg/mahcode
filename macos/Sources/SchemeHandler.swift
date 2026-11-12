import Foundation
import WebKit

/// Serves the bundled frontend on `mahcode-app://app/` so the page has a real,
/// stable origin (`mahcode-app://app`) instead of file:// (origin "null").
final class SchemeHandler: NSObject, WKURLSchemeHandler {
    private let assets: WebAssets

    init(root: URL) {
        assets = WebAssets(root: root)
    }

    func webView(_ webView: WKWebView, start task: WKURLSchemeTask) {
        guard let url = task.request.url else {
            task.didFailWithError(URLError(.badURL))
            return
        }
        switch assets.resolve(url) {
        case let .file(file, mime):
            guard let data = try? Data(contentsOf: file) else {
                respond(task, url: url, status: 500, mime: "text/plain", body: Data("read error".utf8))
                return
            }
            respond(task, url: url, status: 200, mime: mime, body: data)
        case .notFound:
            respond(task, url: url, status: 404, mime: "text/plain", body: Data("not found".utf8))
        case .forbidden:
            respond(task, url: url, status: 403, mime: "text/plain", body: Data("forbidden".utf8))
        }
    }

    func webView(_ webView: WKWebView, stop task: WKURLSchemeTask) {}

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
