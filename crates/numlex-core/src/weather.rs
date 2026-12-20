//! Natural weather queries and the Open-Meteo provider contract.
//!
//! Strict one-line grammar (case-insensitive keywords, flexible spaces):
//!
//! ```text
//! weather in <place>      -> current temperature
//! <place> temperature     -> current temperature (suffix form)
//! high in <place>         -> today's maximum
//! low in <place>          -> today's minimum
//! feels like in <place>   -> current apparent temperature
//! ```
//!
//! The engine never fetches. It resolves a line against a caller-supplied
//! [`WeatherContext`] so parsing, scanning and result mapping stay pure.

use crate::format;
use crate::sheet::{SheetLineAnalysis, SheetLineKind};
use crate::text;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use unicode_segmentation::UnicodeSegmentation;

/// Maximum display-query length (graphemes).
pub const MAX_QUERY_LENGTH: usize = 100;
/// The canonical Celsius label of the unit catalog.
pub const CELSIUS_UNIT_LABEL: &str = "C°";
/// Stable sentinel for the terminal no-cache failure state.
pub const UNAVAILABLE_MESSAGE: &str = "Weather unavailable";
/// Plausible provider range for 2m air temperature (°C).
pub const MIN_CELSIUS: f64 = -100.0;
pub const MAX_CELSIUS: f64 = 70.0;

/// Which metric of the place's snapshot a line asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WeatherKind {
    Current,
    High,
    Low,
    Apparent,
}

impl WeatherKind {
    pub fn metric(self) -> WeatherMetric {
        match self {
            WeatherKind::Current => WeatherMetric::Current,
            WeatherKind::High => WeatherMetric::High,
            WeatherKind::Low => WeatherMetric::Low,
            WeatherKind::Apparent => WeatherMetric::Apparent,
        }
    }
}

/// One metric of a place's snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WeatherMetric {
    Current,
    High,
    Low,
    Apparent,
}

/// One strict weather query: the canonical place key, the display place and
/// the requested metric.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WeatherQuery {
    /// Canonical lookup key: whitespace-collapsed, casefolded PLACE only.
    pub key: String,
    /// Display form: trimmed, inner whitespace collapsed, case kept.
    pub display: String,
    /// The metric this line requests.
    pub kind: WeatherKind,
}

impl WeatherQuery {
    pub fn new(key: String, display: String, kind: WeatherKind) -> Self {
        WeatherQuery { key, display, kind }
    }

    pub fn is_unavailable_message(message: &str) -> bool {
        message == UNAVAILABLE_MESSAGE
    }

    /// The strict grammar over one line: the requested kind plus the place's
    /// byte range inside the ORIGINAL line.
    fn grammar(line: &str) -> Option<(WeatherKind, Range<usize>)> {
        let (start, end) = trim_bounds(line)?;
        let trimmed = &line[start..end];
        if trimmed.contains(crate::REFERENCE) {
            return None;
        }
        let candidate = prefix(trimmed, "feels like", WeatherKind::Apparent)
            .or_else(|| prefix(trimmed, "weather", WeatherKind::Current))
            .or_else(|| prefix(trimmed, "high", WeatherKind::High))
            .or_else(|| prefix(trimmed, "low", WeatherKind::Low))
            .or_else(|| suffix(trimmed, "temperature", WeatherKind::Current))?;
        if !is_safe_place(&trimmed[candidate.1.clone()]) {
            return None;
        }
        Some((
            candidate.0,
            start + candidate.1.start..start + candidate.1.end,
        ))
    }

    /// Strict parse of one logical line.
    pub fn parse(line: &str) -> Option<WeatherQuery> {
        let (kind, range) = Self::grammar(line)?;
        let display = collapse_whitespace(&line[range]);
        if display.is_empty() {
            return None;
        }
        Some(WeatherQuery { key: display.to_lowercase(), display, kind })
    }

    /// Byte range of the place inside the original line.
    pub fn place_range_bytes(line: &str) -> Option<Range<usize>> {
        let (_, range) = Self::grammar(line)?;
        (!range.is_empty()).then_some(range)
    }

    /// UTF-16 range of the place inside the original line (the editor's
    /// coordinates), or `None` exactly when [`parse`](Self::parse) is `None`.
    pub fn place_range(line: &str) -> Option<Range<usize>> {
        let bytes = Self::place_range_bytes(line)?;
        let location = crate::sheet::byte_to_utf16(line, bytes.start);
        let length = crate::sheet::utf16_len(&line[bytes]);
        Some(location..location + length)
    }

    /// Unique valid weather queries in first-seen order, one per place.
    pub fn scan_queries(content: &str) -> Vec<WeatherQuery> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut out = Vec::new();
        for raw in content.split('\n') {
            let analysis = SheetLineAnalysis::parse(raw);
            if matches!(
                analysis.kind,
                SheetLineKind::Blank
                    | SheetLineKind::Heading
                    | SheetLineKind::Comment
                    | SheetLineKind::CommentTitle
                    | SheetLineKind::Divider
                    | SheetLineKind::TagOnly
            ) {
                continue;
            }
            let Some(query) = Self::parse(&analysis.evaluation_projection) else {
                continue;
            };
            if seen.insert(query.key.clone()) {
                out.push(query);
            }
        }
        out
    }

    /// Deterministic signature of a query set (sorted canonical place keys).
    pub fn signature(queries: &[WeatherQuery]) -> String {
        let mut keys: Vec<&str> = queries.iter().map(|q| q.key.as_str()).collect();
        keys.sort_unstable();
        keys.join("\n")
    }
}

fn trim_bounds(line: &str) -> Option<(usize, usize)> {
    let start = line.char_indices().find(|(_, c)| !c.is_whitespace()).map(|(i, _)| i)?;
    let end = line
        .char_indices()
        .rev()
        .find(|(_, c)| !c.is_whitespace())
        .map(|(i, c)| i + c.len_utf8())?;
    (start < end).then_some((start, end))
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn char_at(text: &str, byte: usize) -> Option<char> {
    text.get(byte..).and_then(|rest| rest.chars().next())
}

fn skip_whitespace(text: &str, mut byte: usize) -> usize {
    while let Some(c) = char_at(text, byte) {
        if !c.is_whitespace() {
            break;
        }
        byte += c.len_utf8();
    }
    byte
}

/// Consumes one keyword (one or more words) from `from`, tolerating any
/// whitespace runs between its words.
fn consume_keyword(text: &str, keyword: &str, from: usize) -> Option<usize> {
    let mut cursor = from;
    for (n, word) in keyword.split(' ').enumerate() {
        if n > 0 {
            if !char_at(text, cursor).is_some_and(char::is_whitespace) {
                return None;
            }
            cursor = skip_whitespace(text, cursor);
        }
        let wanted = word.chars().count();
        let mut collected = String::new();
        let mut end = cursor;
        let mut chars = text[cursor..].chars();
        for _ in 0..wanted {
            let c = chars.next()?;
            collected.push(c);
            end += c.len_utf8();
        }
        if collected.to_lowercase() != word {
            return None;
        }
        cursor = end;
    }
    Some(cursor)
}

/// A prefix form: `<keyword> in <place>`.
fn prefix(trimmed: &str, keyword: &str, kind: WeatherKind) -> Option<(WeatherKind, Range<usize>)> {
    let mut idx = consume_keyword(trimmed, keyword, 0)?;
    if !char_at(trimmed, idx).is_some_and(char::is_whitespace) {
        return None;
    }
    idx = skip_whitespace(trimmed, idx);
    let rest = &trimmed[idx..];
    let mut chars = rest.chars();
    let first = chars.next()?;
    let second = chars.next()?;
    if first.to_ascii_lowercase() != 'i' || second.to_ascii_lowercase() != 'n' {
        return None;
    }
    let after_in = idx + first.len_utf8() + second.len_utf8();
    if !char_at(trimmed, after_in).is_some_and(char::is_whitespace) {
        return None;
    }
    let place = skip_whitespace(trimmed, after_in);
    if place >= trimmed.len() {
        return None;
    }
    Some((kind, place..trimmed.len()))
}

/// The suffix form: `<place> temperature`.
fn suffix(trimmed: &str, keyword: &str, kind: WeatherKind) -> Option<(WeatherKind, Range<usize>)> {
    if keyword.contains(' ') {
        return None;
    }
    if trimmed.chars().count() <= keyword.chars().count() {
        return None;
    }
    if !trimmed.to_lowercase().ends_with(keyword) {
        return None;
    }
    // The start of the keyword as a character offset from the end (Swift 5.0.1
    // indexes the trimmed string by Characters, not by the lowercased copy).
    let keyword_chars = keyword.chars().count();
    let place_end = trimmed.char_indices().rev().nth(keyword_chars - 1).map(|(i, _)| i)?;
    if place_end == 0 {
        return None;
    }
    let previous = trimmed[..place_end].chars().next_back()?;
    if !previous.is_whitespace() {
        return None;
    }
    let mut place = place_end;
    while place > 0 {
        let prev = trimmed[..place].chars().next_back()?;
        if prev.is_whitespace() {
            place -= prev.len_utf8();
        } else {
            break;
        }
    }
    if place == 0 {
        return None;
    }
    Some((kind, 0..place))
}

fn is_letter_or_number_grapheme(grapheme: &str) -> bool {
    grapheme
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c.is_numeric())
}

/// The bounded, safe place validator shared by every form.
pub fn is_safe_place(raw: &str) -> bool {
    let display = collapse_whitespace(raw);
    if display.is_empty() || display.graphemes(true).count() > MAX_QUERY_LENGTH {
        return false;
    }
    if display.chars().any(char::is_control) {
        return false;
    }
    let allowed_extra = [',', '.', '\'', '’', '-'];
    let mut has_alnum = false;
    for grapheme in display.graphemes(true) {
        if is_letter_or_number_grapheme(grapheme) {
            has_alnum = true;
            continue;
        }
        if grapheme == " " {
            continue;
        }
        let mut chars = grapheme.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if allowed_extra.contains(&c) => {}
            _ => return false,
        }
    }
    if !has_alnum {
        return false;
    }
    if display.contains(" -") || display.contains("- ") {
        return false;
    }
    let chars: Vec<char> = display.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        if *ch == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] == ' ' {
                j += 1;
            }
            if j >= chars.len() || !chars[j].is_alphabetic() {
                return false;
            }
        }
    }
    true
}

/// One validated multi-metric reading for a canonical query.
///
/// The optional metrics are `Option` so pre-Package-8 cache bytes decode
/// without inventing values; [`is_valid`](Self::is_valid) rejects such a
/// legacy entry (and the store drops it) so it is refetched instead.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherSnapshot {
    pub query_key: String,
    pub display_query: String,
    pub place_name: String,
    pub country: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub temperature_celsius: f64,
    #[serde(default)]
    pub apparent_celsius: Option<f64>,
    #[serde(default)]
    pub high_celsius: Option<f64>,
    #[serde(default)]
    pub low_celsius: Option<f64>,
    pub fetched_at: f64,
}

impl WeatherSnapshot {
    /// A snapshot whose omitted metrics default to the current temperature,
    /// exactly like the Swift initializer (source-created fixtures stay valid).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        query_key: String,
        display_query: String,
        place_name: String,
        country: Option<String>,
        latitude: f64,
        longitude: f64,
        temperature_celsius: f64,
        fetched_at: f64,
        apparent_celsius: Option<f64>,
        high_celsius: Option<f64>,
        low_celsius: Option<f64>,
    ) -> Self {
        WeatherSnapshot {
            query_key,
            display_query,
            place_name,
            country,
            latitude,
            longitude,
            temperature_celsius,
            apparent_celsius: apparent_celsius.or(Some(temperature_celsius)),
            high_celsius: high_celsius.or(Some(temperature_celsius)),
            low_celsius: low_celsius.or(Some(temperature_celsius)),
            fetched_at,
        }
    }

    /// A snapshot with every metric equal to one temperature.
    pub fn uniform(
        query_key: String,
        display_query: String,
        place_name: String,
        country: Option<String>,
        latitude: f64,
        longitude: f64,
        temperature_celsius: f64,
        fetched_at: f64,
    ) -> Self {
        Self::new(
            query_key,
            display_query,
            place_name,
            country,
            latitude,
            longitude,
            temperature_celsius,
            fetched_at,
            None,
            None,
            None,
        )
    }

    /// The Celsius value a query kind reads, or `None` when this snapshot
    /// does not carry it (a legacy entry).
    pub fn celsius(&self, kind: WeatherKind) -> Option<f64> {
        match kind {
            WeatherKind::Current => Some(self.temperature_celsius),
            WeatherKind::Apparent => self.apparent_celsius,
            WeatherKind::High => self.high_celsius,
            WeatherKind::Low => self.low_celsius,
        }
    }

    fn is_plausible(value: Option<f64>) -> bool {
        value.is_some_and(|v| v.is_finite() && (MIN_CELSIUS..=MAX_CELSIUS).contains(&v))
    }

    /// Defensive validation: finite, in-range values for every metric
    /// (low <= high), finite coordinates and a non-empty key.
    pub fn is_valid(&self) -> bool {
        if self.query_key.is_empty() {
            return false;
        }
        if !Self::is_plausible(Some(self.temperature_celsius))
            || !Self::is_plausible(self.apparent_celsius)
            || !Self::is_plausible(self.high_celsius)
            || !Self::is_plausible(self.low_celsius)
        {
            return false;
        }
        let (Some(high), Some(low)) = (self.high_celsius, self.low_celsius) else {
            return false;
        };
        if low > high {
            return false;
        }
        self.latitude.is_finite()
            && (-90.0..=90.0).contains(&self.latitude)
            && self.longitude.is_finite()
            && (-180.0..=180.0).contains(&self.longitude)
    }
}

/// The pure evaluation context for weather lines: last-good snapshots by
/// canonical key plus the terminal-failure set.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeatherContext {
    pub snapshots: HashMap<String, WeatherSnapshot>,
    pub pending_keys: HashSet<String>,
    pub failed_keys: HashSet<String>,
}

/// The result of looking a query up in a [`WeatherContext`].
pub enum WeatherLookup<'a> {
    Ready(&'a WeatherSnapshot),
    Loading,
    Unavailable,
}

impl WeatherContext {
    pub fn lookup(&self, query: &WeatherQuery) -> WeatherLookup<'_> {
        if let Some(snapshot) = self.snapshots.get(&query.key) {
            if snapshot.is_valid() {
                return WeatherLookup::Ready(snapshot);
            }
        }
        if self.failed_keys.contains(&query.key) {
            return WeatherLookup::Unavailable;
        }
        WeatherLookup::Loading
    }
}

/// A process-wide empty context for contexts that do not supply weather.
pub fn empty_context() -> &'static WeatherContext {
    static EMPTY: OnceLock<WeatherContext> = OnceLock::new();
    EMPTY.get_or_init(WeatherContext::default)
}

// MARK: - Provider documents (Open-Meteo, no API key)

/// Typed decode of the geocoding document.
#[derive(Debug, Clone, Deserialize)]
pub struct WeatherGeocodeDocument {
    #[serde(default)]
    pub results: Option<Vec<WeatherGeocodePlace>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WeatherGeocodePlace {
    pub name: String,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub admin1: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
}

impl WeatherGeocodeDocument {
    /// The deterministic top-ranked place, or `None` when the document
    /// carries no usable result.
    pub fn top(&self) -> Option<&WeatherGeocodePlace> {
        let first = self.results.as_ref()?.first()?;
        if first.name.trim().is_empty() {
            return None;
        }
        if !first.latitude.is_finite()
            || !(-90.0..=90.0).contains(&first.latitude)
            || !first.longitude.is_finite()
            || !(-180.0..=180.0).contains(&first.longitude)
        {
            return None;
        }
        Some(first)
    }

    pub fn parse(value: &serde_json::Value) -> Option<Self> {
        serde_json::from_value(value.clone()).ok()
    }
}

/// Typed decode of the forecast document (only the Celsius metrics are read).
#[derive(Debug, Clone, Deserialize)]
pub struct WeatherForecastDocument {
    #[serde(default)]
    pub current: Option<WeatherCurrent>,
    #[serde(default, rename = "current_units")]
    pub current_units: Option<WeatherCurrentUnits>,
    #[serde(default)]
    pub daily: Option<WeatherDaily>,
    #[serde(default, rename = "daily_units")]
    pub daily_units: Option<WeatherDailyUnits>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WeatherCurrent {
    #[serde(default, rename = "temperature_2m")]
    pub temperature_2m: Option<f64>,
    #[serde(default, rename = "apparent_temperature")]
    pub apparent_temperature: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WeatherCurrentUnits {
    #[serde(default, rename = "temperature_2m")]
    pub temperature_2m: Option<String>,
    #[serde(default, rename = "apparent_temperature")]
    pub apparent_temperature: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WeatherDaily {
    #[serde(default, rename = "temperature_2m_max")]
    pub temperature_2m_max: Option<Vec<Option<f64>>>,
    #[serde(default, rename = "temperature_2m_min")]
    pub temperature_2m_min: Option<Vec<Option<f64>>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WeatherDailyUnits {
    #[serde(default, rename = "temperature_2m_max")]
    pub temperature_2m_max: Option<String>,
    #[serde(default, rename = "temperature_2m_min")]
    pub temperature_2m_min: Option<String>,
}

/// The one validated payload shape every metric is read from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CelsiusMetrics {
    pub current: f64,
    pub apparent: f64,
    pub high: f64,
    pub low: f64,
}

impl WeatherForecastDocument {
    fn plausible(value: Option<f64>) -> Option<f64> {
        value.filter(|v| v.is_finite() && (MIN_CELSIUS..=MAX_CELSIUS).contains(v))
    }

    fn single_plausible(values: Option<&Vec<Option<f64>>>) -> Option<f64> {
        let values = values?;
        if values.len() != 1 {
            return None;
        }
        Self::plausible(values[0])
    }

    /// The validated Celsius metrics, or `None` for any document that is not a
    /// clean Celsius payload.
    pub fn celsius_metrics(&self) -> Option<CelsiusMetrics> {
        let current_block = self.current.as_ref()?;
        let current = Self::plausible(current_block.temperature_2m)?;
        let apparent = Self::plausible(current_block.apparent_temperature)?;
        let daily = self.daily.as_ref()?;
        let high = Self::single_plausible(daily.temperature_2m_max.as_ref())?;
        let low = Self::single_plausible(daily.temperature_2m_min.as_ref())?;
        if low > high {
            return None;
        }
        let units = [
            self.current_units.as_ref().and_then(|u| u.temperature_2m.as_deref()),
            self.current_units.as_ref().and_then(|u| u.apparent_temperature.as_deref()),
            self.daily_units.as_ref().and_then(|u| u.temperature_2m_max.as_deref()),
            self.daily_units.as_ref().and_then(|u| u.temperature_2m_min.as_deref()),
        ];
        for unit in units {
            if let Some(unit) = unit {
                if unit != "°C" {
                    return None;
                }
            }
        }
        Some(CelsiusMetrics { current, apparent, high, low })
    }

    /// The current Celsius temperature alone.
    pub fn celsius_temperature(&self) -> Option<f64> {
        self.celsius_metrics().map(|m| m.current)
    }

    pub fn parse(value: &serde_json::Value) -> Option<Self> {
        serde_json::from_value(value.clone()).ok()
    }
}

// MARK: - Endpoints

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherServiceError {
    BadStatus,
    Oversize,
    Decode,
    NoResults,
    InvalidPayload,
}

pub struct WeatherEndpoints;

impl WeatherEndpoints {
    pub const GEOCODE_HOST: &'static str = "geocoding-api.open-meteo.com";
    pub const FORECAST_HOST: &'static str = "api.open-meteo.com";
    pub const TIMEOUT: f64 = 10.0;
    pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;

    /// `https://geocoding-api.open-meteo.com/v1/search?name=<display>&
    /// count=1&language=en&format=json`, percent-encoded.
    pub fn geocode_url(display_query: &str) -> String {
        format!(
            "https://{}/v1/search?name={}&count=1&language=en&format=json",
            Self::GEOCODE_HOST,
            percent_encode(display_query)
        )
    }

    /// The exact multi-metric request: current and apparent temperature plus
    /// one day's high/low, in Celsius, in the place's own timezone.
    pub fn forecast_url(latitude: f64, longitude: f64) -> String {
        format!(
            "https://{}/v1/forecast?latitude={}&longitude={}&current=temperature_2m,apparent_temperature&daily=temperature_2m_max,temperature_2m_min&forecast_days=1&temperature_unit=celsius&timezone=auto",
            Self::FORECAST_HOST,
            format::shortest(latitude),
            format::shortest(longitude)
        )
    }

    /// HTTP 2xx plus the size cap. A non-HTTP response (an injected file or
    /// mock transport) skips the status check but keeps the cap.
    pub fn validated_data(
        data_len: usize,
        status: Option<u16>,
    ) -> Result<(), WeatherServiceError> {
        if let Some(status) = status {
            if !(200..300).contains(&status) {
                return Err(WeatherServiceError::BadStatus);
            }
        }
        if data_len > Self::MAX_RESPONSE_BYTES {
            return Err(WeatherServiceError::Oversize);
        }
        Ok(())
    }

    pub fn validated_bytes(data: &[u8], status: Option<u16>) -> Result<(), WeatherServiceError> {
        Self::validated_data(data.len(), status)
    }
}

/// Percent-encodes a query value the way URLComponents does for a place:
/// UTF-8 bytes outside the unreserved set and a few query-safe characters are
/// escaped. Spaces become `%20`, never `+`.
fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        let keep = byte.is_ascii_alphanumeric() || b"-._~!$'()*,;:@/?".contains(byte);
        if keep {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

// MARK: - Persistent cache

#[derive(Debug, Serialize, Deserialize)]
struct WeatherCacheFile {
    #[serde(default)]
    entries: HashMap<String, WeatherSnapshot>,
}

/// File-backed atomic cache of last-good snapshots by canonical query.
#[derive(Debug, Clone)]
pub struct WeatherStore {
    pub file_url: PathBuf,
}

impl WeatherStore {
    pub fn new(directory: &Path) -> Self {
        let _ = std::fs::create_dir_all(directory);
        WeatherStore { file_url: directory.join("weather.json") }
    }

    /// Sanitized cache: malformed files decode as empty, invalid snapshots are
    /// dropped.
    pub fn load(&self) -> HashMap<String, WeatherSnapshot> {
        let Ok(data) = std::fs::read(&self.file_url) else {
            return HashMap::new();
        };
        let Ok(file) = serde_json::from_slice::<WeatherCacheFile>(&data) else {
            return HashMap::new();
        };
        file.entries.into_iter().filter(|(_, s)| s.is_valid()).collect()
    }

    /// Writes the sanitized entries atomically (temp file renamed over the
    /// cache). Returns whether the write succeeded.
    pub fn save(&self, entries: &HashMap<String, WeatherSnapshot>) -> bool {
        let clean: HashMap<&String, &WeatherSnapshot> =
            entries.iter().filter(|(_, s)| s.is_valid()).collect();
        let clean: HashMap<String, WeatherSnapshot> =
            clean.into_iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let Ok(data) = serde_json::to_vec(&WeatherCacheFile { entries: clean }) else {
            return false;
        };
        let tmp = self.file_url.with_extension("json.tmp");
        if std::fs::write(&tmp, &data).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return false;
        }
        if self.file_url.exists() && std::fs::remove_file(&self.file_url).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return false;
        }
        if std::fs::rename(&tmp, &self.file_url).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return false;
        }
        true
    }
}

// MARK: - Cache + refresh flow

/// In-memory last-good cache over a [`WeatherStore`].
///
/// The network lives in the app (or a test transport); this type validates
/// provider documents, installs snapshots, keeps stale last-good data on
/// failure, and persists successful results.
#[derive(Debug, Clone)]
pub struct WeatherRefresher {
    pub store: WeatherStore,
    pub cache_ttl: f64,
    cache: HashMap<String, WeatherSnapshot>,
}

impl WeatherRefresher {
    /// A cached snapshot older than this triggers a refresh (10 minutes).
    pub const CACHE_TTL: f64 = 600.0;

    pub fn new(store: WeatherStore) -> Self {
        let cache = store.load();
        WeatherRefresher { store, cache_ttl: Self::CACHE_TTL, cache }
    }

    /// The last-good snapshot for a query, if any (stale or fresh).
    pub fn cached_snapshot(&self, query: &WeatherQuery) -> Option<WeatherSnapshot> {
        self.cached_snapshot_for_key(&query.key)
    }

    pub fn cached_snapshot_for_key(&self, key: &str) -> Option<WeatherSnapshot> {
        self.cache.get(key).filter(|s| s.is_valid()).cloned()
    }

    pub fn snapshot_for_key(&self, key: &str) -> Option<&WeatherSnapshot> {
        self.cache.get(key).filter(|s| s.is_valid())
    }

    /// True when the query has no cached snapshot or it is older than the TTL.
    pub fn is_stale(&self, key: &str, now: f64) -> bool {
        match self.cache.get(key) {
            Some(snapshot) if snapshot.is_valid() => now - snapshot.fetched_at > self.cache_ttl,
            _ => true,
        }
    }

    /// Installs a validated snapshot without any network and persists it.
    /// Invalid snapshots are refused and change nothing.
    pub fn inject(&mut self, snapshot: WeatherSnapshot) -> bool {
        if !snapshot.is_valid() {
            return false;
        }
        self.cache.insert(snapshot.query_key.clone(), snapshot);
        self.store.save(&self.cache);
        true
    }

    /// Refreshes one query from already-fetched provider documents. Any
    /// failure keeps serving the stale last-good snapshot (or `None` when the
    /// place was never cached) and never overwrites it.
    pub fn refresh_place(
        &mut self,
        query_key: &str,
        display_query: &str,
        geocode: Option<&serde_json::Value>,
        forecast: Option<&serde_json::Value>,
        now: f64,
    ) -> Option<WeatherSnapshot> {
        let fresh = (|| {
            let geocode = WeatherGeocodeDocument::parse(geocode?)?;
            let place = geocode.top()?.clone();
            let forecast = WeatherForecastDocument::parse(forecast?)?;
            let metrics = forecast.celsius_metrics()?;
            let snapshot = WeatherSnapshot {
                query_key: query_key.to_owned(),
                display_query: display_query.to_owned(),
                place_name: place.name,
                country: place.country,
                latitude: place.latitude,
                longitude: place.longitude,
                temperature_celsius: metrics.current,
                apparent_celsius: Some(metrics.apparent),
                high_celsius: Some(metrics.high),
                low_celsius: Some(metrics.low),
                fetched_at: now,
            };
            snapshot.is_valid().then_some(snapshot)
        })();
        match fresh {
            Some(snapshot) => {
                self.cache.insert(query_key.to_owned(), snapshot.clone());
                self.store.save(&self.cache);
                Some(snapshot)
            }
            None => self.cached_snapshot_for_key(query_key),
        }
    }

    pub fn refresh(
        &mut self,
        query: &WeatherQuery,
        geocode: Option<&serde_json::Value>,
        forecast: Option<&serde_json::Value>,
        now: f64,
    ) -> Option<WeatherSnapshot> {
        self.refresh_place(&query.key, &query.display, geocode, forecast, now)
    }
}

/// The pure weather-line evaluation: ready -> number, loading -> quiet skip,
/// terminal failure -> the stable `Weather unavailable` sentinel.
pub fn eval_weather_line(
    query: &WeatherQuery,
    weather: &WeatherContext,
    decimal_places: usize,
) -> Option<crate::answer::Answer> {
    let _ = decimal_places; // Swift's roundResult ignores the place count.
    match weather.lookup(query) {
        WeatherLookup::Ready(snapshot) => snapshot.celsius(query.kind).map(|value| {
            crate::answer::Answer::Number {
                value: format::round_result(value),
                unit: Some(CELSIUS_UNIT_LABEL.to_owned()),
                kind: crate::number::NumericKind::Plain,
                fraction: None,
            }
        }),
        WeatherLookup::Loading => None,
        WeatherLookup::Unavailable => Some(crate::answer::Answer::error(UNAVAILABLE_MESSAGE)),
    }
}

/// Reads a display place from a place argument (used by the app glue).
pub fn display_place(text: &str) -> String {
    text::trim(text).split_whitespace().collect::<Vec<_>>().join(" ")
}
