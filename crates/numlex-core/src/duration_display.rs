//! Natural compound duration text: `1 h 30 min`, `5 s 6 ms`.

use crate::duration::Part;
use crate::format::display_value;
use crate::region::NumberFormat;

const ORDER: [Part; 6] = [
    Part::Week,
    Part::Day,
    Part::Hour,
    Part::Minute,
    Part::Second,
    Part::Millisecond,
];

fn component_for_label(label: &str) -> Option<Part> {
    Part::named(label)
}

fn number(value: f64, places: usize, format: &NumberFormat, allow_fraction: bool) -> String {
    let plain = format.without_compact_notation();
    display_value(value, if allow_fraction { places } else { 0 }, &plain)
}

fn round_to_places(value: f64, places: usize) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let scale = 10f64.powi(places.min(12) as i32);
    let result = (value * scale).round() / scale;
    if result.is_finite() {
        result
    } else {
        value
    }
}

fn is_exact(value: f64) -> bool {
    value.is_finite() && (value - value.round()).abs() < 1e-9
}

/// The natural duration text for a value in `unit_label`'s scale.
pub fn text(value: f64, unit_label: &str, decimal_places: usize, format: &NumberFormat) -> String {
    if let Some(component) = component_for_label(unit_label) {
        if value.is_finite() {
            let seconds = value * component.seconds();
            let tolerance = 1e-9f64.max(0.6e-10 * component.seconds());
            if let Some(natural) = text_seconds(seconds, decimal_places, format, tolerance) {
                return natural;
            }
        }
    }
    let plain = format.without_compact_notation();
    format!(
        "{} {unit_label}",
        display_value(value, decimal_places, &plain)
    )
}

/// The canonical natural text of an exact number of seconds.
pub fn text_seconds(
    seconds: f64,
    decimal_places: usize,
    format: &NumberFormat,
    snap_tolerance: f64,
) -> Option<String> {
    if !seconds.is_finite() {
        return None;
    }
    let negative = seconds < 0.0;
    let mut t = seconds.abs();
    let places = decimal_places.min(10);

    let mut parts: Vec<String> = Vec::new();
    if t < 1.0 {
        let rounded_ms = round_to_places(t * 1000.0, 3 + places);
        if rounded_ms == 0.0 {
            return Some("0 s".to_owned());
        }
        if rounded_ms < 1000.0 {
            let ms_text = number(rounded_ms, places, format, !is_exact(rounded_ms));
            return Some(format!("{}{ms_text} ms", if negative { "-" } else { "" }));
        }
        t = rounded_ms / 1000.0;
    }

    let mut whole: [(Part, f64); 4] = [
        (Part::Week, 0.0),
        (Part::Day, 0.0),
        (Part::Hour, 0.0),
        (Part::Minute, 0.0),
    ];
    for component in [Part::Week, Part::Day, Part::Hour, Part::Minute] {
        let count = (t / component.seconds()).floor();
        if count > 0.0 {
            if let Some(slot) = whole.iter_mut().find(|(p, _)| *p == component) {
                slot.1 = count;
            }
            t -= count * component.seconds();
        }
    }
    let mut seconds_part = round_to_places(t, places);
    if (seconds_part - seconds_part.round()).abs() <= snap_tolerance {
        seconds_part = seconds_part.round();
    }
    let sub_second = seconds_part > 0.0 && seconds_part < 1.0;
    if seconds_part >= 60.0 {
        seconds_part -= 60.0;
        let mut minutes = whole
            .iter()
            .find(|(p, _)| *p == Part::Minute)
            .map_or(0.0, |v| v.1)
            + 1.0;
        let mut carry = false;
        if minutes >= 60.0 {
            minutes -= 60.0;
            carry = true;
        }
        if let Some(slot) = whole.iter_mut().find(|(p, _)| *p == Part::Minute) {
            slot.1 = minutes;
        }
        if carry {
            let mut hours = whole
                .iter()
                .find(|(p, _)| *p == Part::Hour)
                .map_or(0.0, |v| v.1)
                + 1.0;
            carry = false;
            if hours >= 24.0 {
                hours -= 24.0;
                carry = true;
            }
            if let Some(slot) = whole.iter_mut().find(|(p, _)| *p == Part::Hour) {
                slot.1 = hours;
            }
            if carry {
                let mut days = whole
                    .iter()
                    .find(|(p, _)| *p == Part::Day)
                    .map_or(0.0, |v| v.1)
                    + 1.0;
                carry = false;
                if days >= 7.0 {
                    days -= 7.0;
                    carry = true;
                }
                if let Some(slot) = whole.iter_mut().find(|(p, _)| *p == Part::Day) {
                    slot.1 = days;
                }
                if carry {
                    if let Some(slot) = whole.iter_mut().find(|(p, _)| *p == Part::Week) {
                        slot.1 += 1.0;
                    }
                }
            }
        }
    }

    for component in ORDER {
        if component == Part::Second {
            if seconds_part == 0.0 {
                continue;
            }
            if sub_second {
                let ms = round_to_places(seconds_part * 1000.0, 3 + places);
                parts.push(format!("{} ms", number(ms, places, format, !is_exact(ms))));
            } else if is_exact(seconds_part) {
                parts.push(format!("{} s", number(seconds_part, 0, format, false)));
            } else {
                let whole_seconds = seconds_part.floor();
                let residue_ms = (seconds_part - whole_seconds) * 1000.0;
                let snapped_ms = residue_ms.round();
                if (residue_ms - snapped_ms).abs() <= snap_tolerance * 1000.0
                    && snapped_ms > 0.0
                    && snapped_ms < 1000.0
                {
                    if whole_seconds > 0.0 {
                        parts.push(format!("{} s", number(whole_seconds, 0, format, false)));
                    }
                    parts.push(format!("{} ms", number(snapped_ms, 0, format, false)));
                } else {
                    parts.push(format!("{} s", number(seconds_part, places, format, true)));
                }
            }
            continue;
        }
        if let Some((_, count)) = whole.iter().find(|(p, _)| *p == component) {
            if *count > 0.0 {
                parts.push(format!(
                    "{} {}",
                    number(*count, 0, format, false),
                    component.label()
                ));
            }
        }
    }
    if parts.is_empty() {
        return Some("0 s".to_owned());
    }
    Some(format!(
        "{}{}",
        if negative { "-" } else { "" },
        parts.join(" ")
    ))
}
