//! Character classes shared by the lanes.

/// Spaces and tabs, but not line breaks.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

pub fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// Combining marks, which belong to the letter before them.
pub fn is_mark(c: char) -> bool {
    unicode_normalization::char::is_combining_mark(c)
}
