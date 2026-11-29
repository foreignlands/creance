import CoreGraphics
import Foundation

guard CommandLine.arguments.count >= 5,
      let x1 = Double(CommandLine.arguments[1]),
      let y1 = Double(CommandLine.arguments[2]),
      let x2 = Double(CommandLine.arguments[3]),
      let y2 = Double(CommandLine.arguments[4]) else {
    print("usage: drag x1 y1 x2 y2 [steps]")
    exit(2)
}
let steps = CommandLine.arguments.count > 5 ? Int(CommandLine.arguments[5]) ?? 20 : 20
guard let source = CGEventSource(stateID: .hidSystemState) else { exit(1) }
let start = CGPoint(x: x1, y: y1)
let end = CGPoint(x: x2, y: y2)
func post(_ type: CGEventType, _ point: CGPoint) {
    if let event = CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: point, mouseButton: .left) {
        event.post(tap: .cghidEventTap)
    }
}
post(.leftMouseDown, start)
usleep(80_000)
for i in 1...steps {
    let t = Double(i) / Double(steps)
    post(.leftMouseDragged, CGPoint(x: x1 + (x2 - x1) * t, y: y1 + (y2 - y1) * t))
    usleep(16_000)
}
post(.leftMouseUp, end)
print("dragged \(x1),\(y1) -> \(x2),\(y2)")
