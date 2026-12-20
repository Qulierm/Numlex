//! Geography: coordinates, great-circle distance, DMS/degree lines and the
//! strict `location`/`latitude`/`longitude`/`distance between` queries.

use crate::answer::Answer;
use crate::format;
use crate::number::NumericKind;
use crate::region::NumberFormat;
use crate::sheet::{SheetLineAnalysis, SheetLineKind};
use crate::text;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use unicode_segmentation::UnicodeSegmentation;

// MARK: - Coordinates and the great-circle contract

/// One validated geographic coordinate (WGS84).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeoCoordinate {
    pub latitude: f64,
    pub longitude: f64,
}

impl GeoCoordinate {
    pub fn new(latitude: f64, longitude: f64) -> Self {
        GeoCoordinate { latitude, longitude }
    }

    /// Defensive validation: finite in-range components.
    pub fn is_valid(&self) -> bool {
        self.latitude.is_finite()
            && (-90.0..=90.0).contains(&self.latitude)
            && self.longitude.is_finite()
            && (-180.0..=180.0).contains(&self.longitude)
    }
}

/// The great-circle distance contract.
pub struct Haversine;

impl Haversine {
    /// WGS84 mean Earth radius (metres).
    pub const EARTH_RADIUS: f64 = 6_371_008.8;

    /// The great-circle distance in metres between two coordinates.
    pub fn meters(a: GeoCoordinate, b: GeoCoordinate) -> f64 {
        if !a.is_valid() || !b.is_valid() {
            return f64::NAN;
        }
        if a.latitude == b.latitude && a.longitude == b.longitude {
            return 0.0;
        }
        let phi1 = a.latitude.to_radians();
        let phi2 = b.latitude.to_radians();
        let delta_phi = (b.latitude - a.latitude).to_radians();
        let delta_lambda = (b.longitude - a.longitude).to_radians();
        let h = (delta_phi / 2.0).sin().powi(2)
            + phi1.cos() * phi2.cos() * (delta_lambda / 2.0).sin().powi(2);
        let hc = h.clamp(0.0, 1.0);
        let central = 2.0 * hc.sqrt().asin();
        let d = Self::EARTH_RADIUS * central;
        d.clamp(0.0, Self::EARTH_RADIUS * std::f64::consts::PI)
    }
}

// MARK: - DMS (degrees / minutes / seconds)

/// One decimal-degree value split into degrees, minutes and seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DMSParts {
    pub degrees: i32,
    pub minutes: i32,
    pub seconds: f64,
    pub negative: bool,
}

pub struct DMSTools;

impl DMSTools {
    /// Decimal degrees -> DMS with carry-safe rounding (one decimal second,
    /// ties away from zero, carry normalized).
    pub fn from_decimal(degrees: f64) -> Option<DMSParts> {
        if !degrees.is_finite() || degrees.abs() > 180.0 {
            return None;
        }
        let negative = degrees < 0.0;
        let magnitude = degrees.abs();
        let total_seconds = magnitude * 3600.0;
        let d = (total_seconds / 3600.0) as i32;
        let mut rem = total_seconds - d as f64 * 3600.0;
        let m = (rem / 60.0) as i32;
        rem -= m as f64 * 60.0;
        let s = (rem * 10.0).round() / 10.0;
        let mut minutes = m;
        let mut degrees_out = d;
        let mut seconds = s;
        if seconds >= 60.0 {
            seconds -= 60.0;
            minutes += 1;
        }
        if minutes >= 60 {
            minutes -= 60;
            degrees_out += 1;
        }
        if degrees_out > 180 {
            return None;
        }
        Some(DMSParts {
            degrees: degrees_out,
            minutes,
            seconds,
            negative,
        })
    }

    /// DMS -> decimal degrees.
    pub fn to_decimal(parts: DMSParts) -> f64 {
        let value =
            parts.degrees as f64 + parts.minutes as f64 / 60.0 + parts.seconds / 3600.0;
        if parts.negative {
            -value
        } else {
            value
        }
    }

    /// The canonical display: `156° 44′ 31.2″`, decimal-comma seconds render
    /// `31,2″`, whole seconds drop their `.0`, negatives take the sign.
    pub fn display(parts: DMSParts, format: &NumberFormat) -> String {
        let sign = if parts.negative { "-" } else { "" };
        let seconds = if parts.seconds == parts.seconds.round() {
            (parts.seconds as i32).to_string()
        } else if format.decimal_comma() {
            format!("{}", parts.seconds).replace('.', ",")
        } else {
            format!("{}", parts.seconds)
        };
        format!(
            "{}{}° {}′ {}″",
            sign, parts.degrees, parts.minutes, seconds
        )
    }

    /// One DMS component as typed: integer degrees plus optional minutes and
    /// seconds. Returns the decimal value.
    pub fn decimal_component(input: &str, format: &NumberFormat) -> Option<f64> {
        let t = text::trim(input);
        if t.is_empty() {
            return None;
        }
        let mut rest = t;
        let mut negative = false;
        if let Some(stripped) = rest.strip_prefix('-') {
            negative = true;
            rest = stripped;
        }
        let (d, used) = scan_int(rest)?;
        rest = &rest[used..];
        if rest.is_empty() {
            let value = d as f64;
            return Some(if negative { -value } else { value });
        }
        if !(rest.starts_with('′') || rest.starts_with('\'')) {
            return None;
        }
        rest = &rest[rest.chars().next()?.len_utf8()..];
        rest = rest.trim_start_matches([' ', '\t']);
        let (m, used) = scan_int(rest)?;
        rest = &rest[used..];
        if !(0..=59).contains(&m) {
            return None;
        }
        if rest.is_empty() {
            let value = d as f64 + m as f64 / 60.0;
            return Some(if negative { -value } else { value });
        }
        let has_double = rest.starts_with('″');
        let has_two = rest.starts_with("''");
        if !(has_double || has_two) {
            return None;
        }
        rest = if has_double {
            &rest['″'.len_utf8()..]
        } else {
            &rest[2..]
        };
        rest = rest.trim_start_matches([' ', '\t']);
        let s = scan_seconds(rest, format)?;
        if s >= 60.0 {
            return None;
        }
        let value = d as f64 + m as f64 / 60.0 + s / 3600.0;
        Some(if negative { -value } else { value })
    }

    /// `48.8566` / `48,8566` (context decimal) — one coordinate or bare angle.
    pub fn decimal_number(input: &str, format: &NumberFormat) -> Option<f64> {
        let t = text::trim(input);
        if t.is_empty() {
            return None;
        }
        let mut out = String::new();
        let mut seen_decimal = false;
        let decimal_char = if format.decimal_comma() { ',' } else { '.' };
        let mut group_chars: HashSet<char> = HashSet::new();
        if format.legacy {
            group_chars.insert(',');
        } else {
            group_chars.insert(format.grouping_separator);
            group_chars.extend(format.input_grouping.iter().copied());
        }
        let has_number = t.chars().any(|c| c.is_numeric());
        for c in t.chars() {
            if c == '-' {
                if !out.is_empty() {
                    return None;
                }
                out.push(c);
                continue;
            }
            if c == decimal_char {
                if seen_decimal || !has_number {
                    return None;
                }
                if !(out.chars().last().is_some_and(|last| last.is_numeric()) || out == "-") {
                    return None;
                }
                seen_decimal = true;
                out.push('.');
                continue;
            }
            if c == '.' && !format.decimal_comma() {
                if !seen_decimal {
                    seen_decimal = true;
                    out.push('.');
                }
                continue;
            }
            if group_chars.contains(&c) {
                continue;
            }
            if !(c.is_numeric() && c.is_ascii()) {
                return None;
            }
            out.push(c);
        }
        if out.is_empty() || out == "-" || !out.chars().any(|c| c.is_numeric()) {
            return None;
        }
        let value: f64 = out.parse().ok()?;
        value.is_finite().then_some(value)
    }
}

fn scan_int(text: &str) -> Option<(i32, usize)> {
    let mut n: i64 = 0;
    let mut used = 0;
    for (i, c) in text.char_indices() {
        if !(c.is_numeric() && c.is_ascii()) {
            break;
        }
        n = n * 10 + (c as u32 - '0' as u32) as i64;
        used = i + c.len_utf8();
        if n > 1_000_000 {
            return None;
        }
    }
    if used == 0 {
        return None;
    }
    Some((n as i32, used))
}

/// A seconds component with at most ONE decimal place.
fn scan_seconds(input: &str, format: &NumberFormat) -> Option<f64> {
    let t = text::trim(input);
    let text = if format.decimal_comma() {
        t.replace(',', ".")
    } else {
        t.to_owned()
    };
    let mut int_part = String::new();
    let mut frac_part = String::new();
    let mut seen_dot = false;
    for c in text.chars() {
        if c == '.' && !seen_dot {
            seen_dot = true;
            continue;
        }
        if seen_dot {
            if !(c.is_numeric() && c.is_ascii()) || frac_part.len() >= 2 {
                return None;
            }
            frac_part.push(c);
        } else {
            if !(c.is_numeric() && c.is_ascii()) {
                return None;
            }
            int_part.push(c);
        }
    }
    if int_part.is_empty() {
        return None;
    }
    let combined = if frac_part.is_empty() {
        int_part
    } else {
        format!("{int_part}.{frac_part}")
    };
    let value: f64 = combined.parse().ok()?;
    value.is_finite().then_some(value)
}

// MARK: - Coordinate presentation

pub struct GeoPresentation;

impl GeoPresentation {
    /// The retypeable coordinate pair. The component separator follows the
    /// decimal context (`;` in decimal-comma modes); components themselves
    /// always use a dot, mirroring Swift 5.0.1.
    pub fn coordinate_text(coordinate: GeoCoordinate, format: &NumberFormat) -> String {
        let separator = if format.decimal_separator == ',' { " ; " } else { ", " };
        format!(
            "{}{}{}",
            component_text(coordinate.latitude, true),
            separator,
            component_text(coordinate.longitude, false)
        )
    }

    /// Trimmed decimal digits of a non-negative value (up to `max` decimals).
    pub fn trimmed_digits(value: f64, max: usize, decimal_sep: &str) -> String {
        let dec = max.min(6);
        if value >= 1e9 {
            return format!("{value:.3}").replace('.', decimal_sep);
        }
        let mut text = format!("{value:.dec$}");
        if text.contains('.') {
            while text.ends_with('0') {
                text.pop();
            }
            if text.ends_with('.') {
                text.pop();
            }
        }
        text.replace('.', decimal_sep)
    }
}

fn component_text(value: f64, latitude: bool) -> String {
    let hemisphere = match (latitude, value < 0.0) {
        (true, true) => "S",
        (true, false) => "N",
        (false, true) => "W",
        (false, false) => "E",
    };
    let digits = GeoPresentation::trimmed_digits(value.abs(), 6, ".");
    format!("{digits}° {hemisphere}")
}

// MARK: - Query parsing

/// The strict place-name scanner shared by every geo line.
pub fn scan_geo_place(input: &str) -> Option<(String, String)> {
    let mut t = text::trim(input);
    if t.graphemes(true).count() >= 2 && t.starts_with('"') && t.ends_with('"') {
        let inner = &t[1..t.len() - 1];
        if inner.contains('"') {
            return None;
        }
        t = text::trim(inner);
    } else if t.contains('"') {
        return None;
    }
    if t.is_empty() || t.graphemes(true).count() > 100 {
        return None;
    }
    if t.contains(crate::REFERENCE) {
        return None;
    }
    if t.chars().any(char::is_control) {
        return None;
    }
    let allowed_extra = [',', '.', '\'', '’', '-'];
    let mut has_alnum = false;
    for grapheme in t.graphemes(true) {
        if grapheme
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c.is_numeric())
        {
            has_alnum = true;
            continue;
        }
        if grapheme == " " {
            continue;
        }
        let mut chars = grapheme.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if allowed_extra.contains(&c) => {}
            _ => return None,
        }
    }
    if !has_alnum {
        return None;
    }
    if t.contains(" -") || t.contains("- ") {
        return None;
    }
    let display = t.split_whitespace().collect::<Vec<_>>().join(" ");
    Some((display.to_lowercase(), display))
}

/// One endpoint of a `distance between` query.
#[derive(Debug, Clone, PartialEq)]
pub enum GeoEndpoint {
    Place { key: String, display: String },
    Coordinate(GeoCoordinate),
}

impl GeoEndpoint {
    fn signature(&self) -> String {
        match self {
            GeoEndpoint::Place { key, .. } => format!("p:{key}"),
            GeoEndpoint::Coordinate(c) => format!(
                "c:{},{}",
                format::shortest(c.latitude),
                format::shortest(c.longitude)
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum GeoQueryKind {
    Location,
    Latitude,
    Longitude,
    Distance { a: GeoEndpoint, b: GeoEndpoint },
}

/// One strict geography query line.
#[derive(Debug, Clone, PartialEq)]
pub struct GeoQuery {
    pub kind: GeoQueryKind,
    pub key: String,
    pub display: String,
}

impl GeoQuery {
    pub fn parse(line: &str, format: &NumberFormat) -> Option<GeoQuery> {
        let trimmed = text::trim(line);
        if trimmed.is_empty() || trimmed.contains(crate::REFERENCE) {
            return None;
        }
        if let Some(rest) = keyword_prefix(trimmed, "location of") {
            let (key, display) = scan_geo_place(rest)?;
            return Some(GeoQuery {
                kind: GeoQueryKind::Location,
                key: format!("loc:{key}"),
                display,
            });
        }
        if let Some(rest) = keyword_prefix(trimmed, "latitude of") {
            let (key, display) = scan_geo_place(rest)?;
            return Some(GeoQuery {
                kind: GeoQueryKind::Latitude,
                key: format!("lat:{key}"),
                display,
            });
        }
        if let Some(rest) = keyword_prefix(trimmed, "longitude of") {
            let (key, display) = scan_geo_place(rest)?;
            return Some(GeoQuery {
                kind: GeoQueryKind::Longitude,
                key: format!("lon:{key}"),
                display,
            });
        }
        if let Some(rest) = keyword_prefix(trimmed, "distance between") {
            let (a, b) = parse_endpoints(rest, format)?;
            let key = format!("dist:{};{}", a.signature(), b.signature());
            return Some(GeoQuery {
                kind: GeoQueryKind::Distance { a, b },
                key,
                display: String::new(),
            });
        }
        None
    }

    /// Every geo line of the content, deduplicated by key in sheet order.
    pub fn scan_queries(content: &str, format: &NumberFormat) -> Vec<GeoQuery> {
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
            if let Some(query) = Self::parse(&analysis.evaluation_projection, format) {
                if seen.insert(query.key.clone()) {
                    out.push(query);
                }
            }
        }
        out
    }

    pub fn signature(queries: &[GeoQuery]) -> String {
        queries.iter().map(|q| q.key.as_str()).collect::<Vec<_>>().join("\n")
    }

    pub fn is_unavailable_message(message: &str) -> bool {
        message == UNAVAILABLE_MESSAGE
    }
}

pub const UNAVAILABLE_MESSAGE: &str = "Location unavailable";

/// The text after a leading keyword (case-insensitive, standalone, flexible
/// spacing), or `None`.
fn keyword_prefix<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
    let end = keyword.len();
    if text.len() <= end || !text.is_char_boundary(end) {
        return None;
    }
    if !text[..end].eq_ignore_ascii_case(keyword) {
        return None;
    }
    let rest = &text[end..];
    let first = rest.chars().next()?;
    if !first.is_whitespace() {
        return None;
    }
    let tail = rest.trim_start_matches(char::is_whitespace);
    if tail.is_empty() {
        return None;
    }
    Some(tail)
}

/// Splits the `distance between` remainder on the LAST standalone ` and ` of
/// the unquoted text, then parses both endpoints.
pub fn parse_endpoints(
    text: &str,
    format: &NumberFormat,
) -> Option<(GeoEndpoint, GeoEndpoint)> {
    let bytes = text.as_bytes();
    let mut candidates: Vec<usize> = Vec::new();
    if bytes.len() >= 5 {
        for i in 0..=bytes.len() - 5 {
            if text.is_char_boundary(i)
                && bytes[i..i + 5].eq_ignore_ascii_case(b" and ")
                && quote_parity(text, i) == 0
            {
                candidates.push(i);
            }
        }
    }
    let last = *candidates.last()?;
    let a = text::trim(&text[..last]);
    let b = text::trim(&text[last + 5..]);
    if a.is_empty() || b.is_empty() {
        return None;
    }
    Some((parse_geo_endpoint(a, format)?, parse_geo_endpoint(b, format)?))
}

fn quote_parity(text: &str, before: usize) -> usize {
    text[..before].chars().filter(|c| *c == '"').count() % 2
}

/// One endpoint: quoted place, explicit coordinate pair, or bare place.
pub fn parse_geo_endpoint(text: &str, format: &NumberFormat) -> Option<GeoEndpoint> {
    if text.starts_with('"') && text.ends_with('"') && text.chars().count() >= 2 {
        let inner = &text[1..text.len() - 1];
        if inner.contains('"') {
            return None;
        }
        let (key, display) = scan_geo_place(inner)?;
        return Some(GeoEndpoint::Place { key, display });
    }
    if let Some((lat, lon)) = coordinate_pair(text, format) {
        return Some(GeoEndpoint::Coordinate(GeoCoordinate {
            latitude: lat.latitude,
            longitude: lon.longitude,
        }));
    }
    let (key, display) = scan_geo_place(text)?;
    Some(GeoEndpoint::Place { key, display })
}

/// `<num>[° [N|S]] <sep> <num>[° [E|W]]` — the explicit offline pair.
pub fn coordinate_pair(
    text: &str,
    format: &NumberFormat,
) -> Option<(GeoCoordinate, GeoCoordinate)> {
    let t = text::trim(text);
    let separator = if format.decimal_comma() { ';' } else { ',' };
    let other = if format.decimal_comma() { ',' } else { ';' };
    if !t.contains(separator) || t.contains(other) {
        return None;
    }
    let parts: Vec<&str> = t.split(separator).collect();
    if parts.len() != 2 {
        return None;
    }
    let lat = coordinate_component(parts[0], true, format)?;
    let lon = coordinate_component(parts[1], false, format)?;
    Some((lat, lon))
}

/// One signed coordinate component with an optional cardinal.
pub fn coordinate_component(
    text: &str,
    latitude: bool,
    format: &NumberFormat,
) -> Option<GeoCoordinate> {
    let t = text::trim(text);
    if t.is_empty() {
        return None;
    }
    let mut number_part = t;
    let mut cardinal: Option<char> = None;
    if let Some(degree_index) = t.find('°') {
        let after = text::trim(&t[degree_index + '°'.len_utf8()..]).to_uppercase();
        if !after.is_empty() {
            let mut chars = after.chars();
            let first = chars.next()?;
            if chars.next().is_none() && "NSEW".contains(first) {
                cardinal = Some(first);
                number_part = &t[..degree_index];
            } else {
                return None;
            }
        } else {
            number_part = &t[..degree_index];
        }
    } else {
        let mut chars = t.chars();
        let last = chars.next_back()?;
        let before = chars.next_back();
        let upper = last.to_uppercase().to_string();
        if upper.chars().count() == 1
            && "NSEW".contains(upper.chars().next()?)
            && before == Some(' ')
            && t.chars().count() >= 2
        {
            cardinal = upper.chars().next();
            let trim_last = &t[..t.len() - last.len_utf8()];
            number_part = text::trim(trim_last);
        }
    }
    let mut value = DMSTools::decimal_number(number_part, format)?;
    if let Some(cardinal) = cardinal {
        match (latitude, cardinal) {
            (true, 'N') | (true, 'S') | (false, 'E') | (false, 'W') => {}
            _ => return None,
        }
        if value < 0.0 {
            return None;
        }
        if cardinal == 'S' || cardinal == 'W' {
            value = -value;
        }
    } else {
        let bound = if latitude { 90.0 } else { 180.0 };
        if value.abs() > bound {
            return None;
        }
    }
    let coordinate = GeoCoordinate {
        latitude: if latitude { value } else { 0.0 },
        longitude: if latitude { 0.0 } else { value },
    };
    coordinate.is_valid().then_some(coordinate)
}

// MARK: - Snapshots and the pure evaluation context

/// One validated place reading for a canonical place key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoSnapshot {
    pub place_key: String,
    pub display_place: String,
    pub place_name: String,
    pub country: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub fetched_at: f64,
}

impl GeoSnapshot {
    pub fn new(
        place_key: String,
        display_place: String,
        place_name: String,
        country: Option<String>,
        latitude: f64,
        longitude: f64,
        fetched_at: f64,
    ) -> Self {
        GeoSnapshot {
            place_key,
            display_place,
            place_name,
            country,
            latitude,
            longitude,
            fetched_at,
        }
    }

    /// Defensive validation: finite in-range coordinates, non-empty key/name.
    pub fn is_valid(&self) -> bool {
        if self.place_key.is_empty() || text::trim(&self.place_name).is_empty() {
            return false;
        }
        self.latitude.is_finite()
            && (-90.0..=90.0).contains(&self.latitude)
            && self.longitude.is_finite()
            && (-180.0..=180.0).contains(&self.longitude)
    }

    pub fn coordinate(&self) -> GeoCoordinate {
        GeoCoordinate::new(self.latitude, self.longitude)
    }
}

/// The pure evaluation context for geography lines.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GeoContext {
    pub snapshots: HashMap<String, GeoSnapshot>,
    pub pending_keys: HashSet<String>,
    pub failed_keys: HashSet<String>,
}

impl GeoContext {
    pub fn coordinate_for_place_key(&self, key: &str) -> Option<GeoCoordinate> {
        let snapshot = self.snapshots.get(key)?;
        snapshot.is_valid().then(|| snapshot.coordinate())
    }
}

/// A process-wide empty context for contexts that do not supply geography.
pub fn empty_context() -> &'static GeoContext {
    static EMPTY: OnceLock<GeoContext> = OnceLock::new();
    EMPTY.get_or_init(GeoContext::default)
}

/// The pure geo-line evaluation: ready snapshots answer synchronously, a
/// loading place is quiet (`None`), a failed/unresolvable place is the
/// `Location unavailable` error.
pub fn eval_geo_line(
    query: &GeoQuery,
    geo: &GeoContext,
    _decimal_places: usize,
    _format: &NumberFormat,
) -> Option<Answer> {
    match &query.kind {
        GeoQueryKind::Location | GeoQueryKind::Latitude | GeoQueryKind::Longitude => {
            let bare = query.key.get(4..).unwrap_or("");
            if let Some(snapshot) = geo.snapshots.get(bare) {
                if snapshot.is_valid() {
                    return Some(match &query.kind {
                        GeoQueryKind::Location => Answer::Location {
                            name: snapshot.place_name.clone(),
                            country: snapshot.country.clone(),
                            coordinate: snapshot.coordinate(),
                        },
                        GeoQueryKind::Latitude => Answer::Number {
                            value: snapshot.coordinate().latitude,
                            unit: Some("°".to_owned()),
                            kind: NumericKind::Plain,
                            fraction: None,
                        },
                        GeoQueryKind::Longitude => Answer::Number {
                            value: snapshot.coordinate().longitude,
                            unit: Some("°".to_owned()),
                            kind: NumericKind::Plain,
                            fraction: None,
                        },
                        GeoQueryKind::Distance { .. } => unreachable!(),
                    });
                }
            }
            if geo.pending_keys.contains(bare) {
                return None;
            }
            Some(Answer::error(UNAVAILABLE_MESSAGE))
        }
        GeoQueryKind::Distance { a, b } => {
            enum Resolution {
                Known(GeoCoordinate),
                Loading,
                Failed,
            }
            let resolve = |endpoint: &GeoEndpoint| match endpoint {
                GeoEndpoint::Coordinate(c) => Resolution::Known(*c),
                GeoEndpoint::Place { key, .. } => {
                    if let Some(snapshot) = geo.snapshots.get(key) {
                        if snapshot.is_valid() {
                            return Resolution::Known(snapshot.coordinate());
                        }
                    }
                    if geo.pending_keys.contains(key) {
                        Resolution::Loading
                    } else {
                        Resolution::Failed
                    }
                }
            };
            let ra = resolve(a);
            let rb = resolve(b);
            if matches!(ra, Resolution::Failed) || matches!(rb, Resolution::Failed) {
                return Some(Answer::error(UNAVAILABLE_MESSAGE));
            }
            let (Resolution::Known(ca), Resolution::Known(cb)) = (ra, rb) else {
                return None;
            };
            let distance = Haversine::meters(ca, cb);
            if distance >= 1000.0 {
                return Some(Answer::Number {
                    value: format::round_result(distance / 1000.0),
                    unit: Some("km".to_owned()),
                    kind: NumericKind::Plain,
                    fraction: None,
                });
            }
            Some(Answer::Number {
                value: format::round_result(distance),
                unit: Some("m".to_owned()),
                kind: NumericKind::Plain,
                fraction: None,
            })
        }
    }
}

// MARK: - DMS / degree line lane

pub struct DMSParse;

impl DMSParse {
    pub fn is_owned(line: &str) -> bool {
        let t = text::trim(line);
        let lower = t.to_lowercase();
        if lower.ends_with(" as dms") || lower.ends_with(" as decimal") {
            return true;
        }
        if t.contains('\u{2032}') || t.contains('\u{2033}') {
            return true;
        }
        t.contains('°') && digit_before_degree(t)
    }

    /// The DMS/degree lane. `None` means the line is not owned; owned lines
    /// always answer (a number, a DMS answer or `Invalid angle`).
    pub fn try_line(line: &str, format: &NumberFormat) -> Option<Answer> {
        if !Self::is_owned(line) {
            return None;
        }
        let t = text::trim(line);
        let lower = t.to_lowercase();
        if lower.ends_with(" as dms") {
            let left = drop_last_chars(t, 7);
            let left = text::trim(left);
            let Some(value) = decimal_angle(left, format) else {
                return Some(Answer::error("Invalid angle"));
            };
            let Some(parts) = DMSTools::from_decimal(value) else {
                return Some(Answer::error("Invalid angle"));
            };
            return Some(Answer::Dms(parts));
        }
        if lower.ends_with(" as decimal") {
            let left = drop_last_chars(t, 11);
            let left = text::trim(left);
            let Some(value) = any_angle(left, format) else {
                return Some(Answer::error("Invalid angle"));
            };
            return Some(Answer::Number {
                value,
                unit: Some("°".to_owned()),
                kind: NumericKind::Plain,
                fraction: None,
            });
        }
        if let Some(value) = dms_run(t, format) {
            return Some(Answer::Number {
                value,
                unit: Some("°".to_owned()),
                kind: NumericKind::Plain,
                fraction: None,
            });
        }
        if let Some(value) = clean_decimal_degree(t, format) {
            return Some(Answer::Number {
                value,
                unit: Some("°".to_owned()),
                kind: NumericKind::Plain,
                fraction: None,
            });
        }
        if t.contains('\u{2032}') || t.contains('\u{2033}') {
            return Some(Answer::error("Invalid angle"));
        }
        if let Some(value) = first_number_before_degree(t, format) {
            return Some(Answer::Number {
                value,
                unit: Some("°".to_owned()),
                kind: NumericKind::Plain,
                fraction: None,
            });
        }
        Some(Answer::error("Invalid angle"))
    }
}

fn drop_last_chars(text: &str, count: usize) -> &str {
    if text.chars().count() <= count {
        return "";
    }
    let byte = text
        .char_indices()
        .rev()
        .nth(count - 1)
        .map_or(0, |(i, _)| i);
    &text[..byte]
}

/// True when a digit or sign sits directly before some degree sign.
fn digit_before_degree(text: &str) -> bool {
    let mut previous: Option<char> = None;
    for c in text.chars() {
        if c == '°' {
            if let Some(previous) = previous {
                if previous.is_numeric() || previous == '-' || previous == '+' {
                    return true;
                }
            }
        }
        previous = Some(c);
    }
    false
}

/// `<number> [°] [NSEW]` — a single decimal angle.
fn decimal_angle(text: &str, format: &NumberFormat) -> Option<f64> {
    let t = text::trim(text);
    let upper = t.to_uppercase();
    let mut sign = 1.0;
    let mut value_text = t;
    if upper.ends_with('°') {
        value_text = drop_last_chars(t, 1);
    } else {
        let mut chars = t.chars();
        let last = chars.next_back()?;
        let before = chars.next_back();
        let upper_last = last.to_uppercase().to_string();
        if t.chars().count() >= 2
            && upper_last.chars().count() == 1
            && upper_last.chars().next().is_some_and(|c| "NSEW".contains(c))
            && before == Some(' ')
        {
            value_text = drop_last_chars(t, 1);
            if upper_last == "S" || upper_last == "W" {
                sign = -1.0;
            }
        }
    }
    let cleaned = text::trim(value_text).replace('°', "");
    let value = DMSTools::decimal_number(&cleaned, format)?;
    Some(sign * value)
}

struct DmsComponent {
    value: f64,
    glyph: Option<char>,
}

/// A DMS run: `[sign] D [°] [M [′]] [S [″]]` with at least two components.
fn dms_run(text: &str, format: &NumberFormat) -> Option<f64> {
    let t = text::trim(text);
    let chars: Vec<(usize, char)> = t.char_indices().collect();
    let mut position = 0usize;
    let mut sign = 1.0;
    if let Some((_, '-')) = chars.first() {
        sign = -1.0;
        position = 1;
    } else if let Some((_, '+')) = chars.first() {
        position = 1;
    }
    let mut components: Vec<DmsComponent> = Vec::new();
    while position < chars.len() {
        while position < chars.len() && chars[position].1 == ' ' {
            position += 1;
        }
        if position >= chars.len() {
            break;
        }
        let start = position;
        while position < chars.len()
            && (chars[position].1.is_numeric()
                || chars[position].1 == '.'
                || chars[position].1 == ',')
        {
            position += 1;
        }
        if position == start {
            return None;
        }
        let start_byte = chars[start].0;
        let end_byte = if position < chars.len() {
            chars[position].0
        } else {
            t.len()
        };
        let number_text = t[start_byte..end_byte].to_lowercase();
        let value = DMSTools::decimal_number(&number_text, format)?;
        let mut glyph = None;
        if position < chars.len() {
            let c = chars[position].1;
            if c == '°' || c == '′' || c == '″' {
                glyph = Some(c);
                position += 1;
            }
        }
        components.push(DmsComponent { value, glyph });
    }
    if !(2..=3).contains(&components.len()) {
        return None;
    }
    if components[0].glyph.is_some_and(|g| g != '°') {
        return None;
    }
    if components.len() > 1 && components[1].glyph.is_some_and(|g| g != '′') {
        return None;
    }
    if components.len() > 2 && components[2].glyph != Some('″') {
        return None;
    }
    let degrees = components[0].value;
    let minutes = components[1].value;
    let seconds = if components.len() > 2 { components[2].value } else { 0.0 };
    Some(sign * (degrees + minutes / 60.0 + seconds / 3600.0))
}

/// `<signed number>° [NSEW]` with nothing else.
fn clean_decimal_degree(text: &str, format: &NumberFormat) -> Option<f64> {
    if !text.contains('°') {
        return None;
    }
    let upper = text.to_uppercase();
    let degree_index = upper.find('°')?;
    let value_part = text::trim(&upper[..degree_index]);
    let after = text::trim(&upper[degree_index + '°'.len_utf8()..]);
    let mut sign = 1.0;
    if !after.is_empty() {
        let mut chars = after.chars();
        let first = chars.next()?;
        if chars.next().is_some() || !"NSEW".contains(first) {
            return None;
        }
        if first == 'S' || first == 'W' {
            sign = -1.0;
        }
    }
    if value_part.is_empty() {
        return None;
    }
    let value = DMSTools::decimal_number(value_part, format)?;
    if value < 0.0 {
        return Some(value);
    }
    Some(sign * value)
}

/// The number directly before the first degree sign.
fn first_number_before_degree(text: &str, format: &NumberFormat) -> Option<f64> {
    let degree_index = text.find('°')?;
    let before = &text[..degree_index];
    let chars: Vec<(usize, char)> = before.char_indices().collect();
    if chars.is_empty() {
        return None;
    }
    let mut position = chars.len() - 1;
    while position > 0 && chars[position].1 == ' ' {
        position -= 1;
    }
    let end = position;
    while position > 0
        && (chars[position].1.is_numeric()
            || chars[position].1 == '.'
            || chars[position].1 == ',')
    {
        position -= 1;
    }
    if end <= position {
        return None;
    }
    let start_char = if position == 0 { 0 } else { position + 1 };
    let start_byte = chars[start_char].0;
    let value_text = &before[start_byte..];
    DMSTools::decimal_number(value_text, format)
}

fn any_angle(text: &str, format: &NumberFormat) -> Option<f64> {
    if let Some(value) = dms_run(text, format) {
        return Some(value);
    }
    decimal_angle(text, format)
}

// MARK: - Service: endpoints, cache, refresher

pub struct GeoEndpoints;

impl GeoEndpoints {
    pub const TIMEOUT: f64 = 10.0;
    pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;

    /// The geocode URL (shared with the weather provider builder).
    pub fn geocode_url(display_place: &str) -> String {
        crate::weather::WeatherEndpoints::geocode_url(display_place)
    }

    pub fn validated_data(
        data_len: usize,
        status: Option<u16>,
    ) -> Result<(), crate::weather::WeatherServiceError> {
        crate::weather::WeatherEndpoints::validated_data(data_len, status)
    }
}

/// The top-ranked place of a geocode document as a validated snapshot input.
pub fn geo_place(
    document: &crate::weather::WeatherGeocodeDocument,
) -> Option<(String, Option<String>, f64, f64)> {
    let place = document.top()?;
    Some((
        place.name.clone(),
        place.country.clone(),
        place.latitude,
        place.longitude,
    ))
}

#[derive(Debug, Serialize, Deserialize)]
struct GeoCacheFile {
    #[serde(default)]
    entries: HashMap<String, GeoSnapshot>,
}

/// File-backed atomic cache of last-good place coordinates.
#[derive(Debug, Clone)]
pub struct GeoStore {
    pub file_url: PathBuf,
}

impl GeoStore {
    pub fn new(directory: &Path) -> Self {
        let _ = std::fs::create_dir_all(directory);
        GeoStore { file_url: directory.join("locations.json") }
    }

    pub fn load(&self) -> HashMap<String, GeoSnapshot> {
        let Ok(data) = std::fs::read(&self.file_url) else {
            return HashMap::new();
        };
        let Ok(file) = serde_json::from_slice::<GeoCacheFile>(&data) else {
            return HashMap::new();
        };
        file.entries.into_iter().filter(|(_, s)| s.is_valid()).collect()
    }

    pub fn save(&self, entries: &HashMap<String, GeoSnapshot>) -> bool {
        let clean: HashMap<String, GeoSnapshot> = entries
            .iter()
            .filter(|(_, s)| s.is_valid())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let Ok(data) = serde_json::to_vec(&GeoCacheFile { entries: clean }) else {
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

/// In-memory last-good place cache over a [`GeoStore`].
#[derive(Debug, Clone)]
pub struct GeoRefresher {
    pub store: GeoStore,
    pub cache_ttl: f64,
    cache: HashMap<String, GeoSnapshot>,
}

impl GeoRefresher {
    /// Place coordinates older than this trigger a refresh (30 days).
    pub const CACHE_TTL: f64 = 30.0 * 24.0 * 3600.0;

    pub fn new(store: GeoStore) -> Self {
        let cache = store.load();
        GeoRefresher { store, cache_ttl: Self::CACHE_TTL, cache }
    }

    pub fn cached_snapshot_for_place_key(&self, key: &str) -> Option<GeoSnapshot> {
        self.cache.get(key).filter(|s| s.is_valid()).cloned()
    }

    pub fn snapshot_for_place_key(&self, key: &str) -> Option<&GeoSnapshot> {
        self.cache.get(key).filter(|s| s.is_valid())
    }

    pub fn is_stale(&self, key: &str, now: f64) -> bool {
        match self.cache.get(key) {
            Some(snapshot) if snapshot.is_valid() => now - snapshot.fetched_at > self.cache_ttl,
            _ => true,
        }
    }

    /// Installs a validated snapshot without any network and persists it.
    pub fn inject(&mut self, snapshot: GeoSnapshot) -> bool {
        if !snapshot.is_valid() {
            return false;
        }
        self.cache.insert(snapshot.place_key.clone(), snapshot);
        self.store.save(&self.cache);
        true
    }

    /// Refreshes one place from an already-fetched geocode document. Any
    /// failure keeps serving the stale last-good snapshot (or `None` when the
    /// place was never cached) and never overwrites it.
    pub fn refresh_place(
        &mut self,
        display_place: &str,
        place_key: &str,
        geocode: Option<&serde_json::Value>,
        now: f64,
    ) -> Option<GeoSnapshot> {
        let fresh = (|| {
            let document =
                crate::weather::WeatherGeocodeDocument::parse(geocode?)?;
            let (name, country, latitude, longitude) = geo_place(&document)?;
            let snapshot = GeoSnapshot {
                place_key: place_key.to_owned(),
                display_place: display_place.to_owned(),
                place_name: name,
                country,
                latitude,
                longitude,
                fetched_at: now,
            };
            snapshot.is_valid().then_some(snapshot)
        })();
        match fresh {
            Some(snapshot) => {
                self.cache.insert(place_key.to_owned(), snapshot.clone());
                self.store.save(&self.cache);
                Some(snapshot)
            }
            None => self.cached_snapshot_for_place_key(place_key),
        }
    }
}

/// Reads a display place from a place argument (used by the app glue).
pub fn display_place(input: &str) -> String {
    text::trim(input).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Unused marker so the compiler keeps the byte-range alias documented.
pub type PlaceRange = Range<usize>;
