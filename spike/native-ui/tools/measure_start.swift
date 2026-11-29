import CoreGraphics
import Foundation

guard CommandLine.arguments.count > 1 else {
    print("usage: measure_start PROGRAM [ARGS...]")
    exit(2)
}
let process = Process()
process.executableURL = URL(fileURLWithPath: CommandLine.arguments[1])
if CommandLine.arguments.count > 2 {
    process.arguments = Array(CommandLine.arguments.dropFirst(2))
}
var env = ProcessInfo.processInfo.environment
env["CREANCE_CONFIG"] = "/tmp/crsui/config.json"
process.environment = env
let started = Date()
do {
    try process.run()
} catch {
    print("launch failed: \(error)")
    exit(1)
}
let pid = process.processIdentifier
var found: TimeInterval? = nil
let deadline = started.addingTimeInterval(20)
while Date() < deadline {
    if let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] {
        for item in list {
            if let owner = item[kCGWindowOwnerPID as String] as? Int,
               owner == Int(pid),
               let layer = item[kCGWindowLayer as String] as? Int,
               layer == 0 {
                found = Date().timeIntervalSince(started)
                break
            }
        }
    }
    if found != nil { break }
    usleep(10_000)
}
if let found {
    print(String(format: "pid=%d window_after=%.3fs", pid, found)); fflush(stdout)
} else {
    print(String(format: "pid=%d window_after=timeout", pid)); fflush(stdout)
}
process.waitUntilExit()
