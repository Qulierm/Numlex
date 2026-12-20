//! Engine-side validation of custom timezone rows, shared by the lane
//! and the future settings UI.

use crate::temporal::context::{CustomTimeZone, TemporalPreferences, Zone};
use crate::temporal::timezone::{resolve_zone};
use crate::temporal::timezone_catalog::TimezoneCatalog;
use std::collections::HashSet;

pub const MAX_NAME_LENGTH: usize = 60;
pub const MAX_IDENTIFIER_LENGTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomTimeZoneState {
    Empty,
    Incomplete,
    InvalidName,
    Duplicate,
    BuiltInCollision,
    UnknownZone,
    Active,
}

impl CustomTimeZoneState {
    pub fn is_active(self) -> bool {
        self == CustomTimeZoneState::Active
    }
}

/// The canonical comparison key: trimmed, lowercased, whitespace runs
/// collapsed to one space.
pub fn canonical_name(raw: &str) -> String {
    raw.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a name could ever be an alias: 1...60 characters starting
/// with a letter and containing only letters, digits, spaces, `-`, `'`,
/// `.`, `_`, `+`.
pub fn is_valid_name_shape(raw: &str) -> bool {
    let trimmed = raw.trim_matches(|c: char| c.is_whitespace());
    if trimmed.is_empty() || trimmed.chars().count() > MAX_NAME_LENGTH {
        return false;
    }
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else { return false };
    if !first.is_alphabetic() {
        return false;
    }
    chars.all(|c| {
        c.is_alphabetic()
            || c.is_numeric()
            || matches!(c, ' ' | '-' | '\'' | '.' | '_' | '+')
    })
}

/// A name the bundled catalog already answers: IANA id/alias, city,
/// country name/code, IATA/ICAO, fixed abbreviation or GMT/UTC offset.
pub fn is_built_in_name(
    raw: &str,
    catalog: Option<&TimezoneCatalog>,
) -> bool {
    let Some(catalog) = catalog else { return false };
    resolve_zone(raw, catalog, &TemporalPreferences::defaults()).is_some()
}

/// The state of ONE row.
pub fn custom_time_zone_state(
    name: &str,
    identifier: &str,
    zones: &[CustomTimeZone],
    excluding: Option<&str>,
    catalog: Option<&TimezoneCatalog>,
) -> CustomTimeZoneState {
    let trimmed_name = name.trim_matches(|c: char| c.is_whitespace());
    let trimmed_id = identifier.trim_matches(|c: char| c.is_whitespace());
    if trimmed_name.is_empty() && trimmed_id.is_empty() {
        return CustomTimeZoneState::Empty;
    }
    if trimmed_name.is_empty() || trimmed_id.is_empty() {
        return CustomTimeZoneState::Incomplete;
    }
    if !is_valid_name_shape(trimmed_name) {
        return CustomTimeZoneState::InvalidName;
    }
    let key = canonical_name(trimmed_name);
    for zone in zones {
        if excluding.is_some_and(|id| id == zone.id) {
            continue;
        }
        if canonical_name(&zone.name) == key {
            return CustomTimeZoneState::Duplicate;
        }
    }
    if is_built_in_name(trimmed_name, catalog) {
        return CustomTimeZoneState::BuiltInCollision;
    }
    if Zone::from_identifier(trimmed_id).is_none() {
        return CustomTimeZoneState::UnknownZone;
    }
    CustomTimeZoneState::Active
}

/// Every row's state in one pass (row order preserved).
pub fn custom_time_zone_states(
    zones: &[CustomTimeZone],
    catalog: Option<&TimezoneCatalog>,
) -> Vec<CustomTimeZoneState> {
    zones
        .iter()
        .map(|zone| {
            custom_time_zone_state(
                &zone.name,
                &zone.identifier,
                zones,
                Some(&zone.id),
                catalog,
            )
        })
        .collect()
}

/// The alias a fresh row gets: `Alias`, `Alias 2`, ... — collision-free
/// against the current custom names and the built-in sources.
pub fn generated_time_zone_name(
    taken: &HashSet<String>,
    catalog: Option<&TimezoneCatalog>,
) -> String {
    let base = "Alias";
    if !taken.contains(&canonical_name(base)) && !is_built_in_name(base, catalog) {
        return base.to_owned();
    }
    let mut n = 2;
    while n < 10_000 {
        let candidate = format!("{base} {n}");
        if !taken.contains(&canonical_name(&candidate)) && !is_built_in_name(&candidate, catalog) {
            return candidate;
        }
        n += 1;
    }
    format!("{base} {n}")
}

/// The active aliases only, in row order: what the lane consumes.
pub fn active_zones(
    zones: &[CustomTimeZone],
    catalog: Option<&TimezoneCatalog>,
) -> Vec<CustomTimeZone> {
    zones
        .iter()
        .zip(custom_time_zone_states(zones, catalog))
        .filter(|(_, state)| state.is_active())
        .map(|(zone, _)| zone.clone())
        .collect()
}
