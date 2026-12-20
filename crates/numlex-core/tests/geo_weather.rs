//! Weather, geography, coordinate and DMS behavior ported from Swift 5.0.1.

use numlex_core::answer::Answer;
use numlex_core::dates::Date;
use numlex_core::display;
use numlex_core::geo::{
    DMSParse, DMSParts, DMSTools, GeoContext, GeoCoordinate, GeoEndpoint, GeoPresentation,
    GeoQuery, GeoQueryKind, GeoRefresher, GeoSnapshot, GeoStore, Haversine,
};
use numlex_core::highlight::{self, Role};
use numlex_core::line::{self, Context};
use numlex_core::names::Names;
use numlex_core::rates::Rates;
use numlex_core::reference::{self, AnswerReference, TokenState};
use numlex_core::region::{NumberFormat, NumberRegion, RegionalPreferences};
use numlex_core::sheet::{self, LineResult};
use numlex_core::units::UnitContext;
use numlex_core::weather::{
    self, WeatherContext, WeatherForecastDocument, WeatherGeocodeDocument, WeatherKind,
    WeatherQuery, WeatherRefresher, WeatherSnapshot, WeatherStore,
};
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn west() -> NumberFormat {
    let prefs = RegionalPreferences {
        region: NumberRegion::WesternEurope,
        ..Default::default()
    };
    NumberFormat::resolve(Some(&prefs), (".", ","))
}

fn context<'a>(
    format: &'a NumberFormat,
    units: &'a UnitContext,
    rates: &'a Rates,
    weather: Option<&'a WeatherContext>,
    geo: Option<&'a GeoContext>,
) -> Context<'a> {
    Context {
        format,
        units,
        rates,
        financial: None,
        today: Date::new(2026, 3, 15),
        random: None,
        local_units: None,
        decimal_places: 6,
        temporal: None,
        weather,
        geo,
    }
}

fn eval_with(
    text: &str,
    weather: Option<&WeatherContext>,
    geo: Option<&GeoContext>,
    format: &NumberFormat,
) -> Option<Answer> {
    let units = UnitContext::default();
    let rates = Rates::default();
    let context = context(format, &units, &rates, weather, geo);
    line::evaluate(text, &mut Names::default(), &context)
}

fn sheet_with(
    content: &str,
    weather: Option<&WeatherContext>,
    geo: Option<&GeoContext>,
    format: &NumberFormat,
) -> Vec<sheet::SheetLine> {
    let units = UnitContext::default();
    let rates = Rates::default();
    let context = context(format, &units, &rates, weather, geo);
    sheet::evaluate(content, &mut Names::default(), &context)
}

fn number(answer: Option<Answer>) -> (f64, Option<String>) {
    match answer {
        Some(Answer::Number { value, unit, .. }) => (value, unit),
        other => panic!("expected a number, got {other:?}"),
    }
}

fn london_snapshot() -> WeatherSnapshot {
    WeatherSnapshot::new(
        "london".into(),
        "London".into(),
        "London".into(),
        Some("United Kingdom".into()),
        51.5074,
        -0.1278,
        18.5,
        1_700_000_000.0,
        Some(17.25),
        Some(25.1),
        Some(12.4),
    )
}

fn weather_context() -> WeatherContext {
    let mut context = WeatherContext::default();
    context.snapshots.insert("london".into(), london_snapshot());
    context
}

fn geo_snapshot(key: &str, name: &str, lat: f64, lon: f64) -> GeoSnapshot {
    GeoSnapshot::new(
        key.into(),
        name.into(),
        name.into(),
        None,
        lat,
        lon,
        1_700_000_000.0,
    )
}

fn geo_context() -> GeoContext {
    let mut context = GeoContext::default();
    context.snapshots.insert("london".into(), geo_snapshot("london", "London", 51.5074, -0.1278));
    context.snapshots.insert("paris".into(), geo_snapshot("paris", "Paris", 48.8566, 2.3522));
    context
}

fn temp_dir(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "numlex-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn geocode_value() -> serde_json::Value {
    json!({"results": [{"name": "London", "country": "United Kingdom",
        "latitude": 51.5074, "longitude": -0.1278}]})
}

fn forecast_value() -> serde_json::Value {
    json!({
        "current_units": {"temperature_2m": "°C", "apparent_temperature": "°C"},
        "current": {"temperature_2m": 18.5, "apparent_temperature": 17.25},
        "daily_units": {"temperature_2m_max": "°C", "temperature_2m_min": "°C"},
        "daily": {"temperature_2m_max": [25.1], "temperature_2m_min": [12.4]}
    })
}

// MARK: - Weather grammar, scanning and highlighting

#[test]
fn weather_examples_parse_with_kind_and_place() {
    for (line, kind, place) in [
        ("weather in Paris", WeatherKind::Current, "Paris"),
        ("Paris temperature", WeatherKind::Current, "Paris"),
        ("high in Paris", WeatherKind::High, "Paris"),
        ("low in Paris", WeatherKind::Low, "Paris"),
        ("feels like in Paris", WeatherKind::Apparent, "Paris"),
        ("WEATHER IN London", WeatherKind::Current, "London"),
        ("  High  In  New   York ", WeatherKind::High, "New York"),
        ("FEELS   LIKE in  Paris, France", WeatherKind::Apparent, "Paris, France"),
        ("Kyoto TEMPERATURE", WeatherKind::Current, "Kyoto"),
        ("high in Zürich", WeatherKind::High, "Zürich"),
        ("low in Нижний Новгород", WeatherKind::Low, "Нижний Новгород"),
        ("feels like in 東京", WeatherKind::Apparent, "東京"),
        ("Côte d'Ivoire temperature", WeatherKind::Current, "Côte d'Ivoire"),
        ("weather\tin\tLondon", WeatherKind::Current, "London"),
        ("weather in São Paulo", WeatherKind::Current, "São Paulo"),
        ("weather in St. Louis", WeatherKind::Current, "St. Louis"),
        ("weather in Aix-en-Provence", WeatherKind::Current, "Aix-en-Provence"),
        ("weather in 北京", WeatherKind::Current, "北京"),
    ] {
        let query = WeatherQuery::parse(line).unwrap_or_else(|| panic!("must parse: {line:?}"));
        assert_eq!((query.kind, query.display.as_str()), (kind, place), "{line:?}");
        assert_eq!(query.key, place.to_lowercase(), "{line:?}");
    }
}

#[test]
fn weather_rejects_prose_operators_and_bounds() {
    for line in [
        "weather in",
        "weather in ",
        "weather",
        "weather today",
        "weather inside London",
        "weather in London + 5",
        "weather in London - 5",
        "high in London * 2",
        "weather in London = 3",
        "weather in London #tag",
        "weather in A/B",
        "weather in (London)",
        "weather in 50%",
        "weather in London!",
        "weather in London\u{fffc}",
        "2 + weather in London",
        "high in",
        "low in",
        "feels like in",
        "feels in London",
        "high London",
        "high in London, 5",
        "London high",
        "temperature",
        "// weather in London",
        "# high in London",
        "in London",
        "high in London, 5 %",
    ] {
        assert!(WeatherQuery::parse(line).is_none(), "must reject: {line:?}");
        assert!(WeatherQuery::place_range(line).is_none(), "no range: {line:?}");
    }
    let okay = "a".repeat(100);
    assert!(WeatherQuery::parse(&format!("weather in {okay}")).is_some());
    assert!(WeatherQuery::parse(&format!("weather in {okay}x")).is_none());
    assert!(WeatherQuery::parse("weather in Lon\u{0007}don").is_none());
    assert!(WeatherQuery::parse("weather in London\u{fffc}").is_none());
    for line in ["weather in London", "  weather in London  ", "weather in New York"] {
        let range = WeatherQuery::place_range(line).unwrap();
        assert_eq!(range, WeatherQuery::place_range(line).unwrap());
    }
}

#[test]
fn weather_place_range_and_highlight_match_swift() {
    for (line, start, len) in [
        ("weather in New York", 11, 8),
        ("high in London", 8, 6),
        ("  low in  Paris, France  ", 10, 13),
        ("feels like in Côte d'Ivoire", 14, 13),
        ("San Francisco temperature", 0, 13),
        ("WEATHER IN   New   York", 13, 10),
        ("weather in London", 11, 6),
        ("weather\tin\tTokyo", 11, 5),
        ("weather in São Paulo", 11, 9),
    ] {
        assert_eq!(
            WeatherQuery::place_range(line).unwrap(),
            start..start + len,
            "{line:?}"
        );
    }
    // Highlighting paints exactly the place with the unit (Swift `.conversion`)
    // role, and `in` as a specifier.
    let format = NumberFormat::legacy();
    let units = UnitContext::default();
    let rates = Rates::default();
    let weather = weather_context();
    let context = context(&format, &units, &rates, Some(&weather), None);
    let spans = highlight::spans("weather in London", &mut Names::default(), &context);
    let conversion: Vec<_> = spans[0].iter().filter(|s| s.role == Role::Unit).collect();
    assert_eq!(conversion.len(), 1);
    assert_eq!((conversion[0].range.start, conversion[0].range.end), (11, 17));
    let specifier: Vec<_> = spans[0].iter().filter(|s| s.role == Role::Specifier).collect();
    assert_eq!(specifier.iter().map(|s| (s.range.start, s.range.end)).collect::<Vec<_>>(), vec![(8, 10)]);
    for (line, location, length) in [
        ("high in London", 8, 6),
        ("low in London", 7, 6),
        ("feels like in London", 14, 6),
        ("London temperature", 0, 6),
        ("  high  in  New   York  ", 12, 10),
        ("weather in Aix-en-Provence", 11, 15),
        ("weather in 東京", 11, 2),
    ] {
        let spans = highlight::spans(line, &mut Names::default(), &context);
        let found: Vec<_> = spans[0]
            .iter()
            .filter(|s| s.role == Role::Unit)
            .map(|s| (s.range.start, s.range.len()))
            .collect();
        assert_eq!(found, vec![(location, length)], "{line:?}");
    }
}

#[test]
fn weather_scan_dedupes_by_place_and_signature_is_stable() {
    let content = "weather in Paris\nweather in London\nweather in  paris\n# weather in Rome\n// weather in Oslo\nthe weather in London is nice\nweather today\nweather in London + 5\n";
    let queries = WeatherQuery::scan_queries(content);
    assert_eq!(queries.iter().map(|q| q.key.as_str()).collect::<Vec<_>>(), ["paris", "london"]);
    assert!(WeatherQuery::scan_queries("").is_empty());
    let a = vec![WeatherQuery::parse("weather in Paris").unwrap(), WeatherQuery::parse("weather in London").unwrap()];
    let b = vec![WeatherQuery::parse("weather in London").unwrap(), WeatherQuery::parse("weather in paris").unwrap()];
    assert_eq!(WeatherQuery::signature(&a), WeatherQuery::signature(&b));
    let c = vec![WeatherQuery::parse("weather in Paris").unwrap(), WeatherQuery::parse("weather in Rome").unwrap()];
    assert_ne!(WeatherQuery::signature(&a), WeatherQuery::signature(&c));
    let many = WeatherQuery::scan_queries(
        "weather in London\nhigh in London\nlow in london\nLondon temperature\nfeels like in London\nhigh in Paris\n",
    );
    assert_eq!(many.iter().map(|q| q.key.as_str()).collect::<Vec<_>>(), ["london", "paris"]);
    let tags = WeatherQuery::scan_queries("weather in Paris #travel");
    assert_eq!(tags[0].key, "paris");
    let hostile = "# high in London\n// low in London\nweather in London + 1\nhigh in\n";
    assert!(WeatherQuery::scan_queries(hostile).is_empty());
}

// MARK: - Weather evaluation and context

#[test]
fn weather_evaluation_selects_the_metric_and_stays_quiet_while_loading() {
    let format = NumberFormat::legacy();
    let context = weather_context();
    for (line, value) in [
        ("weather in London", 18.5),
        ("high in London", 25.1),
        ("low in London", 12.4),
        ("feels like in London", 17.25),
        ("London temperature", 18.5),
        ("Weather In LONDON", 18.5),
    ] {
        let (found, unit) = number(eval_with(line, Some(&context), None, &format));
        assert!((found - value).abs() < 1e-12, "{line}: {found}");
        assert_eq!(unit.as_deref(), Some("C°"), "{line}");
    }
    assert!(eval_with("weather in Berlin", Some(&context), None, &format).is_none());
    let pending = WeatherContext {
        pending_keys: ["london".to_owned()].into_iter().collect(),
        ..WeatherContext::default()
    };
    assert!(eval_with("weather in London", Some(&pending), None, &format).is_none());
    let failed = WeatherContext {
        failed_keys: ["london".to_owned()].into_iter().collect(),
        ..WeatherContext::default()
    };
    assert!(matches!(
        eval_with("weather in London", Some(&failed), None, &format),
        Some(Answer::Error(message)) if message == "Weather unavailable"
    ));
    // A stale last-good snapshot wins over the failure mark.
    let mut both = context.clone();
    both.failed_keys.insert("london".into());
    let (found, _) = number(eval_with("weather in London", Some(&both), None, &format));
    assert_eq!(found, 18.5);
    // Weather never mutates names and a declared `weather` keeps working.
    let rows = sheet_with("weather = 5\nweather + 1\nx = 5\nweather in London\nx * 2", Some(&context), None, &format);
    assert!(matches!(rows[0].result, LineResult::Answer(Answer::Variable { .. })));
    assert!(matches!(rows[2].result, LineResult::Answer(Answer::Variable { .. })));
    assert_eq!(number(answer_of(&rows[1].result)).0, 6.0);
    assert_eq!(number(answer_of(&rows[3].result)).0, 18.5);
    assert_eq!(number(answer_of(&rows[4].result)).0, 10.0);
    // Conversion and prose are unaffected.
    let (degrees, unit) = number(eval_with("100 C to F", Some(&context), None, &format));
    assert!((degrees - 212.0).abs() < 1e-9);
    assert_eq!(unit.as_deref(), Some("F°"));
    assert!(eval_with("the weather in London is nice", Some(&context), None, &format).is_none());
    assert!(eval_with("weather today", Some(&context), None, &format).is_none());
    let (temp, unit) = number(eval_with("18 C° to F°", None, None, &format));
    assert!((temp - 64.4).abs() < 1e-9);
    assert_eq!(unit.as_deref(), Some("F°"));
}

fn answer_of(result: &LineResult) -> Option<Answer> {
    match result {
        LineResult::Answer(answer) => Some(answer.clone()),
        _ => None,
    }
}

#[test]
fn weather_snapshot_validation_documents_and_endpoints() {
    let full = london_snapshot();
    assert!(full.is_valid());
    assert_eq!(full.celsius(WeatherKind::Current), Some(18.5));
    assert_eq!(full.celsius(WeatherKind::Apparent), Some(17.25));
    assert_eq!(full.celsius(WeatherKind::High), Some(25.1));
    assert_eq!(full.celsius(WeatherKind::Low), Some(12.4));

    let defaults = WeatherSnapshot::uniform(
        "london".into(),
        "London".into(),
        "London".into(),
        None,
        0.0,
        0.0,
        9.0,
        0.0,
    );
    assert!(defaults.is_valid());
    assert_eq!(defaults.apparent_celsius, Some(9.0));
    assert_eq!(defaults.high_celsius, Some(9.0));
    assert_eq!(defaults.low_celsius, Some(9.0));

    // Legacy cache bytes decode without inventing metrics and are invalid.
    let legacy: serde_json::Value = serde_json::from_str(
        r#"{"queryKey":"london","displayQuery":"London","placeName":"London",
            "latitude":51.5074,"longitude":-0.1278,"temperatureCelsius":18.5,
            "fetchedAt":700000000}"#,
    )
    .unwrap();
    let decoded: WeatherSnapshot = serde_json::from_value(legacy).unwrap();
    assert_eq!(decoded.temperature_celsius, 18.5);
    assert_eq!(decoded.apparent_celsius, None);
    assert_eq!(decoded.high_celsius, None);
    assert_eq!(decoded.low_celsius, None);
    assert!(!decoded.is_valid());
    assert_eq!(decoded.celsius(WeatherKind::High), None);

    let invalid = WeatherSnapshot { high_celsius: Some(99.0), ..full.clone() };
    assert!(!invalid.is_valid());
    let inverted = WeatherSnapshot { high_celsius: Some(5.0), low_celsius: Some(10.0), ..full.clone() };
    assert!(!inverted.is_valid());
    let apparent_hot = WeatherSnapshot { apparent_celsius: Some(500.0), ..full.clone() };
    assert!(!apparent_hot.is_valid());

    // Geocode documents.
    let doc = WeatherGeocodeDocument::parse(&geocode_value()).unwrap();
    let top = doc.top().unwrap();
    assert_eq!(top.name, "London");
    assert_eq!(top.country.as_deref(), Some("United Kingdom"));
    assert_eq!((top.latitude, top.longitude), (51.5074, -0.1278));
    for payload in [
        json!({}),
        json!({"results": []}),
        json!({"results": [{"name": "", "latitude": 0, "longitude": 0}]}),
        json!({"results": [{"name": "X", "latitude": 120, "longitude": 0}]}),
    ] {
        let doc = WeatherGeocodeDocument::parse(&payload).unwrap();
        assert!(doc.top().is_none(), "{payload}");
    }

    // Forecast documents.
    let forecast = WeatherForecastDocument::parse(&forecast_value()).unwrap();
    let metrics = forecast.celsius_metrics().unwrap();
    assert_eq!((metrics.current, metrics.apparent, metrics.high, metrics.low), (18.5, 17.25, 25.1, 12.4));
    assert_eq!(forecast.celsius_temperature(), Some(18.5));
    let mut bad = forecast_value();
    bad["current_units"]["apparent_temperature"] = json!("°F");
    assert!(WeatherForecastDocument::parse(&bad).unwrap().celsius_metrics().is_none());
    let mutations: [fn(&mut serde_json::Value); 6] = [
        |v| { v["current"]["temperature_2m"] = json!(null); },
        |v| { v["current"]["apparent_temperature"] = json!(null); },
        |v| { v["daily"]["temperature_2m_max"] = json!([]); },
        |v| { v["daily"]["temperature_2m_max"] = json!([25.1, 26.0]); },
        |v| { v["daily"]["temperature_2m_max"] = json!([10.0]); v["daily"]["temperature_2m_min"] = json!([20.0]); },
        |v| { v["current"]["temperature_2m"] = json!(80.0); },
    ];
    for mutate in mutations {
        let mut payload = forecast_value();
        mutate(&mut payload);
        let parsed = WeatherForecastDocument::parse(&payload).unwrap();
        assert!(parsed.celsius_metrics().is_none(), "{payload}");
    }
    let mut bare = forecast_value();
    bare.as_object_mut().unwrap().remove("current_units");
    bare.as_object_mut().unwrap().remove("daily_units");
    assert!(WeatherForecastDocument::parse(&bare).unwrap().celsius_metrics().is_some());
    let mut flat = forecast_value();
    flat["daily"]["temperature_2m_max"] = json!([20.0]);
    flat["daily"]["temperature_2m_min"] = json!([20.0]);
    assert!(WeatherForecastDocument::parse(&flat).unwrap().celsius_metrics().is_some());

    // URLs and response validation.
    let geocode_url = weather::WeatherEndpoints::geocode_url("New York");
    assert!(geocode_url.starts_with("https://geocoding-api.open-meteo.com/v1/search?name=New%20York&"));
    assert!(geocode_url.contains("count=1&language=en&format=json"));
    let forecast_url = weather::WeatherEndpoints::forecast_url(51.5074, -0.1278);
    for part in [
        "latitude=51.5074",
        "longitude=-0.1278",
        "current=temperature_2m,apparent_temperature",
        "daily=temperature_2m_max,temperature_2m_min",
        "forecast_days=1",
        "temperature_unit=celsius",
        "timezone=auto",
    ] {
        assert!(forecast_url.contains(part), "{part}: {forecast_url}");
    }
    assert!(weather::WeatherEndpoints::validated_data(100, Some(200)).is_ok());
    assert!(weather::WeatherEndpoints::validated_data(100, Some(500)).is_err());
    assert!(weather::WeatherEndpoints::validated_data(
        weather::WeatherEndpoints::MAX_RESPONSE_BYTES + 1,
        Some(200)
    )
    .is_err());
    assert!(weather::WeatherEndpoints::validated_data(100, None).is_ok());
}

#[test]
fn weather_store_and_refresher_cache_the_last_good_snapshot() {
    let dir = temp_dir("weather");
    let store = WeatherStore::new(&dir);
    let snapshot = london_snapshot();
    let mut entries = HashMap::new();
    entries.insert("london".into(), snapshot.clone());
    assert!(store.save(&entries));
    assert_eq!(store.load().get("london"), Some(&snapshot));
    // A corrupt file loads empty.
    let corrupt_dir = temp_dir("weather-corrupt");
    std::fs::write(corrupt_dir.join("weather.json"), b"not json").unwrap();
    assert!(WeatherStore::new(&corrupt_dir).load().is_empty());
    // Invalid entries drop, valid ones survive.
    let bad = WeatherSnapshot { temperature_celsius: 500.0, ..snapshot.clone() };
    let mut mixed = HashMap::new();
    mixed.insert("bad".into(), bad);
    mixed.insert("london".into(), snapshot.clone());
    assert!(store.save(&mixed));
    let loaded = store.load();
    assert!(!loaded.contains_key("bad"));
    assert!(loaded.contains_key("london"));

    // Legacy bytes are dropped on load and refetched.
    let legacy_dir = temp_dir("weather-legacy");
    let legacy = r#"{"entries":{"london":{"queryKey":"london","displayQuery":"London",
        "placeName":"London","latitude":51.5074,"longitude":-0.1278,
        "temperatureCelsius":18.5,"fetchedAt":700000000}}}"#;
    std::fs::write(legacy_dir.join("weather.json"), legacy).unwrap();
    let legacy_store = WeatherStore::new(&legacy_dir);
    assert!(legacy_store.load().is_empty());

    let dir = temp_dir("weather-refresher");
    let mut refresher = WeatherRefresher::new(WeatherStore::new(&dir));
    let query = WeatherQuery::parse("high in London").unwrap();
    let snapshot = refresher
        .refresh(&query, Some(&geocode_value()), Some(&forecast_value()), 1_000.0)
        .expect("successful refresh");
    assert_eq!(snapshot.query_key, "london");
    assert_eq!(snapshot.high_celsius, Some(25.1));
    assert_eq!(refresher.cached_snapshot(&query).as_ref(), Some(&snapshot));
    assert!(dir.join("weather.json").exists());
    assert!(!refresher.is_stale("london", 1_000.0 + WeatherRefresher::CACHE_TTL));
    assert!(refresher.is_stale("london", 1_000.0 + WeatherRefresher::CACHE_TTL + 1.0));
    assert!(refresher.is_stale("rome", 1_000.0));
    // A failed refresh keeps the stale last-good snapshot untouched.
    let kept = refresher.refresh(&query, None, None, 2_000.0).unwrap();
    assert_eq!(kept.high_celsius, Some(25.1));
    assert_eq!(kept.fetched_at, 1_000.0);
    // Failures persist nothing; missing places stay nil.
    let empty_dir = temp_dir("weather-empty");
    let mut empty = WeatherRefresher::new(WeatherStore::new(&empty_dir));
    assert!(empty.refresh(&query, None, None, 1_000.0).is_none());
    assert!(WeatherStore::new(&empty_dir).load().is_empty());
    // Inject installs and persists without network; invalid values are refused.
    assert!(refresher.inject(london_snapshot()));
    assert_eq!(refresher.cached_snapshot(&query).unwrap().fetched_at, 1_700_000_000.0);
    let invalid = WeatherSnapshot { temperature_celsius: 500.0, ..london_snapshot() };
    assert!(!refresher.inject(invalid));
    assert_eq!(refresher.cached_snapshot(&query).unwrap().fetched_at, 1_700_000_000.0);
    let _ = std::fs::remove_dir_all(&dir);
}

// MARK: - DMS and degrees

#[test]
fn dms_conversion_display_and_line_lane() {
    let parts = DMSTools::from_decimal(156.742).unwrap();
    assert_eq!(parts, DMSParts { degrees: 156, minutes: 44, seconds: 31.2, negative: false });
    assert_eq!(DMSTools::display(parts, &NumberFormat::legacy()), "156° 44′ 31.2″");
    assert!((DMSTools::to_decimal(parts) - 156.742).abs() < 1e-9);
    let negative = DMSTools::from_decimal(-12.5).unwrap();
    assert_eq!(DMSTools::display(negative, &NumberFormat::legacy()), "-12° 30′ 0″");
    let comma = west();
    assert_eq!(DMSTools::display(DMSParts { degrees: 10, minutes: 0, seconds: 31.2, negative: false }, &comma), "10° 0′ 31,2″");
    // Rounding carries into minutes and degrees.
    assert_eq!(DMSTools::from_decimal(179.99999).unwrap(), DMSParts { degrees: 180, minutes: 0, seconds: 0.0, negative: false });
    assert!(DMSTools::from_decimal(180.1).is_none());
    assert!(DMSTools::from_decimal(f64::NAN).is_none());
}

#[test]
fn dms_line_examples() {
    let format = NumberFormat::legacy();
    let answer = eval_with("156.742 as DMS", None, None, &format).unwrap();
    let Answer::Dms(parts) = answer else { panic!("expected DMS") };
    assert_eq!(parts, DMSTools::from_decimal(156.742).unwrap());
    assert_eq!(display::full(&LineResult::Answer(Answer::Dms(parts)), 6, &format).as_deref(), Some("156° 44′ 31.2″"));

    let (value, unit) = number(eval_with("156° 44′ 31.2″ as decimal", None, None, &format));
    assert!((value - 156.742).abs() < 1e-9);
    assert_eq!(unit.as_deref(), Some("°"));
    let (value, unit) = number(eval_with("156° as decimal", None, None, &format));
    assert_eq!((value, unit.as_deref()), (156.0, Some("°")));
    let (value, _) = number(eval_with("156° 44′ 31.2″", None, None, &format));
    assert!((value - 156.742).abs() < 1e-9);
    let (value, _) = number(eval_with("156° 44′ 31″", None, None, &format));
    assert!((value - (156.0 + 44.0 / 60.0 + 31.0 / 3600.0)).abs() < 1e-12);
    for (line, expected) in [
        ("48.8566° N", 48.8566),
        ("48.8566° S", -48.8566),
        ("2.3522° W", -2.3522),
        ("2.3522° E", 2.3522),
        ("-30° S", -30.0),
        ("48.8566°", 48.8566),
    ] {
        let (value, unit) = number(eval_with(line, None, None, &format));
        assert!((value - expected).abs() < 1e-9, "{line}: {value}");
        assert_eq!(unit.as_deref(), Some("°"), "{line}");
    }
    // ASCII primes are not the DMS run: the degree-only answer stays 41°.
    let (value, unit) = number(eval_with("41°24'12\" N", None, None, &format));
    assert_eq!((value, unit.as_deref()), (41.0, Some("°")));
    // Prose with a glued degree answers the number before the degree.
    let (value, unit) = number(eval_with("It's 5° today", None, None, &format));
    assert_eq!((value, unit.as_deref()), (5.0, Some("°")));
    // Malformed prime lines are visible errors.
    assert!(matches!(
        eval_with("156° 44′ garbage", None, None, &format),
        Some(Answer::Error(message)) if message == "Invalid angle"
    ));
    // Decimal-comma DMS input and output.
    let comma = west();
    let answer = eval_with("156,742 as DMS", None, None, &comma).unwrap();
    let Answer::Dms(parts) = answer else { panic!("expected DMS") };
    assert_eq!(DMSTools::display(parts, &comma), "156° 44′ 31,2″");
    let (value, _) = number(eval_with("156° 44′ 31,2″ as decimal", None, None, &comma));
    assert!((value - 156.742).abs() < 1e-9);
    assert!(DMSParse::is_owned("156.742 as DMS"));
    assert!(!DMSParse::is_owned("100 C°"));
}

// MARK: - Geo grammar and evaluation

#[test]
fn geo_examples_parse_and_reject_strictly() {
    let format = NumberFormat::legacy();
    for (line, kind) in [
        ("location of Paris", "location"),
        ("LOCATION OF london", "location"),
        ("latitude of Paris", "latitude"),
        ("longitude of \"New York\"", "longitude"),
        ("distance between Paris and London", "distance"),
    ] {
        let query = GeoQuery::parse(line, &format).unwrap_or_else(|| panic!("must parse: {line}"));
        let actual = match query.kind {
            GeoQueryKind::Location => "location",
            GeoQueryKind::Latitude => "latitude",
            GeoQueryKind::Longitude => "longitude",
            GeoQueryKind::Distance { .. } => "distance",
        };
        assert_eq!(actual, kind, "{line}");
    }
    for line in [
        "distance between London",
        "location of",
        "the location of London is nice",
        "0x1F",
        "fish & chips",
        "location of London\u{fffc}",
        "location of \"unbalanced",
        "location of \"\"",
    ] {
        assert!(GeoQuery::parse(line, &format).is_none(), "must reject {line:?}");
    }
    let query = GeoQuery::parse("location of \"New York\"", &format).unwrap();
    assert_eq!(query.key, "loc:new york");
    assert_eq!(query.display, "New York");
    let query = GeoQuery::parse("location of Paris, France", &format).unwrap();
    assert_eq!(query.key, "loc:paris, france");
    let query = GeoQuery::parse("distance between 51.5074° N, 0.1278° W and 48.8566° N, 2.3522° E", &format).unwrap();
    let GeoQueryKind::Distance { a, b } = &query.kind else { panic!("distance") };
    assert_eq!(*a, GeoEndpoint::Coordinate(GeoCoordinate::new(51.5074, -0.1278)));
    assert_eq!(*b, GeoEndpoint::Coordinate(GeoCoordinate::new(48.8566, 2.3522)));
    // Quotes protect the `and` in a place name.
    let query = GeoQuery::parse("distance between \"Trinidad and Tobago\" and Paris", &format).unwrap();
    let GeoQueryKind::Distance { a, .. } = &query.kind else { panic!("distance") };
    assert_eq!(*a, GeoEndpoint::Place { key: "trinidad and tobago".into(), display: "Trinidad and Tobago".into() });
    // Bare places and coordinate pairs can mix.
    assert!(GeoQuery::parse("distance between 51.5074, -0.1278 and Paris", &format).is_some());
    // Swift 5.0.1 rejects a coordinate pair in decimal-comma mode: the
    // separator is `;` but every comma is also rejected as a stray separator.
    let comma = west();
    assert!(GeoQuery::parse("distance between 51,5074° N; 0,1278° W and Paris", &comma).is_none());
    // A sign conflicting with a cardinal and out-of-range values reject the
    // coordinate-pair reading (the loose place fallback may still claim it).
    assert!(numlex_core::geo::coordinate_pair("-0.1278 W, 2.3522 E", &format).is_none());
    assert!(numlex_core::geo::coordinate_pair("91 N, 2 E", &format).is_none());
}

#[test]
fn geo_parse_scan_and_signature() {
    let format = NumberFormat::legacy();
    let content = "location of London\nlocation of London\ndistance between London and Paris\n# location of Rome\n";
    let queries = GeoQuery::scan_queries(content, &format);
    assert_eq!(queries.len(), 2);
    assert_eq!(queries[0].key, "loc:london");
    assert_eq!(queries[1].key, "dist:p:london;p:paris");
    let signature = GeoQuery::signature(&queries);
    assert!(signature.contains('\n'));
    assert!(GeoQuery::scan_queries("location of London #travel", &format)[0].key == "loc:london");
    // Deduplication is by full query key, and metrics share a place key.
    assert_eq!(GeoQuery::scan_queries("location of London\nlocation of london", &format).len(), 1);
}

#[test]
fn geo_evaluation_with_snapshots_loading_and_failure() {
    let format = NumberFormat::legacy();
    let geo = geo_context();
    let Answer::Location { name, coordinate, .. } =
        eval_with("location of London", None, Some(&geo), &format).unwrap()
    else {
        panic!("location");
    };
    assert_eq!(name, "London");
    assert_eq!(coordinate, GeoCoordinate::new(51.5074, -0.1278));
    assert_eq!(display::full(&LineResult::Answer(Answer::Location {
        name: "London".into(),
        country: None,
        coordinate,
    }), 6, &format).as_deref(), Some("51.5074° N, 0.1278° W"));
    let (lat, unit) = number(eval_with("latitude of Paris", None, Some(&geo), &format));
    assert_eq!((lat, unit.as_deref()), (48.8566, Some("°")));
    let (lon, unit) = number(eval_with("longitude of London", None, Some(&geo), &format));
    assert_eq!((lon, unit.as_deref()), (-0.1278, Some("°")));
    let (distance, unit) = number(eval_with("distance between London and Paris", None, Some(&geo), &format));
    assert_eq!(unit.as_deref(), Some("km"));
    assert!((distance - 343.5565).abs() < 0.01, "{distance}");
    // Coordinates can be mixed with places and compare with Haversine.
    let expected = Haversine::meters(GeoCoordinate::new(51.5074, -0.1278), GeoCoordinate::new(48.8566, 2.3522)) / 1000.0;
    let (distance, _) = number(eval_with(
        "distance between 51.5074° N, 0.1278° W and 48.8566° N, 2.3522° E",
        None,
        Some(&geo),
        &format,
    ));
    assert!((distance - expected).abs() < 1e-9);
    // Same point is exactly zero metres.
    let (distance, unit) = number(eval_with("distance between Paris and Paris", None, Some(&geo), &format));
    assert_eq!((distance, unit.as_deref()), (0.0, Some("m")));
    // Pending places stay quiet; failed with no cache is the sentinel.
    let mut pending = GeoContext::default();
    pending.pending_keys.insert("tokyo".into());
    assert!(eval_with("location of Tokyo", None, Some(&pending), &format).is_none());
    let mut mixed = geo.clone();
    mixed.pending_keys.insert("rome".into());
    assert!(eval_with("distance between London and Rome", None, Some(&mixed), &format).is_none());
    let mut failed = GeoContext::default();
    failed.failed_keys.insert("atlantis".into());
    assert!(matches!(
        eval_with("location of Atlantis", None, Some(&failed), &format),
        Some(Answer::Error(message)) if message == "Location unavailable"
    ));
    // A cached place wins over its failure mark.
    let mut stale = geo.clone();
    stale.failed_keys.insert("paris".into());
    assert!(matches!(eval_with("location of Paris", None, Some(&stale), &format), Some(Answer::Location { .. })));
    // With no context at all, geo lines are the unavailable error (Swift's
    // empty GeoContext), while pending keeps them quiet.
    assert!(matches!(
        eval_with("location of London", None, None, &format),
        Some(Answer::Error(message)) if message == "Location unavailable"
    ));
    assert!(matches!(
        eval_with("distance between London and Paris", None, None, &format),
        Some(Answer::Error(message)) if message == "Location unavailable"
    ));
}

#[test]
fn geo_math_and_presentation() {
    let london = GeoCoordinate::new(51.5074, -0.1278);
    let paris = GeoCoordinate::new(48.8566, 2.3522);
    let metres = Haversine::meters(london, paris);
    assert!(metres / 1000.0 > 340.0 && metres / 1000.0 < 347.0);
    assert_eq!(Haversine::meters(london, london), 0.0);
    let antipodal = Haversine::meters(GeoCoordinate::new(0.0, 0.0), GeoCoordinate::new(0.0, 180.0));
    assert!(antipodal > 20_000_000.0 && antipodal < 20_100_000.0);
    assert!(!GeoCoordinate::new(91.0, 0.0).is_valid());
    assert!(!GeoCoordinate::new(0.0, 181.0).is_valid());
    assert!(!GeoCoordinate::new(f64::NAN, 0.0).is_valid());
    assert!(GeoCoordinate::new(-90.0, 180.0).is_valid());
    assert_eq!(
        GeoPresentation::coordinate_text(london, &NumberFormat::legacy()),
        "51.5074° N, 0.1278° W"
    );
    assert_eq!(
        GeoPresentation::coordinate_text(london, &west()),
        "51.5074° N ; 0.1278° W"
    );
    assert_eq!(GeoPresentation::trimmed_digits(0.0, 6, "."), "0");
    assert_eq!(GeoPresentation::trimmed_digits(156.742, 6, "."), "156.742");
    assert_eq!(GeoPresentation::trimmed_digits(12.5, 6, ","), "12,5");
}

#[test]
fn geo_store_and_refresher_cache() {
    let dir = temp_dir("geo");
    let store = GeoStore::new(&dir);
    let snapshot = geo_snapshot("paris", "Paris", 48.8566, 2.3522);
    let mut entries = HashMap::new();
    entries.insert("paris".into(), snapshot.clone());
    assert!(store.save(&entries));
    assert_eq!(store.load().get("paris"), Some(&snapshot));
    let bad = GeoSnapshot { latitude: 999.0, ..snapshot.clone() };
    let mut mixed = HashMap::new();
    mixed.insert("paris".into(), snapshot.clone());
    mixed.insert("nowhere".into(), bad);
    assert!(store.save(&mixed));
    assert_eq!(store.load().len(), 1);
    let corrupt_dir = temp_dir("geo-corrupt");
    std::fs::write(corrupt_dir.join("locations.json"), b"not json").unwrap();
    assert!(GeoStore::new(&corrupt_dir).load().is_empty());

    let mut refresher = GeoRefresher::new(GeoStore::new(&dir));
    let refreshed = refresher
        .refresh_place("Paris", "paris", Some(&geocode_value()), 1_000.0)
        .unwrap();
    assert_eq!(refreshed.place_name, "London");
    assert_eq!(refreshed.latitude, 51.5074);
    assert!(dir.join("locations.json").exists());
    assert!(!refresher.is_stale("paris", 1_000.0 + GeoRefresher::CACHE_TTL));
    assert!(refresher.is_stale("paris", 1_000.0 + GeoRefresher::CACHE_TTL + 1.0));
    let stale = refresher.refresh_place("Paris", "paris", None, 2_000.0).unwrap();
    assert_eq!(stale.fetched_at, 1_000.0);
    let empty_dir = temp_dir("geo-empty");
    let mut empty = GeoRefresher::new(GeoStore::new(&empty_dir));
    assert!(empty.refresh_place("Paris", "paris", None, 1_000.0).is_none());
    let mut invalid = snapshot.clone();
    invalid.latitude = 999.0;
    assert!(!refresher.inject(invalid));
    assert!(refresher.inject(snapshot));
    let _ = std::fs::remove_dir_all(&dir);
}

// MARK: - Highlighting, tokens, display and totals

#[test]
fn geo_and_dms_highlight_roles() {
    let format = NumberFormat::legacy();
    let units = UnitContext::default();
    let rates = Rates::default();
    let geo = geo_context();
    let context = context(&format, &units, &rates, None, Some(&geo));
    let spans = highlight::spans("location of London", &mut Names::default(), &context);
    let specifier: Vec<_> = spans[0].iter().filter(|s| s.role == Role::Specifier).map(|s| (s.range.start, s.range.end)).collect();
    assert_eq!(specifier, vec![(0, 11)]);
    let spans = highlight::spans("156.742 as DMS", &mut Names::default(), &context);
    let specifier: Vec<_> = spans[0].iter().filter(|s| s.role == Role::Specifier).map(|s| (s.range.start, s.range.end)).collect();
    assert!(specifier.iter().any(|range| range == &(8, 14)));
    let spans = highlight::spans("156° 44′ 31.2″", &mut Names::default(), &context);
    assert!(!spans[0].is_empty());
}

#[test]
fn location_tokens_resolve_and_distance_uses_coordinates() {
    let format = NumberFormat::legacy();
    let units = UnitContext::default();
    let rates = Rates::default();
    let geo = geo_context();
    let context = context(&format, &units, &rates, None, Some(&geo));
    let content = "location of London\nlocation of Paris\ndistance between \u{fffc} and \u{fffc}";
    let (line0_start, line1_start) = (0usize, 19usize);
    let markers: Vec<(usize, usize)> = content
        .match_indices('\u{fffc}')
        .map(|(byte, _)| (byte, sheet::utf16_len(&content[..byte])))
        .collect();
    assert_eq!(markers.len(), 2);
    let ids: Vec<String> = (0..content.split('\n').count()).map(|i| format!("l{i}")).collect();
    let references = vec![
        AnswerReference { source_line_id: ids[0].clone(), label_line: 1, location: markers[0].1 },
        AnswerReference { source_line_id: ids[1].clone(), label_line: 2, location: markers[1].1 },
    ];
    let mut names = names_seeded();
    let resolved = reference::resolve(&content, &ids, &references, &mut names, &context);
    let Answer::Location { name, .. } = answer_of(&resolved.lines[0].result).unwrap() else { panic!("location") };
    assert_eq!(name, "London");
    let Answer::Location { name, .. } = answer_of(&resolved.lines[1].result).unwrap() else { panic!("location") };
    assert_eq!(name, "Paris");
    // Both markers are coordinate tokens.
    assert_eq!(resolved.tokens.len(), 2);
    for token in &resolved.tokens {
        assert!(matches!(token.state, TokenState::ActiveCoordinate { .. }), "{:?}", token.state);
    }
    let (distance, unit) = match answer_of(&resolved.lines[2].result).unwrap() {
        Answer::Number { value, unit, .. } => (value, unit),
        other => panic!("distance: {other:?}"),
    };
    assert_eq!(unit.as_deref(), Some("km"));
    assert!((distance - 343.5565).abs() < 0.01);
    // A bare coordinate token shows the full location answer and coordinate text.
    let bare_content = "location of London\n\u{fffc}";
    let bare_marker = sheet::utf16_len(&bare_content[..bare_content.find('\u{fffc}').unwrap()]);
    let ids = vec!["a".to_owned(), "b".to_owned()];
    let refs = vec![AnswerReference { source_line_id: "a".into(), label_line: 1, location: bare_marker }];
    let resolved = reference::resolve(bare_content, &ids, &refs, &mut names_seeded(), &context);
    assert!(matches!(answer_of(&resolved.lines[1].result), Some(Answer::Location { .. })));
    assert_eq!(
        display::full(&resolved.lines[1].result, 6, &format).as_deref(),
        Some("51.5074° N, 0.1278° W")
    );
    let _ = line0_start;
    let _ = line1_start;
    // A broken source gives a broken token, not a panic.
    let broken_refs = vec![AnswerReference { source_line_id: "missing".into(), label_line: 9, location: bare_marker }];
    let resolved = reference::resolve(bare_content, &ids, &broken_refs, &mut names_seeded(), &context);
    assert!(matches!(resolved.lines[1].result, LineResult::BrokenToken { line: 9 }));
    // A non-coordinate token in a distance line is a visible error.
    let content = "1 + 1\nlocation of London\ndistance between \u{fffc} and Paris";
    let markers: Vec<(usize, usize)> = content.match_indices('\u{fffc}').map(|(byte, _)| (byte, sheet::utf16_len(&content[..byte]))).collect();
    let ids: Vec<String> = (0..content.split('\n').count()).map(|i| format!("l{i}")).collect();
    let refs = vec![AnswerReference { source_line_id: ids[0].clone(), label_line: 1, location: markers[0].1 }];
    let resolved = reference::resolve(content, &ids, &refs, &mut names_seeded(), &context);
    assert!(matches!(
        &resolved.lines[2].result,
        LineResult::Answer(Answer::Error(message)) if message == "Location unavailable"
    ));
    // Arithmetic on a location token fails without panicking.
    let content = "location of London\n\u{fffc} + 1";
    let marker = sheet::utf16_len(&content[..content.find('\u{fffc}').unwrap()]);
    let ids = vec!["a".to_owned(), "b".to_owned()];
    let refs = vec![AnswerReference { source_line_id: "a".into(), label_line: 1, location: marker }];
    let resolved = reference::resolve(content, &ids, &refs, &mut names_seeded(), &context);
    assert!(matches!(resolved.lines[1].result, LineResult::Answer(Answer::Error(_))));
}

fn names_seeded() -> Names {
    let mut names = Names::default();
    names.set("x", numlex_core::names::Value::plain(5.0));
    names
}

#[test]
fn display_and_totals_follow_swift() {
    let format = NumberFormat::legacy();
    let weather = weather_context();
    let geo = geo_context();
    let weather_row = sheet_with("weather in London", Some(&weather), None, &format);
    let row = &weather_row[0];
    assert_eq!(display::row(&row.result, 1, &format).as_deref(), Some("18.5 C°"));
    assert_eq!(display::full(&row.result, 1, &format).as_deref(), Some("18.5 C°"));
    // Weather carries a unit: inline section total excludes it, footer amount includes it.
    let rows = sheet_with("weather in London\n10\ntotal", Some(&weather), None, &format);
    let LineResult::Answer(Answer::Number { value, .. }) = &rows[2].result else {
        panic!("total: {:?}", rows[2].result);
    };
    assert_eq!(*value, 10.0);
    assert_eq!(display::amount(row), Some(18.5));
    // Location and DMS rows never contribute to either total.
    let geo_rows = sheet_with("location of London\n156.742 as DMS\n10\ntotal", Some(&weather), Some(&geo), &format);
    assert!(matches!(geo_rows[0].result, LineResult::Answer(Answer::Location { .. })));
    assert!(matches!(geo_rows[1].result, LineResult::Answer(Answer::Dms(_))));
    assert_eq!(display::amount(&geo_rows[0]), None);
    assert_eq!(display::amount(&geo_rows[1]), None);
    let LineResult::Answer(Answer::Number { value, .. }) = &geo_rows[3].result else {
        panic!("total: {:?}", geo_rows[3].result);
    };
    assert_eq!(*value, 10.0);
    // Coordinate copy text and DMS copy text.
    let location = display::full(&geo_rows[0].result, 6, &format);
    assert_eq!(location.as_deref(), Some("51.5074° N, 0.1278° W"));
    let dms = display::full(&geo_rows[1].result, 6, &format);
    assert_eq!(dms.as_deref(), Some("156° 44′ 31.2″"));
    // Unavailable weather/geo errors have no copy text.
    let mut failed = GeoContext::default();
    failed.failed_keys.insert("atlantis".into());
    let row = sheet_with("location of Atlantis", None, Some(&failed), &format);
    assert_eq!(display::full(&row[0].result, 6, &format), None);
    let row = sheet_with("weather in London", None, None, &format);
    assert_eq!(display::full(&row[0].result, 6, &format), None);
}

#[test]
fn weather_metric_tokens_stay_live_and_convert() {
    let format = NumberFormat::legacy();
    let units = UnitContext::default();
    let rates = Rates::default();
    let weather = weather_context();
    let context = context(&format, &units, &rates, Some(&weather), None);
    let content = "high in London\n\u{fffc} to fahrenheit";
    let marker = sheet::utf16_len(&content[..content.find('\u{fffc}').unwrap()]);
    let ids = vec!["a".to_owned(), "b".to_owned()];
    let refs = vec![AnswerReference { source_line_id: "a".into(), label_line: 1, location: marker }];
    let resolved = reference::resolve(content, &ids, &refs, &mut Names::default(), &context);
    assert_eq!(
        display::full(&resolved.lines[0].result, 6, &format).as_deref(),
        Some("25.1 C°")
    );
    let Answer::Number { value, unit, .. } = answer_of(&resolved.lines[1].result).unwrap() else {
        panic!("conversion: {:?}", resolved.lines[1].result)
    };
    assert!((value - 77.18).abs() < 1e-9);
    assert_eq!(unit.as_deref(), Some("F°"));
    assert!(matches!(
        &resolved.tokens[0].state,
        TokenState::Active { value, unit: Some(unit), .. } if (*value - 25.1).abs() < 1e-9 && unit == "C°"
    ));

    // A bare token on the high row shows the daily maximum, not the current temperature.
    let content = "high in London\n\u{fffc}";
    let marker = sheet::utf16_len(&content[..content.find('\u{fffc}').unwrap()]);
    let refs = vec![AnswerReference { source_line_id: "a".into(), label_line: 1, location: marker }];
    let resolved = reference::resolve(content, &["a".into(), "b".into()], &refs, &mut Names::default(), &context);
    let (value, unit) = number(answer_of(&resolved.lines[1].result));
    assert_eq!(value, 25.1);
    assert_eq!(unit.as_deref(), Some("C°"));
}

#[test]
fn not_implemented_examples_now_answer() {
    let format = NumberFormat::legacy();
    let mut weather = WeatherContext::default();
    weather.snapshots.insert(
        "paris".into(),
        WeatherSnapshot::new(
            "paris".into(), "Paris".into(), "Paris".into(), Some("France".into()),
            48.8566, 2.3522, 21.0, 1_700_000_000.0, Some(20.0), Some(27.0), Some(14.0),
        ),
    );
    let geo = geo_context();
    for (line, expected) in [
        ("weather in Paris", 21.0),
        ("Paris temperature", 21.0),
        ("high in Paris", 27.0),
        ("low in Paris", 14.0),
        ("feels like in Paris", 20.0),
    ] {
        let (value, unit) = number(eval_with(line, Some(&weather), Some(&geo), &format));
        assert_eq!(value, expected, "{line}");
        assert_eq!(unit.as_deref(), Some("C°"), "{line}");
    }
    let Answer::Location { name, coordinate, .. } =
        eval_with("location of Paris", Some(&weather), Some(&geo), &format).unwrap()
    else {
        panic!("location of Paris")
    };
    assert_eq!(name, "Paris");
    assert_eq!(coordinate, GeoCoordinate::new(48.8566, 2.3522));
    let (lat, unit) = number(eval_with("latitude of Paris", Some(&weather), Some(&geo), &format));
    assert_eq!((lat, unit.as_deref()), (48.8566, Some("°")));
    let (lon, unit) = number(eval_with("longitude of Paris", Some(&weather), Some(&geo), &format));
    assert_eq!((lon, unit.as_deref()), (2.3522, Some("°")));
    let (distance, unit) =
        number(eval_with("distance between Paris and London", Some(&weather), Some(&geo), &format));
    assert_eq!(unit.as_deref(), Some("km"));
    assert!((distance - 343.5565).abs() < 0.01);
    let (value, unit) = number(eval_with("41°24'12\" N", Some(&weather), Some(&geo), &format));
    assert_eq!((value, unit.as_deref()), (41.0, Some("°")));
}
