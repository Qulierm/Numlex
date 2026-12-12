import Foundation

/// One quantity a named value can carry. Unitless scalars keep the
/// legacy variable semantics; r83: a scalar carries its SEMANTIC kind
/// (plain/percent/fraction/multiplier) plus the reduced rational for
/// fractions — assignments and constants propagate the kind top-down
/// (`x = 10% + 20%` records a percent-typed value); money carries its
/// ISO fiat code so later lines preserve the currency; r82: a boolean
/// carries a real `Bool` (never a numeric 1/0) for comparison/logical
/// lines and conditional assignments.
public enum TypedQty: Equatable, Sendable {
    case scalar(value: Double, kind: NumericKind, fraction: Rational?)
    case money(Double, code: String)
    case bool(Bool)
    /// r84: a unit-bearing quantity (its value rides in the display
    /// unit's scale with its full vector/family identity). Quantity
    /// values are per-pass only: they are re-derived from the sheet
    /// text on every evaluation and are never persisted.
    case quantity(Quantity)
    /// r85: an exact integer (full Int64) with its presentation
    /// radix — per-pass only, never persisted. Joins the exact lane:
    /// base conversions, bitwise operators and checked arithmetic.
    case integer(value: Int64, radix: Int)
}

extension TypedQty {
    /// r83: the plain-scalar factory — pre-r83 call sites (`qty:
    /// .scalar(v)`) keep their exact semantics through this shape.
    public static func scalar(_ value: Double) -> TypedQty {
        .scalar(value: value, kind: .plain, fraction: nil)
    }
    /// The scalar's semantic kind (plain for money/boolean).
    public var numericKind: NumericKind {
        switch self {
        case .scalar(_, let kind, _): return kind
        default: return .plain
        }
    }
    /// The reduced rational of a fraction scalar (nil otherwise).
    public var fractionValue: Rational? {
        switch self {
        case .scalar(_, .fraction, let r): return r
        default: return nil
        }
    }
}

/// Canonical name key: casefolded, whitespace-collapsed. `Monthly Rent`
/// and `monthly   rent` address the same name.
public func canonicalNameKey(_ display: String) -> String {
    display.split(whereSeparator: { $0.isWhitespace })
        .joined(separator: " ")
        .lowercased()
}

/// The top-down typed evaluation environment shared by sheet
/// evaluation, reference tokens, the syntax classifier, the notebook
/// formatter and auto-titling. There is NO global state and no
/// persistence sidecar: every evaluation pass re-derives the values
/// deterministically from the sheet text (plus optional seed values for
/// backward-compatible `[String: Double]` callers).
public struct TypedEnv: Equatable {
    public struct Entry: Equatable {
        public let display: String
        public let qty: TypedQty
        /// True for global user constants (r33): IMMUTABLE — every
        /// assignment route guards on this and returns
        /// `Cannot assign to constant` instead of shadowing or mutating.
        public var isConstant: Bool = false
        /// The display name's lowercased words, split once: the name
        /// matcher compares them against every line.
        let words: [String]

        init(display: String, qty: TypedQty, isConstant: Bool = false) {
            self.display = display
            self.qty = qty
            self.isConstant = isConstant
            words = display.split(whereSeparator: { $0.isWhitespace }).map { $0.lowercased() }
        }
    }

    /// Declaration-order entries (top-down), stored directly: every line
    /// of the sheet reads them several times.
    public private(set) var entries: [Entry]
    /// Canonical name → index into `entries`.
    private var indexByKey: [String: Int]
    /// How many entries the legacy single-identifier parser cannot
    /// reference (`compoundNames.count`, kept current by `store`).
    private var compoundCount: Int

    public init(seed: [String: Double] = [:]) {
        entries = []
        indexByKey = [:]
        compoundCount = 0
        for (k, v) in seed where v.isFinite {
            set(display: k, qty: .scalar(v))
        }
    }

    /// Every declared display name.
    public var names: [String] { entries.map(\.display) }

    public subscript(key: String) -> Entry? { indexByKey[key].map { entries[$0] } }

    /// The one write path: replaces the entry under `key` in place, or
    /// appends it in declaration order.
    private mutating func store(_ entry: Entry, key: String) {
        if let i = indexByKey[key] {
            if !Self.isLegacyIdentifier(entries[i].display) { compoundCount -= 1 }
            entries[i] = entry
        } else {
            indexByKey[key] = entries.count
            entries.append(entry)
        }
        if !Self.isLegacyIdentifier(entry.display) { compoundCount += 1 }
    }

    public func entry(display: String) -> Entry? {
        self[canonicalNameKey(display)]
    }

    public mutating func set(display: String, qty: TypedQty) {
        let k = canonicalNameKey(display)
        // A plain set never demotes an immutable constant (the
        // assignment guards make this path unreachable; the flag is
        // the safety net that keeps it so).
        let isConstant = self[k]?.isConstant ?? false
        store(Entry(display: display, qty: qty, isConstant: isConstant), key: k)
    }

    /// Records an IMMUTABLE global constant (r33). A later plain
    /// `set` under the same canonical name keeps the constant flag —
    /// the assignment guards make that path unreachable, and the flag
    /// is the safety net that makes it so.
    public mutating func setConstant(display: String, qty: TypedQty) {
        let k = canonicalNameKey(display)
        store(Entry(display: display, qty: qty, isConstant: true), key: k)
    }

    /// Whether a display name is an active global constant (case/
    /// whitespace-insensitive). Used by EVERY assignment route.
    /// Whether any active entry (variable or constant) reserves the
    /// given canonical name — the keyword-compatibility rule: grammar
    /// keywords yield to active names (`true = 7` makes `true` a
    /// variable, so a later `true` is not a boolean literal).
    public func shadowsKeyword(_ name: String) -> Bool {
        entry(display: name) != nil
    }

    public func isConstant(display: String) -> Bool {
        self[canonicalNameKey(display)]?.isConstant == true
    }

    /// Scalar projection for the legacy `[String: Double]` plumbing.
    public func scalarDict() -> [String: Double] {
        var d: [String: Double] = [:]
        for e in entries {
            if case .scalar(let v, _, _) = e.qty, v.isFinite { d[e.display] = v }
        }
        return d
    }

    /// Whether a display name is one word the tokenizer reads as a single
    /// identifier (`rent`, `цена`, `x_1`). Multiword names are compound:
    /// only the shared typed pipeline can reference them.
    public static func isLegacyIdentifier(_ s: String) -> Bool {
        guard let first = s.first, first == "_" || isNameLetter(first) else { return false }
        return s.allSatisfy { isNameLetter($0) || $0 == "_" || ($0.isASCII && $0.isNumber) }
    }

    /// Names the legacy single-identifier parser cannot reference.
    public var compoundNames: [Entry] {
        entries.filter { !Self.isLegacyIdentifier($0.display) }
    }

    /// `!compoundNames.isEmpty` without building the list.
    public var hasCompoundNames: Bool { compoundCount > 0 }
}

// MARK: - Named-value reference matching

/// Longest-boundary matching of DECLARED names inside a line. The same
/// pure matcher feeds the evaluator (placeholder substitution) and the
/// syntax classifier (green spans), so the two can never diverge.
///
/// Rules:
/// - names match case-insensitively with flexible inner whitespace;
/// - a name starts only at a word boundary (no letter/digit before);
/// - a name ends at the end of a maximal word (so `rent` never matches
///   inside `renter`), and at each position the LONGEST matching name
///   wins (so `rent` never steals `monthly rent`);
/// - matches are non-overlapping, left to right.
public enum NamedValues {
    public struct Match: Equatable {
        public let display: String
        public let range: NSRange
        public let entry: TypedEnv.Entry
    }

    /// Every declared-name occurrence in `line`, or empty when no
    /// declared name appears.
    public static func matches(in line: String, env: TypedEnv) -> [Match] {
        guard !env.entries.isEmpty else { return [] }
        let ns = line as NSString
        let len = ns.length
        var result: [Match] = []
        var pos = 0
        while pos < len {
            let c = ns.character(at: pos)
            guard isNameLetter16(c) else { pos += 1; continue }
            if pos > 0, isWordChar16(ns.character(at: pos - 1)), ns.character(at: pos - 1) != 0x5F {
                pos += 1
                continue
            }
            var best: (range: NSRange, entry: TypedEnv.Entry)?
            for name in env.entries {
                var p = pos
                var ok = true
                for w in name.words {
                    while p < len && (ns.character(at: p) == 0x20 || ns.character(at: p) == 0x09) {
                        p += 1
                    }
                    guard p < len else { ok = false; break }
                    var q = p
                    while q < len, isWordChar16(ns.character(at: q)) { q += 1 }
                    if ns.substring(with: NSRange(location: p, length: q - p)).lowercased() != w {
                        ok = false
                        break
                    }
                    p = q
                }
                guard ok, p > pos else { continue }
                let r = NSRange(location: pos, length: p - pos)
                if best == nil || r.length > best!.range.length {
                    best = (r, name)
                }
            }
            if let b = best {
                // r47: a recognized BUILTIN call head is grammar, never
                // a name reference: when a variable or constant is named
                // `sum`, the call `sum(...)` must not be substituted —
                // the builtin wins at the call head and the argument
                // list stays matchable by the names it contains.
                let end = b.range.location + b.range.length
                if MathFunctions.isKnown(b.entry.display.lowercased()) {
                    var k = end
                    while k < len, ns.character(at: k) == 0x20 || ns.character(at: k) == 0x09 {
                        k += 1
                    }
                    if k < len, ns.character(at: k) == 0x28 {
                        pos += 1
                        continue
                    }
                }
                result.append(Match(display: displayName(for: b.entry, in: line, range: b.range),
                                    range: b.range, entry: b.entry))
                pos = end
            } else {
                pos += 1
            }
        }
        return result
    }

    /// The name's stored display (the canonical identifier); matching
    /// is case/whitespace-insensitive but the KEY is the display name.
    private static func displayName(for entry: TypedEnv.Entry,
                                    in line: String, range: NSRange) -> String {
        entry.display
    }

    /// Whether the line references at least one declared COMPOUND
    /// (non-single-identifier) name — kept for classification and
    /// declared-name detection.
    public static func referencesCompoundName(_ line: String, env: TypedEnv) -> Bool {
        guard env.hasCompoundNames else { return false }
        return matches(in: line, env: env).contains {
            !TypedEnv.isLegacyIdentifier($0.display)
        }
    }

    /// The pipeline activation rule: a declared compound name anywhere
    /// in the line, a declared MONEY name used in an expression (the
    /// line carries an operator or a digit — plain prose mentioning a
    /// money name stays prose), ANY global constant (r33) — constants
    /// always take the typed pipeline so a single-identifier constant
    /// matches case/whitespace-insensitively and evaluates strictly,
    /// or (r82) a declared BOOLEAN name used in an expression-shaped
    /// line or standing alone (plain prose mentioning a boolean name
    /// stays prose, exactly like money names). Ordinary single
    /// unitless variables keep the legacy free-expression path
    /// untouched.
    public static func referencesTypedName(_ line: String, env: TypedEnv) -> Bool {
        guard !env.entries.isEmpty else { return false }
        let expressionLike = line.unicodeScalars.contains {
            ("0123456789+-*/^(".unicodeScalars.contains($0))
                || $0 == "×" || $0 == "÷"
        }
        return matches(in: line, env: env).contains { m in
            if m.entry.isConstant { return true }
            if !TypedEnv.isLegacyIdentifier(m.display) { return true }
            if case .money = m.entry.qty { return expressionLike }
            if case .bool = m.entry.qty {
                // r82: a single-identifier boolean name is routed to
                // the typed core only on boolean-shaped lines (or
                // standing alone) — never a plain prose mention.
                return BooleanLogic.booleanShape(line, env: env)
            }
            return false
        }
    }
}

/// A letter a declared name may contain: any alphabet (`цена`, `größe`,
/// `价格`). U+0400 is reserved for `namePlaceholder`.
func isNameLetter16(_ c: UInt16) -> Bool {
    if c < 0x80 { return (0x41...0x5A).contains(c) || (0x61...0x7A).contains(c) }
    guard c != 0x0400, let scalar = UnicodeScalar(c) else { return false }
    return scalar.properties.isAlphabetic
}

/// `isNameLetter16` for a whole character (`й` may be two units).
func isNameLetter(_ c: Character) -> Bool {
    c.isLetter && c.utf16.first.map(isNameLetter16) == true
}

private func isAlnum16(_ c: UInt16) -> Bool {
    isNameLetter16(c) || (0x30...0x39).contains(c)
}

/// Combining marks continue a word: pasted text may spell `й` as two units.
private func isWordChar16(_ c: UInt16) -> Bool {
    isAlnum16(c) || c == 0x5F || (0x0300...0x036F).contains(c)
}

/// Placeholder identifier for one substituted name: a Cyrillic letter
/// (a legal tokenizer identifier) that no alphabet in use here
/// needs and that declared names may not contain. `placeholder(0)` = U+0400 followed by
/// `0`.
public func namePlaceholder(_ index: Int) -> String {
    "\u{0400}" + String(index)
}
