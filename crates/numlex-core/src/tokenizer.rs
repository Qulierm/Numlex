//! Splits a normalized expression into tokens.

use crate::text::is_number;
use crate::format::shortest;
use crate::region::NumberFormat;
use std::fmt;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Number(f64),
    Identifier(String),
    /// `×` and `÷` arrive here as `*` and `/`.
    Op(&'static str),
    Open,
    Close,
    Comma,
}

/// The spelling error messages use, kept identical to the Swift app.
impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Token::Number(v) => write!(f, "number({})", shortest(*v)),
            Token::Identifier(s) => write!(f, "identifier(\"{s}\")"),
            Token::Op(s) => write!(f, "op(\"{s}\")"),
            Token::Open => f.write_str("paren(\"(\")"),
            Token::Close => f.write_str("paren(\")\")"),
            Token::Comma => f.write_str("comma"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenizeError {
    InvalidNumber(String),
    /// One visible character: a flag or an emoji is never cut in half.
    UnexpectedCharacter(String),
}

impl fmt::Display for TokenizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidNumber(s) => write!(f, "Invalid number '{s}'"),
            Self::UnexpectedCharacter(c) => write!(f, "Unexpected character '{c}'"),
        }
    }
}

impl std::error::Error for TokenizeError {}

const OPERATORS: &[&str] = &[
    // Two characters first, so `<=` never reads as `<` and `=`.
    "<=", ">=", "==", "!=", "&&", "||", "+", "-", "*", "/", "^", "%", "<", ">", "=", "!",
];

pub fn tokenize(expr: &str, format: &NumberFormat) -> Result<Vec<Token>, TokenizeError> {
    let chars: Vec<char> = expr.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let single = match c {
            _ if c.is_whitespace() => {
                i += 1;
                continue;
            }
            '(' => Some(Token::Open),
            ')' => Some(Token::Close),
            '×' => Some(Token::Op("*")),
            '÷' => Some(Token::Op("/")),
            ',' => Some(Token::Comma),
            ';' if format.decimal_comma() => Some(Token::Comma),
            _ => None,
        };
        if let Some(token) = single {
            tokens.push(token);
            i += 1;
        } else if let Some(op) = operator_at(&chars[i..]) {
            tokens.push(Token::Op(op));
            i += op.len();
        } else if is_number(c) || c == '.' {
            let (value, end) = scan_number(&chars, i)?;
            tokens.push(Token::Number(value));
            i = end;
        } else if c.is_alphabetic() || c == '_' {
            let len = chars[i..].iter().take_while(|c| is_word(**c)).count();
            tokens.push(Token::Identifier(chars[i..i + len].iter().collect()));
            i += len;
        } else {
            let rest: String = chars[i..].iter().collect();
            let visible = rest.graphemes(true).next().unwrap_or_default();
            return Err(TokenizeError::UnexpectedCharacter(visible.to_owned()));
        }
    }
    Ok(tokens)
}

/// Combining marks stay with the letter they modify.
fn is_word(c: char) -> bool {
    crate::functions::is_ident_char(c) || ('\u{300}'..='\u{36f}').contains(&c)
}

fn operator_at(rest: &[char]) -> Option<&'static str> {
    OPERATORS
        .iter()
        .find(|op| op.chars().enumerate().all(|(k, c)| rest.get(k) == Some(&c)))
        .copied()
}

fn scan_number(chars: &[char], start: usize) -> Result<(f64, usize), TokenizeError> {
    let len = chars[start..].iter().take_while(|c| is_number(**c) || **c == '.').count();
    let mut end = start + len;
    let mut text: String = chars[start..end].iter().collect();
    if text.matches('.').count() > 1 || text == "." {
        return Err(TokenizeError::InvalidNumber(text));
    }
    if let Some(exponent_end) = exponent_end(chars, end) {
        text.extend(chars[end..exponent_end].iter().map(char::to_ascii_lowercase));
        end = exponent_end;
    }
    match text.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok((v, end)),
        _ => Err(TokenizeError::InvalidNumber(text)),
    }
}

/// `e`, an optional sign and digits, ending at a word boundary: `1e3` is a
/// number, `1e3x` and `2e` are not.
pub fn exponent_end(chars: &[char], start: usize) -> Option<usize> {
    if !matches!(chars.get(start), Some('e' | 'E')) {
        return None;
    }
    let digits = start + 1 + usize::from(matches!(chars.get(start + 1), Some('+' | '-')));
    let end = digits + chars.get(digits..)?.iter().take_while(|c| c.is_ascii_digit()).count();
    let continues = chars.get(end).is_some_and(|c| is_word(*c) || *c == '.');
    (end > digits && !continues).then_some(end)
}
