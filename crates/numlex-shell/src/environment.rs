//! The settings that answers depend on, and what only the window knows: the
//! local date and the separators of the system.

use numlex_core::constants::{self, ConstantRow, ConstantStatus};
use numlex_core::dates::Date;
use numlex_core::financial::{FinancialContext, TaxPreferences};
use numlex_core::geo::GeoContext;
use numlex_core::temporal::context::utc_from_seconds;
use numlex_core::temporal::{AppLanguage, ClockStyle, CustomTimeZone, TemporalContext, TemporalPreferences, Zone};
use numlex_core::line::{self, Context};
use numlex_core::mixed::UnitSystem;
use numlex_core::names::Names;
use numlex_core::paste;
use numlex_core::pattern::Pattern;
use numlex_core::presentation::{CurrencyPlace, Negative, Notation, Presentation};
use numlex_core::random::RandomContext;
use numlex_core::rates::Rates;
use numlex_core::region::{NumberFormat, NumberRegion, RegionalPreferences};
use numlex_core::sheet::LineResult;
use numlex_core::answer::Answer;
use numlex_core::names::Value;
use numlex_core::typing::Typing;
use numlex_core::units::custom::{self, CustomUnitRow, CustomUnitStatus};
use numlex_core::units::UnitContext;
use numlex_core::weather::WeatherContext;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    /// Year, month, day.
    pub today: (i64, i64, i64),
    pub decimal_separator: String,
    pub grouping_separator: String,
    pub region: Region,
    pub decimal_places: usize,
    pub show_thousands: bool,
    pub compact: bool,
    #[serde(default)]
    pub presentation: Look,
    /// Converts lone quantities, such as `3 km`, to this system.
    #[serde(default)]
    pub local_units: Option<System>,
    #[serde(default)]
    pub typing: TypingOptions,
    #[serde(default)]
    pub total: TotalOptions,
    #[serde(default)]
    pub constants: Vec<Constant>,
    #[serde(default)]
    pub units: Vec<CustomUnit>,
    #[serde(default)]
    pub tax: TaxOptions,
    #[serde(default)]
    pub temporal: TemporalOptions,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TemporalOptions {
    pub hours_per_workday: f64,
    pub holiday_region: String,
    pub custom_time_zones: Vec<CustomTimeZone>,
    /// Seconds since 1970; absent falls back to noon UTC on `today`.
    pub now: Option<f64>,
    pub time_zone: Option<String>,
    pub utc_offset_seconds: Option<i32>,
    pub locale_region: Option<String>,
    pub clock_style: Option<String>,
    pub language: Option<String>,
}

impl Default for TemporalOptions {
    fn default() -> Self {
        TemporalOptions {
            hours_per_workday: 8.0,
            holiday_region: "automatic".into(),
            custom_time_zones: Vec::new(),
            now: None,
            time_zone: None,
            utc_offset_seconds: None,
            locale_region: None,
            clock_style: None,
            language: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TaxOptions {
    pub preset: String,
    pub name: String,
    pub rate_percent: Option<f64>,
}

impl Default for TaxOptions {
    fn default() -> Self {
        TaxOptions { preset: String::new(), name: "Sales Tax".into(), rate_percent: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Region {
    /// `1,234.5`, as in sheets made before regions existed.
    Standard,
    System,
    NorthAmerica,
    WesternEurope,
    EasternEurope,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Look {
    pub notation: NotationName,
    /// Used by the custom notation.
    pub pattern: String,
    /// Used by fractions.
    pub max_denominator: u32,
    pub negative: NegativeName,
    pub currency: CurrencyName,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotationName {
    #[default]
    Automatic,
    Decimal,
    Scientific,
    Engineering,
    Fraction,
    Timespan,
    Custom,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NegativeName {
    #[default]
    Minus,
    Parentheses,
    TrailingMinus,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CurrencyName {
    #[default]
    Before,
    BeforeSpaced,
    After,
    AfterSpaced,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum System {
    Metric,
    Us,
    Uk,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TypingOptions {
    pub pad_operators: bool,
    pub replace_asterisk: bool,
    pub replace_backtick: bool,
    pub quick_operators: bool,
    pub group_numbers: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TotalOptions {
    pub statistic: Statistic,
    /// Lines that other lines link to.
    pub include_linked: bool,
    pub include_variables: bool,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Statistic {
    #[default]
    Sum,
    Average,
    Count,
    Median,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Constant {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CustomUnit {
    pub name: String,
    pub definition: String,
}

impl Default for TotalOptions {
    fn default() -> Self {
        TotalOptions { statistic: Statistic::Sum, include_linked: true, include_variables: true }
    }
}

impl From<TypingOptions> for Typing {
    fn from(options: TypingOptions) -> Typing {
        Typing {
            pad_operators: options.pad_operators,
            replace_asterisk: options.replace_asterisk,
            replace_backtick: options.replace_backtick,
            quick_operators: options.quick_operators,
            group_numbers: options.group_numbers,
        }
    }
}

/// The settings as the engine takes them.
pub struct Prepared<'a> {
    format: NumberFormat,
    units: UnitContext,
    rates: &'a Rates,
    today: Date,
    local_units: Option<UnitSystem>,
    decimal_places: usize,
    temporal: numlex_core::temporal::TemporalContext,
    /// The constants.
    pub names: Names,
    pub presentation: Presentation,
    /// Whether answers differ from the automatic notation.
    pub is_presented: bool,
    max_denominator: u32,
    pattern: Option<Pattern>,
    financial: FinancialContext,
    constant_rows: Vec<ConstantStatus>,
    unit_rows: Vec<CustomUnitStatus>,
}

impl Prepared<'_> {
    pub fn format(&self) -> &NumberFormat {
        &self.format
    }

    pub fn places(&self) -> usize {
        self.decimal_places
    }

    pub fn context<'a>(&'a self, random: Option<&'a RandomContext>) -> Context<'a> {
        self.context_with(random, None, None)
    }

    /// The context with weather and geography snapshots threaded through.
    pub fn context_with<'a>(
        &'a self,
        random: Option<&'a RandomContext>,
        weather: Option<&'a WeatherContext>,
        geo: Option<&'a GeoContext>,
    ) -> Context<'a> {
        Context {
            format: &self.format,
            units: &self.units,
            rates: self.rates,
            financial: Some(&self.financial),
            today: self.today,
            random,
            local_units: self.local_units,
            decimal_places: self.decimal_places,
            temporal: Some(&self.temporal),
            weather,
            geo,
        }
    }

    /// The global look with one line's notation override applied.
    pub fn presentation_with(&self, notation: &str) -> Presentation {
        let mut presentation = self.presentation.clone();
        presentation.notation = match notation {
            "automatic" => Notation::Automatic,
            "decimal" => Notation::Decimal,
            "scientific" => Notation::Scientific,
            "engineering" => Notation::Engineering,
            "fraction" => Notation::Fraction { max_denominator: self.max_denominator },
            "timespan" => Notation::Timespan,
            "custom" => self
                .pattern
                .clone()
                .map(|pattern| Notation::Custom(Box::new(pattern)))
                .unwrap_or(Notation::Automatic),
            _ => presentation.notation,
        };
        presentation
    }

    pub fn custom_pattern_valid(&self) -> bool {
        self.pattern.is_some()
    }
}

impl Environment {
    pub fn prepare<'a>(&self, rates: &'a Rates) -> Prepared<'a> {
        let (year, month, day) = self.today;
        let today = Date::new(year, month, day);
        let mut format = self.number_format();
        if matches!(self.region, Region::System) {
            if let Some(style) = match self.temporal.clock_style.as_deref() {
                Some("twentyFourHour") => Some(ClockStyle::TwentyFourHour),
                Some("twelveHour") => Some(ClockStyle::TwelveHour),
                _ => None,
            } {
                format.clock_style = style;
            }
        }
        let fallback = TemporalContext::default_from(today, &format);
        let now = self
            .temporal
            .now
            .and_then(utc_from_seconds)
            .unwrap_or(fallback.now);
        let zone = self
            .temporal
            .time_zone
            .as_deref()
            .filter(|name| !name.is_empty())
            .and_then(Zone::from_identifier)
            .or_else(|| self.temporal.utc_offset_seconds.map(Zone::Fixed))
            .unwrap_or(fallback.time_zone);
        let clock_style = match self.temporal.clock_style.as_deref() {
            Some("twelveHour") => ClockStyle::TwelveHour,
            Some("twentyFourHour") => ClockStyle::TwentyFourHour,
            _ => format.clock_style(),
        };
        let language = self
            .temporal
            .language
            .as_deref()
            .and_then(AppLanguage::from_code)
            .unwrap_or(AppLanguage::En);
        let locale_region = self
            .temporal
            .locale_region
            .clone()
            .filter(|region| !region.is_empty())
            .or_else(|| format.locale_region().map(str::to_owned));
        let preferences = TemporalPreferences::new(
            self.temporal.hours_per_workday,
            self.temporal.holiday_region.clone(),
            self.temporal.custom_time_zones.clone(),
        );
        let temporal = TemporalContext::new(
            now,
            zone,
            clock_style,
            language,
            preferences,
            locale_region,
        );
        let presentation = self.presentation.read();
        let max_denominator = self.presentation.max_denominator.clamp(2, 10_000);
        let pattern = Pattern::parse(&self.presentation.pattern);
        let mut prepared = Prepared {
            format,
            units: UnitContext::default(),
            rates,
            today,
            local_units: self.local_units.map(|system| match system {
                System::Metric => UnitSystem::Metric,
                System::Us => UnitSystem::Us,
                System::Uk => UnitSystem::Uk,
            }),
            decimal_places: self.decimal_places,
            temporal,
            names: Names::default(),
            is_presented: presentation != Presentation::default(),
            presentation,
            max_denominator,
            pattern,
            financial: FinancialContext::app(TaxPreferences::new(
                self.tax.preset.clone(),
                self.tax.name.clone(),
                self.tax.rate_percent,
            )),
            constant_rows: Vec::new(),
            unit_rows: Vec::new(),
        };
        let rows: Vec<ConstantRow> =
            self.constants.iter().map(|c| ConstantRow { name: c.name.clone(), value: c.value.clone() }).collect();
        let (status, names) = constants::resolve(&rows, &prepared.context(None));
        prepared.constant_rows = status;
        prepared.names = names;

        let row = |(i, unit): (usize, &CustomUnit)| CustomUnitRow {
            id: i.to_string(),
            name: unit.name.clone(),
            definition: unit.definition.clone(),
        };
        let rows: Vec<CustomUnitRow> = self.units.iter().enumerate().map(row).collect();
        let taken: Vec<&str> = prepared.names.entries().iter().map(|entry| entry.name.as_str()).collect();
        let (status, units) = custom::resolve(&rows, &taken);
        prepared.unit_rows = status.into_iter().map(|(status, _)| status).collect();
        prepared.units = units;
        prepared
    }

    /// Pasted text with its numbers in the format of this environment.
    pub fn localize(&self, text: &str) -> String {
        paste::localize(text, &self.number_format())
    }

    pub fn number_format(&self) -> NumberFormat {
        let region = match self.region {
            Region::Standard => return NumberFormat {
                display_grouping: self.show_thousands,
                compact_notation: self.compact,
                ..NumberFormat::legacy()
            },
            Region::System => NumberRegion::System,
            Region::NorthAmerica => NumberRegion::NorthAmerica,
            Region::WesternEurope => NumberRegion::WesternEurope,
            Region::EasternEurope => NumberRegion::EasternEurope,
        };
        let preferences = RegionalPreferences {
            region,
            convert_foreign_on_paste: false,
            show_thousands_separator: self.show_thousands,
            use_compact_notation: self.compact,
        };
        let system = (self.decimal_separator.as_str(), self.grouping_separator.as_str());
        NumberFormat::resolve(Some(&preferences), system)
    }
}

impl Look {
    fn read(&self) -> Presentation {
        Presentation {
            notation: match self.notation {
                NotationName::Automatic => Notation::Automatic,
                NotationName::Decimal => Notation::Decimal,
                NotationName::Scientific => Notation::Scientific,
                NotationName::Engineering => Notation::Engineering,
                NotationName::Fraction => Notation::Fraction { max_denominator: self.max_denominator.clamp(2, 10_000) },
                NotationName::Timespan => Notation::Timespan,
                // The automatic notation until the pattern is usable.
                NotationName::Custom => match Pattern::parse(&self.pattern) {
                    Some(pattern) => Notation::Custom(Box::new(pattern)),
                    None => Notation::Automatic,
                },
            },
            negative: match self.negative {
                NegativeName::Minus => Negative::Minus,
                NegativeName::Parentheses => Negative::Parentheses,
                NegativeName::TrailingMinus => Negative::TrailingMinus,
            },
            currency: match self.currency {
                CurrencyName::Before => CurrencyPlace::Before,
                CurrencyName::BeforeSpaced => CurrencyPlace::BeforeSpaced,
                CurrencyName::After => CurrencyPlace::After,
                CurrencyName::AfterSpaced => CurrencyPlace::AfterSpaced,
            },
        }
    }
}

// What the settings dialog shows next to its controls

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    /// Answers to a few typical lines.
    number: String,
    large: String,
    negative: String,
    money: String,
    time: String,
    /// A call with two arguments, as it has to be typed.
    call: String,
    is_pattern_valid: bool,
    constants: Vec<RowPreview>,
    units: Vec<RowPreview>,
}

/// `text` is the value of a usable row.
#[derive(Debug, Serialize)]
struct RowPreview {
    status: &'static str,
    text: Option<String>,
}

impl Preview {
    pub fn new(environment: &Environment, rates: &Rates) -> Preview {
        let prepared = environment.prepare(rates);
        let places = environment.decimal_places;
        let show = |answer: Answer| {
            prepared.presentation.row(&LineResult::Answer(answer), places, &prepared.format).unwrap_or_default()
        };
        let number = |value: f64, unit: Option<&str>| {
            show(Answer::Number { value, unit: unit.map(str::to_owned), kind: Default::default(), fraction: None })
        };
        let money = |value: f64| Answer::Money { value, code: "USD".into() };
        let format = &prepared.format;
        let constant = |status: &ConstantStatus| RowPreview {
            status: constant_status(status),
            text: match status {
                ConstantStatus::Active(Value::Money { value, code }) => {
                    Some(show(Answer::Money { value: *value, code: code.clone() }))
                }
                ConstantStatus::Active(value) => value.amount().map(|value| number(value, None)),
                _ => None,
            },
        };
        // In metric units, so a definition in feet says something new.
        let metric = Context { local_units: Some(UnitSystem::Metric), ..prepared.context(None) };
        let unit = |(status, unit): (&CustomUnitStatus, &CustomUnit)| RowPreview {
            status: unit_status(*status),
            text: (*status == CustomUnitStatus::Active)
                .then(|| line::evaluate(&unit.definition, &mut prepared.names.clone(), &metric))
                .flatten()
                .filter(|answer| matches!(answer, Answer::Number { unit: Some(_), .. }))
                .map(show),
        };
        Preview {
            number: number(1234.5, None),
            large: number(1_234_567.891, None),
            negative: number(-42.5, None),
            money: show(money(1234.5)),
            time: number(90.0, Some("min")),
            call: format!("max(1{}5{} 2)", format.decimal_separator, format.argument_separator()),
            is_pattern_valid: Pattern::parse(&environment.presentation.pattern).is_some(),
            constants: prepared.constant_rows.iter().map(constant).collect(),
            units: prepared.unit_rows.iter().zip(&environment.units).map(unit).collect(),
        }
    }
}

fn constant_status(status: &ConstantStatus) -> &'static str {
    match status {
        ConstantStatus::Active(_) => "active",
        ConstantStatus::Empty => "empty",
        ConstantStatus::Incomplete => "incomplete",
        ConstantStatus::InvalidName => "invalidName",
        ConstantStatus::Duplicate => "duplicate",
        ConstantStatus::Reserved => "reserved",
        ConstantStatus::InvalidValue => "invalidValue",
        ConstantStatus::UnknownName => "unknownName",
        ConstantStatus::Cycle => "cycle",
        ConstantStatus::ExceedsLimit => "exceedsLimit",
    }
}

fn unit_status(status: CustomUnitStatus) -> &'static str {
    match status {
        CustomUnitStatus::Active => "active",
        CustomUnitStatus::Empty => "empty",
        CustomUnitStatus::Incomplete => "incomplete",
        CustomUnitStatus::InvalidName => "invalidName",
        CustomUnitStatus::Duplicate => "duplicate",
        CustomUnitStatus::BuiltInCollision => "builtIn",
        CustomUnitStatus::ConstantCollision => "constant",
        CustomUnitStatus::InvalidDefinition => "invalidDefinition",
        CustomUnitStatus::UnknownDependency => "unknownUnit",
        CustomUnitStatus::Cycle => "cycle",
        CustomUnitStatus::NonFinite => "notFinite",
        CustomUnitStatus::ExceedsLimit => "exceedsLimit",
    }
}
