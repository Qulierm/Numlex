//! The Numlex engine, ported from the Swift `NumlexCore` 5.0.1.
//!
//! The crate knows nothing about windows or web views: the desktop shell
//! depends on it, never the other way round.

pub mod format;
pub mod functions;
pub mod normalize;
pub mod number;
pub mod parser;
pub mod random;
pub mod region;
pub mod statistics;
pub mod tokenizer;
