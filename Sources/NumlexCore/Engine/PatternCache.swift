import Foundation

extension String {
    /// Whether the case-insensitive search for an ASCII `keyword` is sure
    /// to fail. Foundation's search costs microseconds per call and most
    /// lines contain none of the phrase keywords. Text outside ASCII can
    /// fold into ASCII letters, so it always takes the real search.
    func certainlyLacks(_ keyword: String) -> Bool {
        let needle = keyword.utf8.map { (0x41...0x5A).contains($0) ? $0 | 0x20 : $0 }
        guard let first = needle.first else { return false }
        var copy = self
        return copy.withUTF8 { text in
            guard text.allSatisfy({ $0 < 0x80 }) else { return false }
            guard text.count >= needle.count else { return true }
            func lower(_ i: Int) -> UInt8 {
                let c = text[i]
                return (0x41...0x5A).contains(c) ? c | 0x20 : c
            }
            for start in 0...(text.count - needle.count) where lower(start) == first {
                var k = 1
                while k < needle.count, lower(start + k) == needle[k] { k += 1 }
                if k == needle.count { return false }
            }
            return true
        }
    }
}

/// Compiled regular expressions shared by the line probes.
///
/// The probes run over every line of the sheet several times per edit.
/// `String.range(of:options: .regularExpression)` and a local
/// `NSRegularExpression` both pay for the pattern again on each call, and
/// that cost dominated a paste into a long sheet. Only literal patterns
/// belong here, so the cache stays small.
enum PatternCache {

    /// NSCache is safe to share between threads.
    nonisolated(unsafe) private static let compiled = NSCache<NSString, NSRegularExpression>()

    static func regex(_ pattern: String, caseInsensitive: Bool = false) -> NSRegularExpression? {
        let key = ((caseInsensitive ? "i" : "c") + pattern) as NSString
        if let known = compiled.object(forKey: key) { return known }
        guard let re = try? NSRegularExpression(
            pattern: pattern, options: caseInsensitive ? .caseInsensitive : []) else { return nil }
        compiled.setObject(re, forKey: key)
        return re
    }

    /// Whether `pattern` matches anywhere in `text`.
    static func matches(_ pattern: String, in text: String, caseInsensitive: Bool = false) -> Bool {
        guard let re = regex(pattern, caseInsensitive: caseInsensitive) else { return false }
        return re.firstMatch(in: text, range: NSRange(location: 0, length: text.utf16.count)) != nil
    }
}
