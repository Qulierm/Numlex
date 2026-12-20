//! The video timecode / frame-count lane.

use crate::answer::Answer;
use crate::number::NumericKind;
use crate::temporal::context::swift_int;
use crate::temporal::duration_literal::parse_chain;
use crate::text::{is_number, trim};

const MAX_FPS: i64 = 1000;
const MAX_EXACT: f64 = 9.007_199_254_740_992e15;

#[derive(Debug, Clone, Copy)]
enum RawOperand {
    Code { h: i64, m: i64, s: i64, f: i64 },
    Frames(i64),
    Duration(f64),
}

#[derive(Debug, Clone, Copy)]
enum Operand {
    Timecode(i64),
    Frames(i64),
    Duration(f64),
}

type Outcome = Result<Answer, &'static str>;

pub fn try_line(line: &str) -> Option<Answer> {
    let trimmed = trim(line);
    if trimmed.is_empty() || trimmed.chars().count() > 160 {
        return None;
    }
    let lower = trimmed.to_lowercase();
    if !(lower.contains("fps")
        || lower.contains("frame")
        || (lower.contains(':') && has_timecode_code(trimmed)))
    {
        return None;
    }
    let (text, rates, malformed) = extract_rates(trimmed);
    if malformed {
        return Some(Answer::error("Invalid frame rate"));
    }
    let body = trim(&text);
    if body.is_empty() {
        return None;
    }
    let shaped = has_operand(body)
        || (!rates.is_empty()
            && (body.starts_with('×')
                || body.starts_with('*')
                || body.starts_with('/')
                || body.starts_with('÷')
                || lower.ends_with("fps")));
    if !shaped && rates.is_empty() {
        return None;
    }
    if rates.is_empty() {
        return Some(Answer::error("Missing frame rate"));
    }
    let first = rates[0];
    if rates.iter().any(|&rate| rate != first) {
        return Some(Answer::error("Conflicting frame rates"));
    }
    if !(1..=MAX_FPS as i32).contains(&first) {
        return Some(Answer::error("Invalid frame rate"));
    }
    Some(match parse_body(body, first) {
        Ok(answer) => answer,
        Err(message) => Answer::error(message),
    })
}

fn has_timecode_code(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(|c| is_number(*c));
    let mut i = 0;
    while i < chars.len() {
        if !digit(i) {
            i += 1;
            continue;
        }
        // Try digit+ : digit+ : digit+ : digit+
        let field = |mut p: usize| -> Option<usize> {
            let start = p;
            while digit(p) {
                p += 1;
            }
            (p > start).then_some(p)
        };
        let mut p = field(i).unwrap_or(i);
        let mut ok = p > i;
        for _ in 0..3 {
            if !ok || chars.get(p) != Some(&':') {
                ok = false;
                break;
            }
            p += 1;
            let Some(next) = field(p) else {
                ok = false;
                break;
            };
            if next == p {
                ok = false;
                break;
            }
            p = next;
        }
        if ok {
            return true;
        }
        i += 1;
    }
    false
}

fn find_word(chars: &[char], word: &str, from: usize) -> Option<usize> {
    let w: Vec<char> = word.chars().map(|c| c.to_ascii_lowercase()).collect();
    if w.is_empty() || chars.len() < w.len() {
        return None;
    }
    let mut i = from;
    while i + w.len() <= chars.len() {
        let matches = w.iter().enumerate().all(|(k, c)| {
            chars[i + k].to_lowercase().eq(std::iter::once(*c))
        });
        if matches {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn extract_rates(raw: &str) -> (String, Vec<i32>, bool) {
    let mut out: Vec<char> = raw.chars().collect();
    let mut rates: Vec<i32> = Vec::new();
    let mut malformed = false;
    let mut search_start = 0usize;
    loop {
        let Some(idx) = find_word(&out, "fps", search_start) else { break };
        if idx + 3 < out.len() && out[idx + 3].is_alphabetic() {
            search_start = idx + 3;
            continue;
        }
        let mut d_end = idx;
        while d_end > 0 && out[d_end - 1] == ' ' {
            d_end -= 1;
        }
        let mut d_start = d_end;
        while d_start > 0 && is_number(out[d_start - 1]) {
            d_start -= 1;
        }
        if d_start >= d_end {
            let end = (idx + 3).min(out.len());
            out.drain(idx..end);
            search_start = idx;
            continue;
        }
        let number_text: String = out[d_start..d_end].iter().collect();
        let mut token_start = d_start;
        if d_start > 0 && out[d_start - 1] == '.' {
            malformed = true;
            let mut k = d_start - 1;
            while k > 0 && is_number(out[k - 1]) {
                k -= 1;
            }
            token_start = k;
        } else if let Some(value) = swift_int(&number_text).filter(|v| (1..=MAX_FPS).contains(v)) {
            rates.push(value as i32);
        } else {
            malformed = true;
        }
        let mut start = token_start;
        let mut p = token_start;
        while p > 0 && out[p - 1] == ' ' {
            p -= 1;
        }
        if p > 0 && out[p - 1] == '@' {
            start = p - 1;
        } else if p >= 2
            && out[p - 1] == 't'
            && out[p - 2] == 'a'
            && (p - 2 == 0 || out[p - 3] == ' ')
        {
            start = p - 2;
        }
        let remove_end = (idx + 3).min(out.len());
        if start >= remove_end {
            break;
        }
        out.drain(start..remove_end);
        search_start = start;
    }
    (out.into_iter().collect(), rates, malformed)
}

fn has_operand(text: &str) -> bool {
    let tokens: Vec<&str> = text.split([' ', '\t']).filter(|t| !t.is_empty()).collect();
    for (i, token) in tokens.iter().enumerate() {
        let clean = token.trim_matches(['+', '-', '×', '*', '/', '÷', '−']);
        if clean != "frames" && clean != "frame" {
            continue;
        }
        if i > 0 && is_frame_number_token(tokens[i - 1]) {
            return true;
        }
    }
    has_timecode_code(text)
}

fn is_frame_number_token(token: &str) -> bool {
    let mut t = token.trim_matches(['+', '-']).to_owned();
    if t.to_lowercase().ends_with('k') {
        t.pop();
    }
    let t = t.replace(',', "");
    t.parse::<f64>().is_ok_and(f64::is_finite)
}

fn parse_code(text: &str) -> Option<RawOperand> {
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() != 4 {
        return None;
    }
    if !parts.iter().all(|p| !p.is_empty() && p.chars().all(is_number)) {
        return None;
    }
    let h = swift_int(parts[0])?;
    let m = swift_int(parts[1])?;
    let s = swift_int(parts[2])?;
    let f = swift_int(parts[3])?;
    if h < 0 || !(0..=59).contains(&m) || !(0..=59).contains(&s) || f < 0 {
        return None;
    }
    Some(RawOperand::Code { h, m, s, f })
}

fn parse_frames(text: &str) -> Option<i64> {
    let lower = text.to_lowercase();
    let mut number_part: String;
    if lower.ends_with(" frames") {
        number_part = text[..text.len() - 7].to_owned();
    } else if lower.ends_with(" frame") {
        number_part = text[..text.len() - 6].to_owned();
    } else {
        return None;
    }
    number_part = trim(&number_part).replace(',', "");
    let mut factor = 1.0;
    if number_part.to_lowercase().ends_with('k') {
        factor = 1000.0;
        let cut = number_part.len() - 1;
        if !number_part.is_char_boundary(cut) {
            return None;
        }
        number_part = trim(&number_part[..cut]).to_owned();
    }
    let value: f64 = number_part.parse().ok().filter(|v: &f64| v.is_finite() && *v >= 0.0)?;
    let scaled = value * factor;
    if !scaled.is_finite() || scaled > MAX_EXACT {
        return None;
    }
    let rounded = scaled.round();
    if (scaled - rounded).abs() >= 1e-9 {
        return None;
    }
    Some(rounded as i64)
}

fn parse_raw_operand(text: &str) -> Option<RawOperand> {
    let trimmed = trim(text);
    if trimmed.is_empty() {
        return None;
    }
    if let Some(code) = parse_code(trimmed) {
        return Some(code);
    }
    if let Some(frames) = parse_frames(trimmed) {
        return Some(RawOperand::Frames(frames));
    }
    if let Some((seconds, _glued)) = parse_chain(trimmed) {
        return Some(RawOperand::Duration(seconds));
    }
    None
}

fn split_binary(line: &str) -> Option<(String, String, char)> {
    let chars: Vec<char> = line.chars().collect();
    let mut i = chars.len() as isize - 1;
    while i >= 0 {
        let index = i as usize;
        let c = chars[index];
        if matches!(c, '+' | '-' | '×' | '*' | '÷' | '/') {
            let has_space = (index + 1 < chars.len() && chars[index + 1] == ' ')
                || (index > 0 && chars[index - 1] == ' ')
                || (index == 0 && index + 1 < chars.len() && chars[index + 1] == ' ');
            if has_space {
                let left: String = chars[..index].iter().collect();
                let right: String = chars[index + 1..].iter().collect();
                if trim(&left).is_empty() && trim(&right).is_empty() {
                    return None;
                }
                return Some((left, right, c));
            }
        }
        i -= 1;
    }
    None
}

fn code_frames(h: i64, m: i64, s: i64, f: i64, fps: i64) -> Option<i64> {
    if fps < 1 || h < 0 || m < 0 || s < 0 || f < 0 {
        return None;
    }
    let h_seconds = h.checked_mul(3600)?;
    let m_seconds = m.checked_mul(60)?;
    let seconds = h_seconds.checked_add(m_seconds)?.checked_add(s)?;
    let base = seconds.checked_mul(fps)?;
    let total = base.checked_add(f)?;
    (total >= 0).then_some(total)
}

fn frames_for_duration(seconds: f64, fps: i64) -> Option<i64> {
    if !seconds.is_finite() || seconds < 0.0 || fps < 1 {
        return None;
    }
    let scaled = (seconds * fps as f64).round();
    if !scaled.is_finite() || scaled < 0.0 || scaled > MAX_EXACT {
        return None;
    }
    Some(scaled as i64)
}

fn number_seconds(value: f64, unit: &str) -> Answer {
    Answer::Number {
        value,
        unit: Some(unit.into()),
        kind: NumericKind::TimecodeSeconds,
        fraction: None,
    }
}

fn convert(operand: Operand, target: Option<&str>, fps: i64) -> Outcome {
    match (operand, target) {
        (Operand::Timecode(frames), None) => {
            Ok(Answer::Timecode { frames, fps: fps as i32 })
        }
        (Operand::Timecode(frames), Some(t)) => match t {
            "frames" => Ok(Answer::FrameCount { frames }),
            "seconds" => Ok(number_seconds(frames as f64 / fps as f64, "s")),
            "minutes" => Ok(number_seconds(frames as f64 / fps as f64 / 60.0, "min")),
            "hours" => Ok(number_seconds(frames as f64 / fps as f64 / 3600.0, "h")),
            "timecode" => Ok(Answer::Timecode { frames, fps: fps as i32 }),
            _ => Err("Invalid timecode"),
        },
        (Operand::Frames(n), None) => Ok(Answer::FrameCount { frames: n }),
        (Operand::Frames(n), Some(t)) => match t {
            "frames" => Ok(Answer::FrameCount { frames: n }),
            "timecode" => Ok(Answer::Timecode { frames: n, fps: fps as i32 }),
            "seconds" => Ok(number_seconds(n as f64 / fps as f64, "s")),
            "minutes" => Ok(number_seconds(n as f64 / fps as f64 / 60.0, "min")),
            "hours" => Ok(number_seconds(n as f64 / fps as f64 / 3600.0, "h")),
            _ => Err("Invalid timecode"),
        },
        (Operand::Duration(seconds), None) => {
            if let Some(frames) = frames_for_duration(seconds, fps) {
                Ok(Answer::FrameCount { frames })
            } else {
                Err("Timecode overflow")
            }
        }
        (Operand::Duration(seconds), Some(t)) => match t {
            "frames" => {
                if let Some(frames) = frames_for_duration(seconds, fps) {
                    Ok(Answer::FrameCount { frames })
                } else {
                    Err("Timecode overflow")
                }
            }
            "seconds" => Ok(number_seconds(seconds, "s")),
            _ => Err("Invalid timecode"),
        },
    }
}

fn resolve(raw: Option<RawOperand>, fps: i64) -> Option<Operand> {
    match raw? {
        RawOperand::Code { h, m, s, f } => Some(Operand::Timecode(code_frames(h, m, s, f, fps)?)),
        RawOperand::Frames(n) => Some(Operand::Frames(n)),
        RawOperand::Duration(d) => Some(Operand::Duration(d)),
    }
}

fn apply_binary(op: char, left: Option<RawOperand>, right: Option<RawOperand>, fps: i64) -> Outcome {
    if left.is_none() || right.is_none() {
        let operand = left.or(right);
        let Some(resolved) = resolve(operand, fps) else {
            return Err("Invalid timecode");
        };
        return match (op, resolved) {
            ('×' | '*', Operand::Duration(seconds)) => match frames_for_duration(seconds, fps) {
                Some(frames) => Ok(Answer::FrameCount { frames }),
                None => Err("Timecode overflow"),
            },
            ('×' | '*', Operand::Frames(n)) => Ok(Answer::FrameCount { frames: n }),
            ('/' | '÷', Operand::Frames(n)) => {
                Ok(number_seconds(n as f64 / fps as f64, "s"))
            }
            _ => Err("Invalid timecode"),
        };
    }
    let Some(l) = resolve(left, fps) else { return Err("Invalid timecode") };
    let Some(r) = resolve(right, fps) else { return Err("Invalid timecode") };
    let frame_result = |frames: i64| -> Outcome {
        if frames < 0 {
            Err("Timecode cannot be negative")
        } else {
            Ok(Answer::Timecode { frames, fps: fps as i32 })
        }
    };
    let frame_count_result = |n: i64| -> Outcome {
        if n < 0 {
            Err("Timecode cannot be negative")
        } else {
            Ok(Answer::FrameCount { frames: n })
        }
    };
    match (l, r) {
        (Operand::Timecode(a), Operand::Timecode(b)) => {
            if op == '-' {
                let Some(v) = a.checked_sub(b) else { return Err("Timecode overflow") };
                frame_result(v)
            } else if op == '+' {
                let Some(v) = a.checked_add(b) else { return Err("Timecode overflow") };
                frame_result(v)
            } else {
                Err("Invalid timecode operation")
            }
        }
        (Operand::Timecode(a), Operand::Frames(b)) => {
            if op == '-' {
                let Some(v) = a.checked_sub(b) else { return Err("Timecode overflow") };
                frame_result(v)
            } else if op == '+' {
                let Some(v) = a.checked_add(b) else { return Err("Timecode overflow") };
                frame_result(v)
            } else {
                Err("Invalid timecode operation")
            }
        }
        (Operand::Frames(a), Operand::Timecode(b)) => {
            if op != '+' {
                return Err("Invalid timecode operation");
            }
            let Some(v) = a.checked_add(b) else { return Err("Timecode overflow") };
            frame_result(v)
        }
        (Operand::Frames(a), Operand::Frames(b)) => {
            if op == '-' {
                let Some(v) = a.checked_sub(b) else { return Err("Timecode overflow") };
                frame_count_result(v)
            } else if op == '+' {
                let Some(v) = a.checked_add(b) else { return Err("Timecode overflow") };
                frame_count_result(v)
            } else {
                Err("Invalid timecode operation")
            }
        }
        (Operand::Timecode(a), Operand::Duration(d)) => {
            let Some(df) = frames_for_duration(d, fps) else { return Err("Timecode overflow") };
            if op == '-' {
                let Some(v) = a.checked_sub(df) else { return Err("Timecode overflow") };
                frame_result(v)
            } else if op == '+' {
                let Some(v) = a.checked_add(df) else { return Err("Timecode overflow") };
                frame_result(v)
            } else {
                Err("Invalid timecode operation")
            }
        }
        (Operand::Duration(d), Operand::Timecode(a)) => {
            if op != '+' {
                return Err("Invalid timecode operation");
            }
            let Some(df) = frames_for_duration(d, fps) else { return Err("Timecode overflow") };
            let Some(v) = df.checked_add(a) else { return Err("Timecode overflow") };
            frame_result(v)
        }
        (Operand::Frames(a), Operand::Duration(d)) => {
            let Some(df) = frames_for_duration(d, fps) else { return Err("Timecode overflow") };
            if op == '-' {
                let Some(v) = a.checked_sub(df) else { return Err("Timecode overflow") };
                frame_count_result(v)
            } else if op == '+' {
                let Some(v) = a.checked_add(df) else { return Err("Timecode overflow") };
                frame_count_result(v)
            } else {
                Err("Invalid timecode operation")
            }
        }
        (Operand::Duration(d), Operand::Frames(a)) => {
            if op != '+' {
                return Err("Invalid timecode operation");
            }
            let Some(df) = frames_for_duration(d, fps) else { return Err("Timecode overflow") };
            let Some(v) = df.checked_add(a) else { return Err("Timecode overflow") };
            frame_count_result(v)
        }
        (Operand::Duration(_), Operand::Duration(_)) => Err("Invalid timecode operation"),
    }
}

fn parse_body(body: &str, fps: i32) -> Outcome {
    let mut text = trim(body).to_owned();
    let mut target: Option<String> = None;
    for suffix in [
        " in frames",
        " to frames",
        " in seconds",
        " to seconds",
        " in minutes",
        " to minutes",
        " in hours",
        " to hours",
        " in timecode",
        " to timecode",
    ] {
        if !text.to_lowercase().ends_with(suffix) {
            continue;
        }
        target = suffix.split(' ').last().map(str::to_owned);
        text = trim(&text[..text.len() - suffix.len()]).to_owned();
        break;
    }
    if text.is_empty() {
        return Err("Invalid timecode");
    }
    let fps64 = i64::from(fps);
    if let Some((left_text, right_text, op)) = split_binary(&text) {
        let left_text = trim(&left_text);
        let right_text = trim(&right_text);
        let left = if left_text.is_empty() { None } else { parse_raw_operand(left_text) };
        let right = if right_text.is_empty() { None } else { parse_raw_operand(right_text) };
        if (!left_text.is_empty() && left.is_none()) || (!right_text.is_empty() && right.is_none()) {
            return Err("Invalid timecode");
        }
        let outcome = apply_binary(op, left, right, fps64)?;
        return match outcome {
            Answer::Timecode { frames, .. } => convert(Operand::Timecode(frames), target.as_deref(), fps64),
            Answer::FrameCount { frames } => convert(Operand::Frames(frames), target.as_deref(), fps64),
            other => Ok(other),
        };
    }
    let Some(raw) = parse_raw_operand(&text) else {
        return Err("Invalid timecode");
    };
    match raw {
        RawOperand::Code { h, m, s, f } => {
            let Some(frames) = code_frames(h, m, s, f, fps64) else {
                return Err("Timecode overflow");
            };
            convert(Operand::Timecode(frames), target.as_deref(), fps64)
        }
        RawOperand::Frames(n) => {
            if target.is_some() {
                convert(Operand::Frames(n), target.as_deref(), fps64)
            } else {
                Ok(Answer::Timecode { frames: n, fps })
            }
        }
        RawOperand::Duration(_) => Err("Invalid timecode"),
    }
}
