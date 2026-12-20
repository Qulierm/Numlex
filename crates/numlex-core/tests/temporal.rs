//! Engine tests for the temporal lanes, preferences and bundled catalogs.

use chrono::{TimeZone, Utc};
use numlex_core::answer::Answer;
use numlex_core::dates::Date;
use numlex_core::line::{self, Context};
use numlex_core::names::Names;
use numlex_core::number::NumericKind;
use numlex_core::rates::Rates;
use numlex_core::region::{NumberFormat, NumberRegion, RegionalPreferences};
use numlex_core::sheet::LineResult;
use numlex_core::temporal::{
    resolve_cities, AppLanguage, City, CityLookup, ClockStyle, CustomTimeZone, HolidayCatalog,
    TemporalContext, TemporalPreferences, TimezoneCatalog, Zone,
};
use numlex_core::units::UnitContext;

fn zone(id: &str) -> Zone {
    Zone::from_identifier(id).expect(id)
}

fn temporal(seconds: f64, zone_id: &str, style: ClockStyle) -> TemporalContext {
    let now = Utc.timestamp_opt(seconds as i64, 0).single().expect("timestamp");
    TemporalContext::new(
        now,
        zone(zone_id),
        style,
        AppLanguage::En,
        TemporalPreferences::defaults(),
        Some("US".into()),
    )
}

fn with_prefs(mut t: TemporalContext, prefs: TemporalPreferences) -> TemporalContext {
    t.preferences = prefs;
    t
}

fn format_for(region: &str) -> NumberFormat {
    match region {
        "legacy" => NumberFormat::legacy(),
        "na" => NumberFormat::resolve(
            Some(&RegionalPreferences { region: NumberRegion::NorthAmerica, ..Default::default() }),
            (".", ","),
        ),
        "west" => NumberFormat::resolve(
            Some(&RegionalPreferences { region: NumberRegion::WesternEurope, ..Default::default() }),
            (".", ","),
        ),
        "east" => NumberFormat::resolve(
            Some(&RegionalPreferences { region: NumberRegion::EasternEurope, ..Default::default() }),
            (".", ","),
        ),
        _ => panic!("unknown format {region}"),
    }
}

fn evaluate(line: &str, format: &NumberFormat, t: &TemporalContext) -> Option<Answer> {
    let units = UnitContext::default();
    let rates = Rates::default();
    let context = Context {
        format,
        units: &units,
        rates: &rates,
        financial: None,
        today: Date::new(2024, 6, 15),
        random: None,
        local_units: None,
        decimal_places: 10,
        temporal: Some(t),
        weather: None,
        geo: None,
    };
    line::evaluate(line, &mut Names::default(), &context)
}

fn text(line: &str, format: &NumberFormat, t: &TemporalContext) -> Option<String> {
    let answer = evaluate(line, format, t)?;
    numlex_core::display::row(&LineResult::Answer(answer), 10, format)
}

fn error(line: &str, format: &NumberFormat, t: &TemporalContext) -> Option<String> {
    match evaluate(line, format, t)? {
        Answer::Error(message) => Some(message.into_owned()),
        _ => None,
    }
}

#[test]
fn not_implemented_examples_are_answered() {
    let legacy = NumberFormat::legacy();
    let tz = temporal(1718445600.0, "Europe/Paris", ClockStyle::TwelveHour); // 2024-06-15 12:00 Paris
    for (line, expected) in [
        ("time in Tokyo", "7:00 pm"),
        ("Moscow time", "1:00 pm"),
        ("3pm London in Tokyo", "11:00 pm"),
        ("difference between London and Tokyo", "8 h"),
        ("6pm", "6:00 pm"),
        ("3:30pm + 2 hours", "5:30 pm"),
        ("9:00 to 17:30", "8 h 30 min"),
        ("01:02:03 + 00:10:00", "01:12:03"),
    ] {
        assert_eq!(text(line, &legacy, &tz).as_deref(), Some(expected), "{line}");
    }
    assert_eq!(
        error("14:30 - 9:15", &legacy, &tz).as_deref(),
        Some("Clock values cannot be combined directly")
    );

    let ts = temporal(1554112800.0, "Europe/Paris", ClockStyle::TwelveHour); // 2019-04-01 12:00 Paris
    for (line, expected) in [
        ("current timestamp", "1,554,112,800"),
        ("2024-05-01T10:30:00Z to date", "May 1, 2024 10:30:00 am"),
        ("1700000000 to date", "Nov 14, 2023 11:13:20 pm"),
        ("April 1, 2019 3:30pm as iso8601", "2019-04-01T15:30:00+02:00"),
    ] {
        assert_eq!(text(line, &legacy, &ts).as_deref(), Some(expected), "{line}");
    }

    for (line, expected) in [
        ("01:00:00:00 at 24 fps", "01:00:00:00"),
        ("100 frames at 24 fps", "00:00:04:04"),
        ("15.6k frames / 24 fps", "650 s"),
    ] {
        assert_eq!(text(line, &legacy, &ts).as_deref(), Some(expected), "{line}");
    }

    let special = temporal(1736942400.0, "UTC", ClockStyle::TwelveHour); // 2025-01-15 12:00 UTC
    for (line, expected) in [
        ("days until Christmas", "344 days"),
        ("Easter 2027", "Mar 28, 2027"),
        ("3h 5m 10s as timespan", "3 hours 5 minutes 10 seconds"),
        ("120 minutes as timespan", "2 hours"),
        ("01:02:03 as timespan", "1 hour 2 minutes 3 seconds"),
    ] {
        assert_eq!(text(line, &legacy, &special).as_deref(), Some(expected), "{line}");
    }

    let prefs = TemporalPreferences::new(8.0, "US", Vec::new());
    let work = with_prefs(temporal(1736942400.0, "UTC", ClockStyle::TwelveHour), prefs);
    for (line, expected) in [
        ("today + 10 workdays", "Jan 30"),
        ("55h in work days", "6.875 workdays"),
        ("workdays between May 1 and June 3", "22 workdays"),
        ("$500/workday * 4 weeks", "$10,000.00"),
        ("workdays in 3 weeks", "15 workdays"),
        ("work hours in June", "160 h"),
    ] {
        assert_eq!(text(line, &legacy, &work).as_deref(), Some(expected), "{line}");
    }
}

#[test]
fn preferences_defaults_and_clamps() {
    let defaults = TemporalPreferences::defaults();
    assert_eq!(defaults.hours_per_workday, 8.0);
    assert_eq!(defaults.holiday_region, "automatic");
    assert!(defaults.custom_time_zones.is_empty());
    assert_eq!(TemporalPreferences::clamped_hours(0.0), 1.0);
    assert_eq!(TemporalPreferences::clamped_hours(99.0), 24.0);
    assert_eq!(TemporalPreferences::clamped_hours(f64::NAN), 8.0);
    assert_eq!(TemporalPreferences::clamped_hours(f64::INFINITY), 8.0);
    let many: Vec<CustomTimeZone> =
        (0..150).map(|i| CustomTimeZone::new(format!("z{i}"), "Europe/Paris")).collect();
    let prefs = TemporalPreferences::new(12.0, "", many);
    assert_eq!(prefs.hours_per_workday, 12.0);
    assert_eq!(prefs.holiday_region, "automatic");
    assert_eq!(prefs.custom_time_zones.len(), TemporalPreferences::MAX_CUSTOM_TIME_ZONES);
    let valid = CustomTimeZone::new("Paris", "Europe/Paris");
    assert!(valid.is_valid());
    assert!(!CustomTimeZone::new("Nowhere", "Not/AZone").is_valid());
    assert!(!CustomTimeZone::new("   ", "Europe/Paris").is_valid());
}

#[test]
fn preferences_tolerant_decode_and_roundtrip() {
    let defaults = TemporalPreferences::defaults();
    let parse = |text: &str| serde_json::from_str::<TemporalPreferences>(text).unwrap();
    assert_eq!(parse("{}"), defaults);
    assert_eq!(parse(r#"{"hoursPerWorkday": "eight"}"#), defaults);
    assert_eq!(parse("42"), defaults);
    assert_eq!(parse(r#"{"hoursPerWorkday": 80}"#).hours_per_workday, 24.0);
    let partial = parse(r#"{"holidayRegion": "US"}"#);
    assert_eq!(partial.holiday_region, "US");
    assert_eq!(partial.hours_per_workday, 8.0);
    let zones = parse(r#"{"customTimeZones": [{"nope": 1}]}"#);
    assert_eq!(zones.custom_time_zones.len(), 1);
    assert!(!zones.custom_time_zones[0].is_valid());
    let mut prefs = TemporalPreferences::defaults();
    prefs.hours_per_workday = 7.5;
    prefs.holiday_region = "US".into();
    prefs.custom_time_zones = vec![CustomTimeZone::new("Paris", "Europe/Paris")];
    let json = serde_json::to_string(&prefs).unwrap();
    let back: TemporalPreferences = serde_json::from_str(&json).unwrap();
    assert_eq!(back, prefs);
}

#[test]
fn clock_style_follows_the_number_format() {
    assert_eq!(format_for("legacy").clock_style(), ClockStyle::TwelveHour);
    assert_eq!(format_for("na").clock_style(), ClockStyle::TwelveHour);
    assert_eq!(format_for("west").clock_style(), ClockStyle::TwentyFourHour);
    assert_eq!(format_for("east").clock_style(), ClockStyle::TwentyFourHour);
    let west = format_for("west");
    let t = temporal(1700000000.0, "UTC", ClockStyle::TwentyFourHour);
    assert_eq!(text("3:30pm + 2 hours 15 minutes", &west, &t).as_deref(), Some("17:45"));
}

#[test]
fn clock_and_laptime_presentation() {
    let t12 = temporal(1700000000.0, "Europe/Paris", ClockStyle::TwelveHour);
    let t24 = temporal(1700000000.0, "Europe/Paris", ClockStyle::TwentyFourHour);
    assert_eq!(t12.clock_text(17, 45, 0, false, 0), "5:45 pm");
    assert_eq!(t12.clock_text(9, 5, 0, false, 0), "9:05 am");
    assert_eq!(t12.clock_text(0, 0, 0, false, 0), "12:00 am");
    assert_eq!(t12.clock_text(12, 30, 7, true, 0), "12:30:07 pm");
    assert_eq!(t24.clock_text(17, 45, 0, false, 0), "17:45");
    assert_eq!(t24.clock_text(5, 5, 0, false, 0), "05:05");
    assert_eq!(t12.clock_text(2, 0, 0, false, 1), "Tomorrow 2:00 am");
    assert_eq!(t24.clock_text(23, 30, 0, false, -1), "Yesterday 23:30");
    assert_eq!(TemporalContext::laptime_text(2.0 * 3600.0 + 11.0 * 60.0 + 57.0), "02:11:57");
    assert_eq!(TemporalContext::laptime_text(1.5), "00:00:01.50");
    assert_eq!(TemporalContext::laptime_text(-90.0), "-00:01:30");
    assert_eq!(TemporalContext::laptime_text(0.0), "00:00:00");
    assert_eq!(t12.today_local(), (2023, 11, 14));
    assert_eq!(TemporalContext::MAX_YEAR_SPAN, 5000);
}

#[test]
fn context_default_when_temporal_is_absent() {
    let format = NumberFormat::legacy();
    let units = UnitContext::default();
    let rates = Rates::default();
    let context = Context {
        format: &format,
        units: &units,
        rates: &rates,
        financial: None,
        today: Date::new(2026, 3, 15),
        random: None,
        local_units: None,
        decimal_places: 10,
        temporal: None,
        weather: None,
        geo: None,
    };
    let answer = line::evaluate("time in Paris", &mut Names::default(), &context).unwrap();
    let text = numlex_core::display::row(&LineResult::Answer(answer), 10, &format);
    assert_eq!(text.as_deref(), Some("1:00 pm"));
}

#[test]
fn custom_timezone_aliases_in_the_lane() {
    let legacy = NumberFormat::legacy();
    let base = temporal(1718445600.0, "Europe/Paris", ClockStyle::TwelveHour);
    let active = with_prefs(
        base.clone(),
        TemporalPreferences::new(
            8.0,
            "automatic",
            vec![CustomTimeZone::new("HQ", "Asia/Tokyo")],
        ),
    );
    assert_eq!(text("time in HQ", &legacy, &active).as_deref(), Some("7:00 pm"));
    assert_eq!(text("time in   hq ", &legacy, &active).as_deref(), Some("7:00 pm"));
    let broken = with_prefs(
        base.clone(),
        TemporalPreferences::new(
            8.0,
            "automatic",
            vec![CustomTimeZone::new("HQ", "Not/AZone")],
        ),
    );
    assert!(matches!(
        evaluate("time in HQ", &legacy, &broken),
        Some(Answer::Error(_))
    ));
    let thief = with_prefs(
        base.clone(),
        TemporalPreferences::new(
            8.0,
            "automatic",
            vec![CustomTimeZone::new("Paris", "Asia/Tokyo")],
        ),
    );
    assert_eq!(text("time in Paris", &legacy, &thief).as_deref(), Some("12:00 pm"));
    assert_eq!(
        error("time in HQ", &legacy, &base).as_deref(),
        Some("Unknown timezone")
    );
}

#[test]
fn work_calendar_region_resolution_and_errors() {
    let legacy = NumberFormat::legacy();
    let now = 1736942400.0; // 2025-01-15 12:00 UTC
    let us = temporal(now, "UTC", ClockStyle::TwelveHour);
    let us = with_prefs(us, TemporalPreferences::new(8.0, "US", Vec::new()));
    assert_eq!(text("3 July to 7 July in workdays", &legacy, &us).as_deref(), Some("1 workday"));
    let de = with_prefs(
        temporal(now, "UTC", ClockStyle::TwelveHour),
        TemporalPreferences::new(8.0, "DE", Vec::new()),
    );
    assert_eq!(text("3 July to 7 July in workdays", &legacy, &de).as_deref(), Some("2 workdays"));
    let zz = with_prefs(
        temporal(now, "UTC", ClockStyle::TwelveHour),
        TemporalPreferences::new(8.0, "ZZ", Vec::new()),
    );
    assert_eq!(
        error("workdays from April 12 to June 15", &legacy, &zz).as_deref(),
        Some("Unsupported holiday region: ZZ")
    );
    assert_eq!(text("workdays in 3 weeks", &legacy, &zz).as_deref(), Some("15 workdays"));
    // Automatic resolution through the format's region.
    let west = format_for("west");
    let mut auto_de = temporal(now, "UTC", ClockStyle::TwentyFourHour);
    auto_de.locale_region = Some("DE".into());
    let auto_de = with_prefs(auto_de, TemporalPreferences::defaults());
    assert_eq!(text("3 July to 7 July in workdays", &west, &auto_de).as_deref(), Some("2 workdays"));
    let auto_us = with_prefs(
        temporal(now, "UTC", ClockStyle::TwelveHour),
        TemporalPreferences::defaults(),
    );
    assert_eq!(text("3 July to 7 July in workdays", &legacy, &auto_us).as_deref(), Some("1 workday"));
    // Out-of-coverage year fails strictly.
    let future = with_prefs(
        temporal(4072161600.0, "UTC", ClockStyle::TwelveHour),
        TemporalPreferences::new(8.0, "US", Vec::new()),
    );
    assert_eq!(
        error("workdays from April 12 to June 15", &legacy, &future).as_deref(),
        Some("No holiday calendar for US 2099")
    );
    let nine = with_prefs(
        temporal(now, "UTC", ClockStyle::TwelveHour),
        TemporalPreferences::new(9.0, "US", Vec::new()),
    );
    assert_eq!(text("work hours in June", &legacy, &nine).as_deref(), Some("180 h"));
    let eleven = with_prefs(
        temporal(now, "UTC", ClockStyle::TwelveHour),
        TemporalPreferences::new(11.0, "US", Vec::new()),
    );
    assert_eq!(text("55h in work days", &legacy, &eleven).as_deref(), Some("5 workdays"));
}

#[test]
fn timezone_catalog_contents_and_aliases() {
    let catalog = TimezoneCatalog::shared().expect("bundled timezone catalog loads");
    assert!(catalog.zones.len() >= 300);
    assert!(catalog.alias_count() >= 200);
    assert!(catalog.cities.len() >= 5000);
    assert!(catalog.countries.len() >= 150);
    assert!(catalog.airports.len() >= 20000);
    assert!(!catalog.iana_version.is_empty());
    for zone_name in &catalog.zones {
        assert!(catalog.is_available(zone_name), "{zone_name} is available");
    }
    for (city, expected) in [
        ("Paris", "Europe/Paris"),
        ("Tokyo", "Asia/Tokyo"),
        ("Sydney", "Australia/Sydney"),
        ("Chicago", "America/Chicago"),
        ("Vancouver", "America/Vancouver"),
        ("Seattle", "America/Los_Angeles"),
        ("Moscow", "Europe/Moscow"),
    ] {
        assert_eq!(catalog.zone_for_city(city), CityLookup::Zone(expected.into()), "{city}");
    }
    assert_eq!(catalog.zone_for_country("JP"), Some("Asia/Tokyo".into()));
    assert_eq!(catalog.zone_for_country("TH"), Some("Asia/Bangkok".into()));
    assert_eq!(catalog.zone_for_country("jp"), Some("Asia/Tokyo".into()));
    assert_eq!(catalog.zone_for_country("ZZ"), None);
    assert_eq!(catalog.zone_for_airport_code("LAX"), Some("America/Los_Angeles".into()));
    assert_eq!(catalog.zone_for_airport_code("lax"), Some("America/Los_Angeles".into()));
    assert_eq!(catalog.zone_for_airport_code("KLAX"), Some("America/Los_Angeles".into()));
    assert_eq!(catalog.zone_for_airport_code("EGLL"), Some("Europe/London".into()));
    assert_eq!(catalog.zone_for_airport_code("RJTT"), Some("Asia/Tokyo".into()));
    assert_eq!(catalog.zone_for_airport_code("ZZZZ"), None);
    assert_eq!(catalog.canonical_zone("US/Pacific"), Some("America/Los_Angeles".into()));
    assert_eq!(catalog.canonical_zone("America/Los_Angeles"), Some("America/Los_Angeles".into()));
    assert_eq!(catalog.canonical_zone("america/los_angeles"), Some("America/Los_Angeles".into()));
    assert_eq!(catalog.canonical_zone("Not/AZone"), None);
    assert!(!catalog.is_available("Not/AZone"));
    assert_eq!(catalog.zone_for_city("  PARIS "), CityLookup::Zone("Europe/Paris".into()));
    assert_eq!(catalog.zone_for_city("Zürich"), CityLookup::Zone("Europe/Zurich".into()));
    assert_eq!(catalog.zone_for_city("Zuerich"), CityLookup::Zone("Europe/Zurich".into()));
    assert_eq!(catalog.zone_for_city("   "), CityLookup::Unknown);
    assert_eq!(catalog.zone_for_city("Nowhereville"), CityLookup::Unknown);
    assert_eq!(catalog.zone_for_city("Portland, US"), CityLookup::Zone("America/Los_Angeles".into()));
    assert_eq!(catalog.zone_for_city("Portland, ZZ"), CityLookup::Unknown);
    let city = |name: &str, country: &str, population: i64, zone: &str| City {
        name: name.into(),
        ascii_name: name.into(),
        country: country.into(),
        population,
        zone: zone.into(),
    };
    assert_eq!(
        resolve_cities(vec![
            city("Springfield", "US", 120_000, "America/Chicago"),
            city("Springfield", "US", 60_000, "America/New_York"),
        ]),
        CityLookup::Zone("America/Chicago".into())
    );
    match resolve_cities(vec![
        city("Twinville", "US", 100_000, "America/Chicago"),
        city("Twinville", "CA", 100_000, "America/Toronto"),
    ]) {
        CityLookup::Ambiguous(candidates) => assert_eq!(candidates.len(), 2),
        other => panic!("expected ambiguity, got {other:?}"),
    }
    assert_eq!(resolve_cities(Vec::new()), CityLookup::Unknown);
    assert_eq!(numlex_core::temporal::timezone_catalog::normalized_name("Zürich"), "zurich");
    assert_eq!(
        numlex_core::temporal::timezone_catalog::normalized_name("  San   José "),
        "san jose"
    );
    assert_eq!(numlex_core::temporal::timezone_catalog::normalized_name("ST. LOUIS"), "st louis");
}

#[test]
fn timezone_catalog_fails_closed_on_broken_resources() {
    let manifest = include_str!("../../../resources/NumlexTimezones/sources.json");
    let iana = include_str!("../../../resources/NumlexTimezones/iana-zones.tsv");
    let cities = include_str!("../../../resources/NumlexTimezones/cities.tsv");
    let countries = include_str!("../../../resources/NumlexTimezones/countries.tsv");
    let names = include_str!("../../../resources/NumlexTimezones/country-names.tsv");
    let airports = include_str!("../../../resources/NumlexTimezones/airports.tsv");
    assert!(TimezoneCatalog::load_checked(manifest, iana, cities, countries, names, airports).is_ok());
    let tampered = format!("{cities}Paris\tParis\tFR\t2138551\tMars/Olympus\n");
    let error = match TimezoneCatalog::load_checked(manifest, iana, &tampered, countries, names, airports) {
        Ok(_) => panic!("tampered cities must fail"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("cities.tsv"));
    let missing = "{}";
    assert!(TimezoneCatalog::load_checked(missing, iana, cities, countries, names, airports).is_err());
    assert!(TimezoneCatalog::load_checked("{", iana, cities, countries, names, airports).is_err());
}

#[test]
fn holiday_catalog_integrity_and_contents() {
    let catalog = HolidayCatalog::shared().expect("bundled holiday catalog loads");
    assert_eq!(catalog.countries.len(), 25);
    assert_eq!(catalog.version, "2026.1");
    assert!(!catalog.attribution.is_empty());
    assert!(!catalog.license.is_empty());
    assert_eq!(catalog.year_range, (2019, 2035));
    let western = [
        "US", "GB", "DE", "FR", "IT", "ES", "CA", "AU", "BR", "MX", "NL", "PL", "SE", "CH",
        "AT", "BE", "PT", "IE", "NZ", "ZA",
    ];
    for country in western {
        for year in 2019..=2035 {
            assert!(catalog.is_holiday(country, year, 12, 25), "{country} {year} Christmas");
        }
    }
    for (country, month, day) in [
        ("US", 7, 4),
        ("FR", 7, 14),
        ("DE", 10, 3),
        ("JP", 1, 1),
        ("CN", 10, 1),
        ("IN", 8, 15),
        ("KR", 3, 1),
        ("MX", 9, 16),
        ("NZ", 2, 6),
        ("ZA", 4, 27),
    ] {
        assert!(catalog.is_holiday(country, 2025, month, day), "{country} {month}/{day}");
    }
    for country in &catalog.countries {
        assert!(catalog.holiday_count(country) >= 30, "{country} coverage");
    }
    let manifest = include_str!("../../../resources/NumlexHolidays/sources.json");
    let holidays = include_str!("../../../resources/NumlexHolidays/holidays.tsv");
    assert!(HolidayCatalog::load_checked(manifest, holidays).is_ok());
    let tampered = format!("{holidays}US\t2025-01-02\tholiday\n");
    assert!(HolidayCatalog::load_checked(manifest, &tampered).is_err());
    assert!(HolidayCatalog::load_checked(manifest, "# empty\n").is_err());
}

#[test]
fn special_date_computus_known_years() {
    let known = [
        (1583, 4, 10),
        (1900, 4, 15),
        (2000, 4, 23),
        (2016, 3, 27),
        (2021, 4, 4),
        (2022, 4, 17),
        (2023, 4, 9),
        (2024, 3, 31),
        (2025, 4, 20),
        (2026, 4, 5),
        (2027, 3, 28),
        (2030, 4, 21),
        (2038, 4, 25),
        (2100, 3, 28),
    ];
    for (year, month, day) in known {
        let date = numlex_core::dates::easter(year).unwrap();
        assert_eq!((date.month, date.day), (month, day), "{year} Easter");
    }
    assert!(numlex_core::dates::easter(1500).is_none());
    assert!(numlex_core::dates::easter(5000).is_none());
    assert_eq!(numlex_core::temporal::special_date::day_named("Christmas", 2026), Some(Date::new(2026, 12, 25)));
    assert_eq!(numlex_core::temporal::special_date::day_named("Easter", 2027), Some(Date::new(2027, 3, 28)));
    assert_eq!(numlex_core::temporal::special_date::day_named("Easter", 2025), Some(Date::new(2025, 4, 20)));
}

#[test]
fn timespan_notation_and_invalid_body() {
    let legacy = NumberFormat::legacy();
    let t = temporal(1554112800.0, "UTC", ClockStyle::TwelveHour);
    let value = evaluate("4.54 hours", &legacy, &t).unwrap();
    let result = LineResult::Answer(value);
    let notation = numlex_core::presentation::Notation::Timespan;
    let presentation = numlex_core::presentation::Presentation { notation, ..Default::default() };
    assert_eq!(
        presentation.row(&result, 10, &legacy).as_deref(),
        Some("4 hours 32 minutes 24 seconds")
    );
    let plain = evaluate("5", &legacy, &t).unwrap();
    assert_eq!(
        presentation.row(&LineResult::Answer(plain), 10, &legacy).as_deref(),
        Some("5")
    );
    assert_eq!(
        error("5 kg as timespan", &legacy, &t).as_deref(),
        Some("Invalid expression")
    );
    let negative = evaluate("-5.5 minutes as timespan", &legacy, &t).unwrap();
    assert_eq!(
        numlex_core::display::row(&LineResult::Answer(negative), 10, &legacy).as_deref(),
        Some("-5 min 30 s")
    );
    let kind = match evaluate("3h 5m 10s as timespan", &legacy, &t).unwrap() {
        Answer::Number { kind, .. } => kind,
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(kind, NumericKind::Timespan);
}

#[test]
fn temporal_answers_are_never_versioned_as_totals() {
    let legacy = NumberFormat::legacy();
    let t = temporal(1554112800.0, "UTC", ClockStyle::TwelveHour);
    for line in [
        "current timestamp",
        "3:30pm",
        "01:02:03 as laptime",
        "2019-04-01T15:30:00 to date",
        "01:00:00:00 at 24 fps",
        "100 frames at 24 fps",
    ] {
        let answer = evaluate(line, &legacy, &t).unwrap();
        let line_result = LineResult::Answer(answer);
        assert_eq!(numlex_core::display::amount(&numlex_core::sheet::SheetLine {
            source_line_index: 0,
            result: line_result,
            is_total: false,
            metadata: numlex_core::sheet::SheetLineMetadata::Ordinary,
            is_dynamic: false,
        }), None, "{line}");
    }
}

#[test]
fn temporal_answers_never_become_answer_tokens() {
    let legacy = NumberFormat::legacy();
    let t = temporal(1554112800.0, "Europe/Paris", ClockStyle::TwelveHour);
    let units = UnitContext::default();
    let rates = Rates::default();
    let context = Context {
        format: &legacy,
        units: &units,
        rates: &rates,
        financial: None,
        today: Date::new(2019, 4, 1),
        random: None,
        local_units: None,
        decimal_places: 10,
        temporal: Some(&t),
        weather: None,
        geo: None,
    };
    let check_broken = |source: &str| {
        let content = format!("{source}\n\u{fffc}");
        let first_line = source.encode_utf16().count();
        let location = first_line + 1;
        let ids = vec!["a".to_owned(), "b".to_owned()];
        let refs = vec![numlex_core::reference::AnswerReference {
            source_line_id: "a".into(),
            label_line: 1,
            location,
        }];
        let resolved = numlex_core::reference::resolve(
            &content,
            &ids,
            &refs,
            &mut Names::default(),
            &context,
        );
        assert!(
            matches!(resolved.lines[1].result, LineResult::BrokenToken { line: 1 }),
            "{source}: token must stay broken, got {:?}",
            resolved.lines[1].result
        );
        assert!(matches!(
            resolved.tokens[0].state,
            numlex_core::reference::TokenState::Broken { line: 1 }
        ));
    };
    check_broken("April 1, 2019 3:30pm as iso8601");
    check_broken("03:10:20:05 at 30 fps");
    check_broken("6pm");
    check_broken("1559740303.48 to date");
    check_broken("01:02:03 + 01:09:54");

    // A timespan-kind quantity is still an ordinary numeric token.
    let content = "4.54 hours as timespan\n\u{fffc}";
    let first_line = "4.54 hours as timespan".encode_utf16().count();
    let ids = vec!["a".to_owned(), "b".to_owned()];
    let refs = vec![numlex_core::reference::AnswerReference {
        source_line_id: "a".into(),
        label_line: 1,
        location: first_line + 1,
    }];
    let resolved = numlex_core::reference::resolve(
        content,
        &ids,
        &refs,
        &mut Names::default(),
        &context,
    );
    let source_text = numlex_core::display::row(&resolved.lines[0].result, 10, &legacy);
    let token_text = numlex_core::display::row(&resolved.lines[1].result, 10, &legacy);
    assert_eq!(source_text.as_deref(), Some("4 hours 32 minutes 24 seconds"));
    assert_eq!(token_text, source_text);
    match &resolved.tokens[0].state {
        numlex_core::reference::TokenState::ActiveKinded { kind, display, .. } => {
            assert_eq!(*kind, NumericKind::Timespan);
            assert_eq!(display, "4 hours 32 minutes 24 seconds");
        }
        other => panic!("unexpected token state {other:?}"),
    }
}

#[test]
fn temporal_rows_do_not_enter_inline_totals() {
    let legacy = NumberFormat::legacy();
    let t = temporal(1554112800.0, "UTC", ClockStyle::TwelveHour);
    for (line, expected) in [
        ("current timestamp", None),
        ("3:30pm", None),
        ("01:02:03 as laptime", None),
        ("2019-04-01T15:30:00 to date", None),
        ("01:00:00:00 at 24 fps", None),
        ("100 frames at 24 fps", None),
    ] {
        let answer = evaluate(line, &legacy, &t).unwrap();
        let result = LineResult::Answer(answer);
        assert_eq!(
            numlex_core::aggregate::SheetAggregateState::contribution(&result, line),
            expected,
            "{line}"
        );
    }
    // A timecode-lane seconds quantity is excluded too.
    let answer = evaluate("15.6k frames / 24 fps", &legacy, &t).unwrap();
    let result = LineResult::Answer(answer);
    assert_eq!(
        numlex_core::aggregate::SheetAggregateState::contribution(&result, "15.6k frames / 24 fps"),
        None
    );
    assert_eq!(
        numlex_core::display::row(&result, 10, &legacy).as_deref(),
        Some("650 s")
    );
}

#[test]
fn custom_timezone_editor_validation_matrix() {
    use numlex_core::temporal::timezone_editor::{
        active_zones, canonical_name, custom_time_zone_state, custom_time_zone_states,
        generated_time_zone_name, is_built_in_name, is_valid_name_shape,
    };
    use numlex_core::temporal::timezone_editor::CustomTimeZoneState;
    let catalog = TimezoneCatalog::shared();
    let state = |name: &str, id: &str, zones: &[CustomTimeZone], excluding: Option<&str>| {
        custom_time_zone_state(name, id, zones, excluding, catalog)
    };
    assert_eq!(state("", "", &[], None), CustomTimeZoneState::Empty);
    assert_eq!(state("   ", "  ", &[], None), CustomTimeZoneState::Empty);
    assert_eq!(state("Office", "", &[], None), CustomTimeZoneState::Incomplete);
    assert_eq!(state("", "Europe/Paris", &[], None), CustomTimeZoneState::Incomplete);
    assert_eq!(state("123", "Europe/Paris", &[], None), CustomTimeZoneState::InvalidName);
    assert_eq!(state("Paris!", "Europe/Paris", &[], None), CustomTimeZoneState::InvalidName);
    assert_eq!(
        state(&"a".repeat(61), "Europe/Paris", &[], None),
        CustomTimeZoneState::InvalidName
    );
    assert!(!is_valid_name_shape(""));
    assert!(is_valid_name_shape("Office 2"));
    assert_eq!(state("Office", "Not/AZone", &[], None), CustomTimeZoneState::UnknownZone);
    assert_eq!(state("Office", "Europe/Paris", &[], None), CustomTimeZoneState::Active);
    let zones = vec![
        CustomTimeZone::new("Office", "Europe/Paris"),
        CustomTimeZone::new("", ""),
        CustomTimeZone::new("NotaZone", "Nope/Nope"),
    ];
    assert_eq!(
        custom_time_zone_states(&zones, catalog),
        vec![
            CustomTimeZoneState::Active,
            CustomTimeZoneState::Empty,
            CustomTimeZoneState::UnknownZone
        ]
    );
    assert_eq!(active_zones(&zones, catalog).len(), 1);
    let existing = vec![CustomTimeZone::new("My Office", "Europe/Paris")];
    assert_eq!(
        state("  my   OFFICE ", "Asia/Tokyo", &existing, None),
        CustomTimeZoneState::Duplicate
    );
    assert_eq!(
        state("My Office", "Asia/Tokyo", &existing, Some(&existing[0].id)),
        CustomTimeZoneState::Active
    );
    for reserved in ["Paris", "Japan", "JP", "LAX", "PST", "GMT", "GMT+5", "UTC"] {
        assert!(is_built_in_name(reserved, catalog), "{reserved} is bundled");
        assert_eq!(
            state(reserved, "Asia/Tokyo", &[], None),
            CustomTimeZoneState::BuiltInCollision
        );
    }
    assert!(is_built_in_name("Europe/Paris", catalog));
    assert_ne!(
        state("Europe/Paris", "Asia/Tokyo", &[], None),
        CustomTimeZoneState::Active
    );
    assert!(!is_built_in_name("HQ", catalog));
    assert_eq!(state("HQ", "Asia/Tokyo", &[], None), CustomTimeZoneState::Active);
    assert_eq!(canonical_name("  My   Office "), "my office");
    let taken: std::collections::HashSet<String> =
        ["Alias", "alias 2"].iter().map(|s| canonical_name(s)).collect();
    assert_eq!(canonical_name(&generated_time_zone_name(&taken, catalog)), "alias 3");
    let many: Vec<CustomTimeZone> =
        (0..120).map(|i| CustomTimeZone::new(format!("Zone {i}"), "Europe/Paris")).collect();
    let prefs = TemporalPreferences::new(8.0, "automatic", many);
    assert_eq!(prefs.custom_time_zones.len(), TemporalPreferences::MAX_CUSTOM_TIME_ZONES);
    let duplicates = vec![
        CustomTimeZone::new("Office", "Europe/Paris"),
        CustomTimeZone::new(" office ", "Asia/Tokyo"),
    ];
    assert_eq!(
        custom_time_zone_states(&duplicates, catalog),
        vec![CustomTimeZoneState::Duplicate, CustomTimeZoneState::Duplicate]
    );
    assert!(active_zones(&duplicates, catalog).is_empty());
}
