import Foundation

/// How much of one logical line the engine evaluates.
///
/// Every parser is recursive and runs on the main thread, several times
/// per keystroke. A pasted or imported line can be arbitrarily long and
/// deep, and a stack overflow cannot be caught: the app dies, and since
/// the text is already saved it dies again on the next launch. A line
/// past these bounds is prose (it has no answer, its text is untouched).
public enum LineBudget {
    /// UTF-16 units. Far beyond any calculation; it bounds the cost of a
    /// pasted block of text.
    public static let maxLength = 4_096
    /// Open parentheses plus stacked prefix operators at any one point.
    public static let maxDepth = 128

    public static func accepts(_ line: String) -> Bool {
        let text = line.utf16
        guard text.count <= maxLength else { return false }
        var open = 0, prefixes = 0, powers = 0
        for unit in text {
            switch unit {
            case 0x28: // (
                open += 1
                prefixes = 0
            case 0x29: // )
                open = max(0, open - 1)
                prefixes = 0
            case 0x2B, 0x2D, 0x21: // + - !
                prefixes += 1
            case 0x5E: // ^ is right-associative: every one nests
                powers += 1
                prefixes = 0
            case 0x20, 0x09:
                break
            default:
                prefixes = 0
            }
            guard open + prefixes + powers <= maxDepth else { return false }
        }
        return true
    }
}
