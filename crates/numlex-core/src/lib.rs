//! The Numlex engine, ported from the Swift `NumlexCore` 5.0.1.
//!
//! The crate knows nothing about windows or web views: the desktop shell
//! depends on it, never the other way round.

pub mod aggregate;
pub mod answer;
pub mod budget;
pub mod constants;
pub mod convert;
pub mod currency;
pub mod dates;
pub mod display;
pub mod duration;
pub mod duration_display;
pub mod financial;
pub mod format;
pub mod functions;
pub mod geo;
pub mod highlight;
pub mod integer;
pub mod line;
pub mod logic;
pub mod math_phrases;
pub mod mixed;
pub mod money;
pub mod names;
pub mod normalize;
pub mod number;
pub mod parser;
pub mod paste;
pub mod pattern;
pub mod percent;
pub mod phrases;
pub mod presentation;
pub mod random;
pub mod rates;
pub mod reference;
pub mod region;
pub mod sheet;
pub mod statistics;
pub mod temporal;
pub mod text;
pub mod tokenizer;
pub mod typing;
pub mod units;
pub mod weather;

/// Stands in the text for a link to another line's answer.
pub const REFERENCE: char = '\u{fffc}';
