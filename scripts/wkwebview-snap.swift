import Cocoa
import WebKit

final class Nav: NSObject, WKNavigationDelegate {
    var done = false
    var failed = false
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { done = true }
    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        failed = true; fputs("nav fail: \(error)\n", stderr); done = true
    }
    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        failed = true; fputs("provisional fail: \(error)\n", stderr); done = true
    }
}

let args = CommandLine.arguments
guard args.count == 5, let url = URL(string: args[1]), let w = Double(args[2]), let h = Double(args[3]) else {
    fputs("usage: wk-snap <url> <w> <h> <out>\n", stderr); exit(2)
}
let out = args[4]
let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let win = NSWindow(contentRect: NSRect(x: 0, y: 0, width: w, height: h),
                   styleMask: [.borderless], backing: .buffered, defer: false)
let web = WKWebView(frame: NSRect(x: 0, y: 0, width: w, height: h))
win.contentView = web
win.orderFrontRegardless()
let nav = Nav()
web.navigationDelegate = nav
web.load(URLRequest(url: url))
let deadline = Date().addingTimeInterval(25)
while !nav.done && Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
if !nav.done { fputs("load timeout\n", stderr); exit(3) }
RunLoop.main.run(until: Date().addingTimeInterval(1.2))
let cfg = WKSnapshotConfiguration()
cfg.rect = NSRect(x: 0, y: 0, width: w, height: h)
cfg.snapshotWidth = NSNumber(value: w)
web.takeSnapshot(with: cfg) { image, error in
    guard let image, let tiff = image.tiffRepresentation,
          let rep = NSBitmapImageRep(data: tiff),
          let png = rep.representation(using: .png, properties: [:]) else {
        fputs("snapshot failed: \(String(describing: error))\n", stderr); exit(4)
    }
    do { try png.write(to: URL(fileURLWithPath: out)) } catch { fputs("write failed: \(error)\n", stderr); exit(5) }
    print("wrote \(out) \(rep.pixelsWide)x\(rep.pixelsHigh)")
    exit(0)
}
RunLoop.main.run()
