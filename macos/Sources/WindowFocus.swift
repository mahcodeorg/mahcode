import AppKit

/// Without a first responder inside the web view the page's
/// `document.hasFocus()` is false, and a question on screen is never marked
/// read.
enum WindowFocus {
    /// Gives `view` the keyboard when the window holds it itself; whatever else
    /// has it keeps it.
    static func give(to view: NSView, in window: NSWindow) {
        if window.firstResponder == nil || window.firstResponder === window {
            window.makeFirstResponder(view)
        }
    }
}
