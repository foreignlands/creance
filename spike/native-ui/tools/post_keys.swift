import CoreGraphics
import Foundation

let keymap: [Character: CGKeyCode] = [
    "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5,
    "z": 6, "x": 7, "c": 8, "v": 9, "b": 11, "q": 12,
    "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "1": 18,
    "2": 19, "3": 20, "4": 21, "6": 22, "5": 23, "=": 24,
    "9": 25, "7": 26, "-": 27, "8": 28, "0": 29, "]": 30,
    "o": 31, "u": 32, "[": 33, "i": 34, "p": 35, "l": 37,
    "j": 38, "'": 39, "k": 40, ";": 41, "\\": 42, ",": 43,
    "/": 44, "n": 45, "m": 46, ".": 47, "`": 50, " ": 49
]
let sequence = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "nihao "
guard let source = CGEventSource(stateID: .hidSystemState) else {
    print("no event source")
    exit(1)
}
for ch in sequence {
    guard let key = keymap[ch] else { continue }
    if let down = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: true) {
        down.post(tap: .cghidEventTap)
    }
    usleep(45_000)
    if let up = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: false) {
        up.post(tap: .cghidEventTap)
    }
    usleep(90_000)
}
print("posted \(sequence)")
