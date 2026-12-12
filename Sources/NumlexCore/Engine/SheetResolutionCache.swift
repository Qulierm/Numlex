import Foundation

/// Everything the live evaluation of a sheet depends on. Two equal inputs
/// produce the same rows, so a redraw that changed none of them (scroll,
/// hover, an answer fading in, a layout pass) has nothing to evaluate.
public struct SheetResolutionInput: Equatable {
    public var sheetID: UUID?
    public var content: String
    public var lineIDs: [UUID]
    public var references: [AnswerReference]
    public var rates: Rates
    public var decimalPlaces: Int
    public var constants: [UserConstant]
    public var weather: WeatherContext
    public var geo: GeoContext
    public var context: NumberFormatContext
    /// The definitions `UnitContext` is resolved from (together with
    /// `constants`); the context itself has no equality.
    public var customUnits: [UserUnitDefinition]
    public var preferences: TemporalPreferences
    public var financial: FinancialContext
    /// Bumped whenever the random samples are discarded.
    public var randomEpoch: Int
    public var localUnits: LocalUnitSystem?

    public init(sheetID: UUID?, content: String, lineIDs: [UUID],
                references: [AnswerReference], rates: Rates, decimalPlaces: Int,
                constants: [UserConstant], weather: WeatherContext, geo: GeoContext,
                context: NumberFormatContext, customUnits: [UserUnitDefinition],
                preferences: TemporalPreferences, financial: FinancialContext,
                randomEpoch: Int, localUnits: LocalUnitSystem?) {
        self.sheetID = sheetID
        self.content = content
        self.lineIDs = lineIDs
        self.references = references
        self.rates = rates
        self.decimalPlaces = decimalPlaces
        self.constants = constants
        self.weather = weather
        self.geo = geo
        self.context = context
        self.customUnits = customUnits
        self.preferences = preferences
        self.financial = financial
        self.randomEpoch = randomEpoch
        self.localUnits = localUnits
    }
}

/// The last live evaluation of the visible sheet, shared by the editor and
/// the answer column: one pass per real change instead of two per redraw.
///
/// Sheets can depend on the clock (`now`, `time in Tokyo`), so a result is
/// only reused within the calendar minute and the calendar it was made in.
public final class SheetResolutionCache {
    public typealias Resolved = (lines: [SheetLine], tokens: [TokenResolution])

    private var input: SheetResolutionInput?
    private var minute = 0
    private var calendar: Calendar?
    private var resolved: Resolved = ([], [])

    public init() {}

    public func resolve(_ input: SheetResolutionInput,
                        now: Date = Date(),
                        calendar: Calendar = Calendar.current,
                        evaluate: (SheetResolutionInput, Date, Calendar) -> Resolved) -> Resolved {
        let minute = Int((now.timeIntervalSinceReferenceDate / 60).rounded(.down))
        if minute == self.minute, calendar == self.calendar, input == self.input {
            return resolved
        }
        resolved = evaluate(input, now, calendar)
        self.input = input
        self.minute = minute
        self.calendar = calendar
        return resolved
    }
}
