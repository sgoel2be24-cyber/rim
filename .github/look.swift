// Looks at Rim from outside, for the tests: where its panel is, a click of the mouse, and a menu bar with no room left.
import AppKit

let args = CommandLine.arguments
switch args.count > 1 ? args[1] : "" {
case "panel":
    // The one window of Rim's that is wide enough, tall enough and not faded out. Prints x y w h, or nothing.
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    let screen = CGDisplayBounds(CGMainDisplayID())
    for w in all where w[kCGWindowOwnerName as String] as? String == "Rim" {
        guard let b = w[kCGWindowBounds as String] as? NSDictionary, let r = CGRect(dictionaryRepresentation: b), let a = w[kCGWindowAlpha as String] as? Double else { continue }
        FileHandle.standardError.write("     window \(r) alpha \(a)\n".data(using: .utf8)!)
        if r.width == 320, r.height > 200, a > 0.95, screen.contains(r) { print(Int(r.minX), Int(r.minY), Int(r.width), Int(r.height)); break }
    }
case "click":
    let at = CGPoint(x: Double(args[2])!, y: Double(args[3])!)
    for kind in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cghidEventTap)
        usleep(60_000)
    }
case "crowd":
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    let items = (0..<40).map { i -> NSStatusItem in let s = NSStatusBar.system.statusItem(withLength: 90); s.button?.title = "Item \(i)"; return s }
    withExtendedLifetime(items) { app.run() }
default: print("look panel | click x y | crowd")
}
