import AppKit
import Foundation
guard CommandLine.arguments.count > 1, let pid = pid_t(CommandLine.arguments[1]) else { exit(2) }
guard let app = NSRunningApplication(processIdentifier: pid) else { print("no app"); exit(1) }
let ok = app.activate()
print("activate=\(ok) active=\(app.isActive) bundle=\(app.bundleIdentifier ?? "nil")")
