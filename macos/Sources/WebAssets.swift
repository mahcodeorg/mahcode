import Foundation

/// Resolves `mahcode-app://app/<path>` requests to files in the bundled web
/// directory (`Contents/Resources/web`). Pure logic, no WebKit, so it can be
/// unit tested from a plain command-line harness.
struct WebAssets {
    static let scheme = "mahcode-app"
    static let host = "app"
    static let startURL = URL(string: "\(scheme)://\(host)/index.html")!

    let root: URL

    enum Resolution: Equatable {
        case file(URL, mime: String)
        case notFound
        case forbidden
    }

    /// Maps a request URL to a file. Rejects other hosts and any path that
    /// escapes `root` (`..`, encoded separators, symlinks out of the bundle).
    /// Extension-less paths that do not exist fall back to `index.html` (SPA).
    func resolve(_ url: URL) -> Resolution {
        guard url.scheme?.lowercased() == Self.scheme,
              url.host?.lowercased() == Self.host else { return .forbidden }
        let rawPath = url.path(percentEncoded: false)
        let components = rawPath.split(separator: "/", omittingEmptySubsequences: true).map(String.init)
        for component in components where component == ".." || component == "." || component.contains("\\") || component.contains("\0") {
            return .forbidden
        }
        let relative = components.isEmpty ? "index.html" : components.joined(separator: "/")
        let base = root.standardizedFileURL.resolvingSymlinksInPath()
        let candidate = base.appendingPathComponent(relative).standardizedFileURL.resolvingSymlinksInPath()
        guard candidate.path.hasPrefix(base.path + "/") else { return .forbidden }

        var isDirectory: ObjCBool = false
        if FileManager.default.fileExists(atPath: candidate.path, isDirectory: &isDirectory), !isDirectory.boolValue {
            return .file(candidate, mime: Self.mimeType(for: candidate.pathExtension))
        }
        if candidate.pathExtension.isEmpty {
            let index = base.appendingPathComponent("index.html")
            if FileManager.default.fileExists(atPath: index.path) {
                return .file(index, mime: Self.mimeType(for: "html"))
            }
        }
        return .notFound
    }

    static func mimeType(for ext: String) -> String {
        switch ext.lowercased() {
        case "html", "htm": return "text/html; charset=utf-8"
        case "js", "mjs": return "text/javascript; charset=utf-8"
        case "css": return "text/css; charset=utf-8"
        case "json", "map": return "application/json; charset=utf-8"
        case "webmanifest": return "application/manifest+json; charset=utf-8"
        case "svg": return "image/svg+xml"
        case "png": return "image/png"
        case "jpg", "jpeg": return "image/jpeg"
        case "gif": return "image/gif"
        case "webp": return "image/webp"
        case "ico": return "image/x-icon"
        case "woff": return "font/woff"
        case "woff2": return "font/woff2"
        case "ttf": return "font/ttf"
        case "otf": return "font/otf"
        case "wasm": return "application/wasm"
        case "txt": return "text/plain; charset=utf-8"
        default: return "application/octet-stream"
        }
    }
}
