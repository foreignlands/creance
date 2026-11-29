import Carbon
import Foundation

func stringProperty(_ source: TISInputSource, _ key: CFString) -> String {
    guard let ptr = TISGetInputSourceProperty(source, key) else { return "" }
    return Unmanaged<CFString>.fromOpaque(ptr).takeUnretainedValue() as String
}

let args = CommandLine.arguments
let want = args.count > 1 ? args[1] : "com.apple.inputmethod.SCIM.ITABC"
let list = TISCreateInputSourceList(nil, true).takeRetainedValue() as? [TISInputSource] ?? []
var matched = false
for source in list {
    let id = stringProperty(source, kTISPropertyInputSourceID)
    let name = stringProperty(source, kTISPropertyLocalizedName)
    if args.count > 1 && id == want {
        TISEnableInputSource(source)
        let status = TISSelectInputSource(source)
        print("selected \(id) status=\(status)")
        matched = true
    } else if args.count == 1 {
        print("\(id)\t\(name)")
    }
}
if args.count > 1 && !matched {
    print("not found: \(want)")
    exit(1)
}
