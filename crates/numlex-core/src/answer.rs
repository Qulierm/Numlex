//! What a line evaluates to.

use crate::number::{NumericKind, Rational};

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Number { value: f64, unit: Option<String>, kind: NumericKind, fraction: Option<Rational> },
    Error(&'static str),
}

impl Answer {
    pub fn number(value: f64, unit: Option<String>) -> Answer {
        Answer::Number { value, unit, kind: NumericKind::Plain, fraction: None }
    }
}
