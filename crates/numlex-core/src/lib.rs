//! The Numlex engine, ported from the Swift `NumlexCore` 5.0.1.
//!
//! The crate knows nothing about windows or web views: the desktop shell
//! depends on it, never the other way round.

pub mod answer;
pub mod convert;
pub mod currency;
pub mod format;
pub mod functions;
pub mod normalize;
pub mod number;
pub mod parser;
pub mod random;
pub mod rates;
pub mod region;
pub mod statistics;
pub mod text;
pub mod tokenizer;
pub mod units;
