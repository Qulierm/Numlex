import Foundation
import NumlexCore

func esc(_ s: String) -> String {
    s.replacingOccurrences(of: "\\", with: "\\\\")
        .replacingOccurrences(of: "\t", with: "\\t")
        .replacingOccurrences(of: "\n", with: "\\n")
}

func presetContext(_ name: String, _ obj: [String: Any]) -> NumberFormatContext {
    switch name {
    case "legacy": return .legacy
    case "na":
        return .resolve(RegionalNumberPreferences(region: .northAmerica,
            convertForeignOnPaste: false, showThousandsSeparator: true, useCompactNotation: true))
    case "west":
        return .resolve(RegionalNumberPreferences(region: .westernEurope,
            convertForeignOnPaste: false, showThousandsSeparator: true, useCompactNotation: false))
    case "east":
        return .resolve(RegionalNumberPreferences(region: .easternEurope,
            convertForeignOnPaste: false, showThousandsSeparator: true, useCompactNotation: true))
    default:
        let locale = Locale(identifier: obj["locale"] as? String ?? "en_US")
        let dec = obj["decimal"] as? String ?? "."
        let grp = obj["grouping"] as? String ?? (dec == "," ? "." : ",")
        let display = obj["displayGrouping"] as? Bool ?? true
        let compact = obj["compact"] as? Bool ?? false
        let legacy = obj["legacy"] as? Bool ?? false
        return NumberFormatContext(locale: locale, decimalSeparator: dec,
            groupingSeparator: grp, argumentSeparator: dec == "," ? ";" : ",",
            displayGrouping: display, compactNotation: compact,
            convertForeignOnPaste: false, legacy: legacy)
    }
}

func summary(_ result: LineResult?) -> String {
    switch result {
    case nil: return "nil"
    case .error(let message): return "error:\(message)"
    case .clock(let h, let m, let s, let has, let day):
        return "clock:\(h):\(m):\(s):\(has):\(day)"
    case .laptime: return "laptime"
    case .dateTime(let y, let mo, let d, let h, let mi, let s, let has, let off, let iso):
        return "dateTime:\(y)-\(mo)-\(d):\(h):\(mi):\(s):\(has):\(off):\(iso)"
    case .timestamp: return "timestamp"
    case .timecode(let frames, let fps): return "timecode:\(frames):\(fps)"
    case .frameCount(let frames): return "frameCount:\(frames)"
    case .number(_, let unit, let kind, _): return "number:\(unit ?? "-"):\(kind)"
    case .money(_, let code): return "money:\(code)"
    case .date(let y, let mo, let d, let show): return "date:\(y)-\(mo)-\(d):\(show)"
    case .variable: return "variable"
    case .variableInt: return "variableInt"
    case .integer(let v, let r): return "integer:\(v):\(r)"
    case .boolean(let b): return "boolean:\(b)"
    case .location: return "location"
    case .dms: return "dms"
    case .brokenToken(let l): return "broken:\(l)"
    case .blank: return "blank"
    case .skip: return "skip"
    case .title: return "title"
    }
}

let path = CommandLine.arguments[1]
let corpus = try String(contentsOfFile: path, encoding: .utf8)
for rawLine in corpus.split(separator: "\n", omittingEmptySubsequences: true) {
    let line = String(rawLine)
    guard !line.hasPrefix("#") else { continue }
    guard let tab = line.firstIndex(of: "\t") else { continue }
    let configText = String(line[..<tab])
    let input = String(line[line.index(after: tab)...])
    guard let data = configText.data(using: .utf8),
          let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
        fputs("bad config \(configText)\n", stderr); exit(1)
    }
    let context = presetContext(obj["format"] as? String ?? "legacy", obj)
    var calendar = Calendar(identifier: .gregorian)
    let zoneID = obj["zone"] as? String ?? "UTC"
    guard let zone = TimeZone(identifier: zoneID) else {
        fputs("bad zone \(zoneID)\n", stderr); exit(1)
    }
    calendar.timeZone = zone
    calendar.locale = Locale(identifier: "en_US_POSIX")
    let now = Date(timeIntervalSince1970: obj["now"] as? Double ?? 0)
    var prefs = TemporalPreferences.defaults
    if let hours = obj["hours"] as? Double { prefs.hoursPerWorkday = hours }
    if let region = obj["holidayRegion"] as? String { prefs.holidayRegion = region }
    if let custom = obj["custom"] as? [[String: Any]] {
        prefs.customTimeZones = custom.map {
            CustomTimeZone(name: $0["name"] as? String ?? "",
                           identifier: $0["identifier"] as? String ?? "")
        }
    }
    var vars: [String: Double] = [:]
    let result = evalLine(input, variables: &vars, rates: Rates(), decimalPlaces: 10,
                          now: now, calendar: calendar, context: context,
                          unitContext: .builtIns, preferences: prefs)
    let notationName = obj["notation"] as? String
    let notation = notationName.flatMap { NumberNotation(rawValue: $0) }
    let display = AnswerDisplay.displayText(for: result ?? .blank, decimalPlaces: 10,
                                            context: context, notation: notation)
    let displayText = result == nil ? "nil" : (display ?? "nil")
    print("\(configText)\t\(esc(input))\t\(esc(displayText))\t\(esc(summary(result)))")
}
