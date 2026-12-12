import Foundation

/// Where a variable is used and where the sheet first declared it.
/// Presentation only: the editor points from a hovered name to its first
/// declaration; nothing here feeds evaluation.
public struct VariableLink: Equatable, Sendable {
    /// The hovered occurrence, UTF-16 range in the whole document.
    public let usage: NSRange
    /// The name on the left of its first `=`, UTF-16 range likewise.
    public let definition: NSRange
}

public enum VariableLinks {
    /// Every occurrence of a declared name after its first declaration.
    /// `spans` are the classifier's spans for the same `text`: a line
    /// without any is prose, `#` starts a heading, and a name spelled in another letter case
    /// counts only where the classifier painted it as a variable.
    public static func links(in text: String, spans: [[SyntaxSpan]]) -> [VariableLink] {
        var result: [VariableLink] = []
        var declared = TypedEnv()
        var definitions: [String: NSRange] = [:]
        var lineStart = 0
        for (i, line) in text.components(separatedBy: "\n").enumerated() {
            let ns = line as NSString
            defer { lineStart += ns.length + 1 }
            guard i < spans.count, !spans[i].isEmpty, !line.hasPrefix("#") else { continue }
            for match in NamedValues.matches(in: line, env: declared) {
                guard let definition = definitions[canonicalNameKey(match.display)] else { continue }
                let painted = spans[i].contains {
                    $0.role == .variable
                        && NSIntersectionRange($0.range, match.range).length == match.range.length
                }
                guard painted || ns.substring(with: match.range) == match.display else { continue }
                result.append(VariableLink(
                    usage: NSRange(location: lineStart + match.range.location, length: match.range.length),
                    definition: definition))
            }
            guard let split = BooleanLogic.assignmentSplit(line),
                  let name = NaturalCalculation.naturalLHS(split.lhs) else { continue }
            let key = canonicalNameKey(name)
            guard definitions[key] == nil else { continue }
            let lhs = split.lhs as NSString
            let blank = CharacterSet.whitespaces.inverted
            let first = lhs.rangeOfCharacter(from: blank)
            let last = lhs.rangeOfCharacter(from: blank, options: .backwards)
            definitions[key] = NSRange(location: lineStart + first.location,
                                       length: NSMaxRange(last) - first.location)
            declared.set(display: name, qty: .scalar(0))
        }
        return result
    }
}
