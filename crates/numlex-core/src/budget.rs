//! Which lines are worth evaluating at all.

/// Longer lines are prose or pasted data.
const MAX_LENGTH: usize = 4_096;
/// Brackets, stacked signs and powers all nest in the parsers.
const MAX_DEPTH: usize = 128;

pub fn accepts(line: &str) -> bool {
    if line.encode_utf16().count() > MAX_LENGTH {
        return false;
    }
    let (mut open, mut signs, mut powers) = (0usize, 0, 0);
    line.bytes().all(|b| {
        match b {
            b'+' | b'-' | b'!' => signs += 1,
            b' ' | b'\t' => {}
            _ => signs = 0,
        }
        match b {
            b'(' => open += 1,
            b')' => open = open.saturating_sub(1),
            b'^' => powers += 1,
            _ => {}
        }
        open + signs + powers <= MAX_DEPTH
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_long_and_deep_lines() {
        assert!(accepts(&"1".repeat(4_096)) && !accepts(&"1".repeat(4_097)));
        // An emoji is two UTF-16 units.
        assert!(!accepts(&"🙂".repeat(2_049)));
        assert!(accepts(&"(".repeat(128)) && !accepts(&"(".repeat(129)));
        assert!(!accepts(&"- ".repeat(129)) && accepts(&"1-".repeat(1_000)));
        assert!(!accepts(&"2^".repeat(129)) && accepts(&"()".repeat(1_000)));
    }
}
