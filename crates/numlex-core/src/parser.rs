//! Recursive-descent parser and the two evaluators that share its tree.
//!
//! The numeric entry stops at addition and refuses booleans; the typed entry
//! reads the whole chain (`if` < `or` < `and` < `not` < equality < ordering <
//! addition < multiplication < power < sign). Parsing is pure syntax, which
//! is what lets a percent mean "of the left side" in `200 + 10%` and a plain
//! ratio in `200 * 10%`.

use crate::format::round_result;
use crate::functions::{self, FunctionError};
use crate::normalize::normalize;
use crate::number::NumericKind;
use crate::random::RandomContext;
use crate::region::NumberFormat;
use crate::tokenizer::{tokenize, Token, TokenizeError};
use std::collections::HashMap;
use std::fmt;

/// Deeper nesting is refused rather than allowed to exhaust the stack. Swift
/// stops at the same depth.
const MAX_DEPTH: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    EmptyExpression,
    UnknownVariable(String),
    InvalidVariable(String),
    DivisionByZero,
    NonFiniteResult,
    MissingClosingParen,
    UnexpectedEnd,
    UnexpectedToken(String),
    UnknownFunction(String),
    FunctionArity { name: String, got: usize, min: usize, max: Option<usize> },
    FunctionEmptyArgs(String),
    FunctionTrailingComma,
    FunctionDoubleComma,
    FunctionMissingComma,
    Function(FunctionError),
    BooleanExpression,
    BooleanExpected(&'static str),
    ScalarExpected(String),
    MixedTypes(&'static str),
    MissingElse,
    TooDeep,
    Tokenize(TokenizeError),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyExpression => f.write_str("Empty expression"),
            Self::UnknownVariable(n) => write!(f, "Unknown variable '{n}'"),
            Self::InvalidVariable(n) => write!(f, "Invalid variable '{n}'"),
            Self::DivisionByZero => f.write_str("Division by zero"),
            Self::NonFiniteResult => f.write_str("Result is not finite"),
            Self::MissingClosingParen => f.write_str("Missing closing parenthesis"),
            Self::UnexpectedEnd => f.write_str("Unexpected end"),
            Self::UnexpectedToken(t) => write!(f, "Unexpected token '{t}'"),
            Self::UnknownFunction(n) => write!(f, "Unknown function '{n}'"),
            Self::FunctionArity { name, got, min, max } => match max {
                Some(max) if max == min => {
                    let noun = if *min == 1 { "argument" } else { "arguments" };
                    write!(f, "{name} expects exactly {min} {noun} (got {got})")
                }
                Some(max) => write!(f, "{name} expects {min} ... {max} arguments (got {got})"),
                None => write!(f, "{name} expects at least {min} arguments (got {got})"),
            },
            Self::FunctionEmptyArgs(n) => write!(f, "{n}() takes at least 1 argument"),
            Self::FunctionTrailingComma => f.write_str("Trailing comma in function arguments"),
            Self::FunctionDoubleComma => f.write_str("Unexpected comma in function arguments"),
            Self::FunctionMissingComma => {
                f.write_str("Missing comma between function arguments")
            }
            Self::Function(e) => e.fmt(f),
            Self::BooleanExpression => f.write_str("Boolean expression"),
            Self::BooleanExpected(op) => write!(f, "Boolean expected in '{op}'"),
            Self::ScalarExpected(op) => write!(f, "Scalar expected in '{op}'"),
            Self::MixedTypes(op) => write!(f, "Mixed types in '{op}'"),
            Self::MissingElse => f.write_str("Missing 'else' branch"),
            Self::TooDeep => f.write_str("Expression is nested too deeply"),
            Self::Tokenize(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ParseError {}

impl From<TokenizeError> for ParseError {
    fn from(e: TokenizeError) -> Self {
        Self::Tokenize(e)
    }
}

impl From<FunctionError> for ParseError {
    fn from(e: FunctionError) -> Self {
        Self::Function(e)
    }
}

/// A number with its meaning, or a real boolean. The two never mix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scalar {
    Number(f64, NumericKind),
    Bool(bool),
}

impl Scalar {
    pub fn plain(value: f64) -> Self {
        Scalar::Number(value, NumericKind::Plain)
    }
}

pub type Variables = HashMap<String, Scalar>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    /// `15% of 490`: multiplication for percent-like left sides only.
    Of,
    And,
    Or,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnaryOp {
    Neg,
    Percent,
    Multiplier,
    Not,
}

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Number(f64),
    Bool(bool),
    Variable(String),
    Unary(UnaryOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}

impl Expr {
    fn binary(op: BinaryOp, l: Expr, r: Expr) -> Expr {
        Expr::Binary(op, Box::new(l), Box::new(r))
    }

    fn unary(op: UnaryOp, e: Expr) -> Expr {
        Expr::Unary(op, Box::new(e))
    }

    /// A division tree of number literals: `2/3`, `2/3/4`, but not `2`.
    fn is_simple_rational(&self) -> bool {
        fn leaves(e: &Expr) -> bool {
            match e {
                Expr::Number(_) => true,
                Expr::Binary(BinaryOp::Div, l, r) => leaves(l) && leaves(r),
                _ => false,
            }
        }
        matches!(self, Expr::Binary(BinaryOp::Div, ..)) && leaves(self)
    }

    fn can_precede_of(&self) -> bool {
        matches!(
            self,
            Expr::Unary(UnaryOp::Percent | UnaryOp::Multiplier, _)
                | Expr::Binary(BinaryOp::Of, ..)
        ) || self.is_simple_rational()
    }
}

struct Parser<'a> {
    tokens: &'a [Token],
    vars: &'a Variables,
    pos: usize,
    depth: usize,
}

type Parsed = Result<Expr, ParseError>;

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn eat(&mut self, token: &Token) -> bool {
        let hit = self.peek() == Some(token);
        self.pos += usize::from(hit);
        hit
    }

    fn eat_op(&mut self, ops: &[(&str, BinaryOp)]) -> Option<BinaryOp> {
        let Some(Token::Op(op)) = self.peek() else { return None };
        let found = ops.iter().find(|(s, _)| s == op)?.1;
        self.pos += 1;
        Some(found)
    }

    /// A keyword yields to a variable or constant of the same name.
    fn eat_keyword(&mut self, keyword: &str) -> bool {
        let hit = matches!(self.peek(), Some(Token::Identifier(name))
            if name.to_lowercase() == keyword && !self.vars.contains_key(name));
        self.pos += usize::from(hit);
        hit
    }

    /// Runs a production that can contain itself.
    fn nested(&mut self, production: fn(&mut Self) -> Parsed) -> Parsed {
        if self.depth == MAX_DEPTH {
            return Err(ParseError::TooDeep);
        }
        self.depth += 1;
        let result = production(self);
        self.depth -= 1;
        result
    }

    fn conditional(&mut self) -> Parsed {
        if !self.eat_keyword("if") {
            return self.or();
        }
        let condition = self.or()?;
        if !self.eat_keyword("then") {
            return Err(ParseError::UnexpectedToken("then".into()));
        }
        let then = self.nested(Self::conditional)?;
        if !self.eat_keyword("else") {
            return Err(ParseError::MissingElse);
        }
        let otherwise = self.nested(Self::conditional)?;
        Ok(Expr::If(Box::new(condition), Box::new(then), Box::new(otherwise)))
    }

    fn or(&mut self) -> Parsed {
        let mut left = self.and()?;
        while self.eat(&Token::Op("||")) || self.eat_keyword("or") {
            left = Expr::binary(BinaryOp::Or, left, self.and()?);
        }
        Ok(left)
    }

    fn and(&mut self) -> Parsed {
        let mut left = self.not()?;
        while self.eat(&Token::Op("&&")) || self.eat_keyword("and") {
            left = Expr::binary(BinaryOp::And, left, self.not()?);
        }
        Ok(left)
    }

    fn not(&mut self) -> Parsed {
        if self.eat(&Token::Op("!")) || self.eat_keyword("not") {
            return Ok(Expr::unary(UnaryOp::Not, self.nested(Self::not)?));
        }
        self.equality()
    }

    fn left_chain(&mut self, operand: fn(&mut Self) -> Parsed, ops: &[(&str, BinaryOp)]) -> Parsed {
        let mut left = operand(self)?;
        while let Some(op) = self.eat_op(ops) {
            left = Expr::binary(op, left, operand(self)?);
        }
        Ok(left)
    }

    fn equality(&mut self) -> Parsed {
        self.left_chain(Self::relational, &[("==", BinaryOp::Eq), ("!=", BinaryOp::Ne)])
    }

    fn relational(&mut self) -> Parsed {
        use BinaryOp::{Ge, Gt, Le, Lt};
        self.left_chain(Self::additive, &[("<", Lt), ("<=", Le), (">", Gt), (">=", Ge)])
    }

    fn additive(&mut self) -> Parsed {
        self.left_chain(Self::term, &[("+", BinaryOp::Add), ("-", BinaryOp::Sub)])
    }

    fn term(&mut self) -> Parsed {
        let mut left = self.factor()?;
        loop {
            let op = if let Some(op) = self.eat_op(&[("*", BinaryOp::Mul), ("/", BinaryOp::Div)]) {
                op
            } else if left.can_precede_of() && self.eat(&Token::Identifier("of".into())) {
                BinaryOp::Of
            } else {
                return Ok(left);
            };
            left = Expr::binary(op, left, self.factor()?);
        }
    }

    fn factor(&mut self) -> Parsed {
        let base = self.unary()?;
        if self.eat(&Token::Op("^")) {
            return Ok(Expr::binary(BinaryOp::Pow, base, self.nested(Self::factor)?));
        }
        Ok(base)
    }

    fn unary(&mut self) -> Parsed {
        if self.eat(&Token::Op("-")) {
            return Ok(Expr::unary(UnaryOp::Neg, self.nested(Self::unary)?));
        }
        if self.eat(&Token::Op("+")) {
            return self.nested(Self::unary);
        }
        self.primary()
    }

    fn primary(&mut self) -> Parsed {
        let token = self.peek().ok_or(ParseError::UnexpectedEnd)?;
        let mut node = if self.eat_keyword("true") {
            Expr::Bool(true)
        } else if self.eat_keyword("false") {
            Expr::Bool(false)
        } else {
            self.pos += 1;
            match token {
                Token::Number(v) => Expr::Number(*v),
                // A name before `(` is always a call, never a grouped operand.
                Token::Identifier(name) if self.peek() == Some(&Token::Open) => self.call(name)?,
                Token::Identifier(name) => Expr::Variable(name.clone()),
                Token::Open => {
                    let inner = self.nested(Self::conditional)?;
                    if !self.eat(&Token::Close) {
                        return Err(ParseError::MissingClosingParen);
                    }
                    inner
                }
                other => return Err(ParseError::UnexpectedToken(other.to_string())),
            }
        };
        while self.eat(&Token::Op("%")) {
            node = Expr::unary(UnaryOp::Percent, node);
        }
        if self.eat_keyword("x") {
            node = Expr::unary(UnaryOp::Multiplier, node);
        }
        Ok(node)
    }

    fn call(&mut self, name: &str) -> Parsed {
        let (min, max) =
            functions::arity(name).ok_or_else(|| ParseError::UnknownFunction(name.to_owned()))?;
        let name = name.to_lowercase();
        self.pos += 1;
        match self.peek() {
            Some(Token::Close) => return Err(ParseError::FunctionEmptyArgs(name)),
            Some(Token::Comma) => return Err(ParseError::FunctionDoubleComma),
            _ => {}
        }
        let mut args = Vec::new();
        loop {
            if self.peek().is_none() {
                return Err(ParseError::MissingClosingParen);
            }
            args.push(self.nested(Self::additive)?);
            if max.is_some_and(|max| args.len() > max) {
                return Err(ParseError::FunctionArity { name, got: args.len(), min, max });
            }
            if self.eat(&Token::Close) {
                break;
            }
            if !self.eat(&Token::Comma) {
                return Err(match self.peek() {
                    None => ParseError::MissingClosingParen,
                    Some(_) => ParseError::FunctionMissingComma,
                });
            }
            match self.peek() {
                Some(Token::Comma) => return Err(ParseError::FunctionDoubleComma),
                Some(Token::Close) => return Err(ParseError::FunctionTrailingComma),
                _ => {}
            }
        }
        if args.len() < min {
            return Err(ParseError::FunctionArity { name, got: args.len(), min, max });
        }
        Ok(Expr::Call(name, args))
    }
}

fn finite(value: f64) -> Result<f64, ParseError> {
    if value.is_finite() { Ok(value) } else { Err(ParseError::NonFiniteResult) }
}

/// `+` and `-` with percentages:
/// - percent on the left: ratios add up (`10% + 20%` = 30%);
/// - percent on the right only: a share of the left (`200 + 10%` = 220);
/// - otherwise plain arithmetic.
fn add(a: (f64, NumericKind), b: (f64, NumericKind), sign: f64) -> Result<Scalar, ParseError> {
    let (value, kind) = if a.1 == NumericKind::Percent {
        (a.0 + sign * b.0, NumericKind::Percent)
    } else if b.1 == NumericKind::Percent {
        (a.0 + sign * (a.0 * b.0), a.1)
    } else {
        (a.0 + sign * b.0, NumericKind::Plain)
    };
    Ok(Scalar::Number(finite(value)?, kind))
}

struct Evaluator<'a> {
    vars: &'a Variables,
    random: Option<&'a RandomContext>,
    /// Whether booleans are allowed at all.
    typed: bool,
}

impl Evaluator<'_> {
    fn eval(&self, node: &Expr) -> Result<Scalar, ParseError> {
        let plain = |v: f64| finite(v).map(Scalar::plain);
        match node {
            Expr::Number(v) => plain(*v),
            Expr::Variable(name) => match self.vars.get(name) {
                None => Err(ParseError::UnknownVariable(name.clone())),
                Some(Scalar::Number(v, _)) if !v.is_finite() => Err(if self.typed {
                    ParseError::InvalidVariable(name.clone())
                } else {
                    ParseError::BooleanExpression
                }),
                Some(Scalar::Bool(_)) if !self.typed => Err(ParseError::BooleanExpression),
                Some(value) => Ok(*value),
            },
            Expr::Call(name, args) => {
                let values = args
                    .iter()
                    .map(|arg| self.scalar(arg, name))
                    .collect::<Result<Vec<_>, _>>()?;
                plain(functions::evaluate(name, &values, self.random)?)
            }
            Expr::Unary(UnaryOp::Neg, e) => plain(-self.scalar(e, "-")?),
            Expr::Unary(UnaryOp::Percent, e) => {
                Ok(Scalar::Number(finite(self.scalar(e, "%")? / 100.0)?, NumericKind::Percent))
            }
            Expr::Unary(UnaryOp::Multiplier, e) => {
                Ok(Scalar::Number(self.scalar(e, "x")?, NumericKind::Multiplier))
            }
            Expr::Binary(op, l, r) => self.binary(*op, l, r),
            _ if !self.typed => Err(ParseError::BooleanExpression),
            Expr::Bool(b) => Ok(Scalar::Bool(*b)),
            Expr::Unary(UnaryOp::Not, e) => Ok(Scalar::Bool(!self.boolean(e, "not")?)),
            // Only the chosen branch runs, so the other cannot fail.
            Expr::If(condition, then, otherwise) => {
                self.eval(if self.boolean(condition, "if")? { then } else { otherwise })
            }
        }
    }

    fn binary(&self, op: BinaryOp, l: &Expr, r: &Expr) -> Result<Scalar, ParseError> {
        let plain = |v: f64| finite(v).map(Scalar::plain);
        match op {
            BinaryOp::Add | BinaryOp::Sub => {
                let (name, sign) = if op == BinaryOp::Add { ("+", 1.0) } else { ("-", -1.0) };
                match (self.eval(l)?, self.eval(r)?) {
                    (Scalar::Number(a, ka), Scalar::Number(b, kb)) => add((a, ka), (b, kb), sign),
                    _ => Err(ParseError::ScalarExpected(name.into())),
                }
            }
            BinaryOp::Mul => plain(self.scalar(l, "arithmetic")? * self.scalar(r, "arithmetic")?),
            BinaryOp::Of => plain(self.scalar(l, "of")? * self.scalar(r, "of")?),
            BinaryOp::Pow => plain(self.scalar(l, "^")?.powf(self.scalar(r, "^")?)),
            BinaryOp::Div => {
                let (a, b) = (self.scalar(l, "/")?, self.scalar(r, "/")?);
                if b == 0.0 {
                    return Err(ParseError::DivisionByZero);
                }
                plain(a / b)
            }
            _ if !self.typed => Err(ParseError::BooleanExpression),
            BinaryOp::And => Ok(Scalar::Bool(self.boolean(l, "and")? && self.boolean(r, "and")?)),
            BinaryOp::Or => Ok(Scalar::Bool(self.boolean(l, "or")? || self.boolean(r, "or")?)),
            BinaryOp::Eq => self.equal(l, r, "==").map(Scalar::Bool),
            BinaryOp::Ne => self.equal(l, r, "!=").map(|same| Scalar::Bool(!same)),
            BinaryOp::Lt => self.compare(l, r, "<", |a, b| a < b),
            BinaryOp::Le => self.compare(l, r, "<=", |a, b| a <= b),
            BinaryOp::Gt => self.compare(l, r, ">", |a, b| a > b),
            BinaryOp::Ge => self.compare(l, r, ">=", |a, b| a >= b),
        }
    }

    fn scalar(&self, node: &Expr, op: &str) -> Result<f64, ParseError> {
        match self.eval(node)? {
            Scalar::Number(v, _) => Ok(v),
            Scalar::Bool(_) => Err(ParseError::ScalarExpected(op.to_owned())),
        }
    }

    fn boolean(&self, node: &Expr, op: &'static str) -> Result<bool, ParseError> {
        match self.eval(node)? {
            Scalar::Bool(b) => Ok(b),
            Scalar::Number(..) => Err(ParseError::BooleanExpected(op)),
        }
    }

    /// Compares what the engine would answer: `0.1 + 0.2` is `0.3`.
    fn compare(
        &self,
        l: &Expr,
        r: &Expr,
        op: &str,
        test: fn(f64, f64) -> bool,
    ) -> Result<Scalar, ParseError> {
        let (a, b) = (self.scalar(l, op)?, self.scalar(r, op)?);
        Ok(Scalar::Bool(test(round_result(a), round_result(b))))
    }

    fn equal(&self, l: &Expr, r: &Expr, op: &'static str) -> Result<bool, ParseError> {
        match (self.eval(l)?, self.eval(r)?) {
            (Scalar::Number(a, _), Scalar::Number(b, _)) => Ok(round_result(a) == round_result(b)),
            (Scalar::Bool(a), Scalar::Bool(b)) => Ok(a == b),
            _ => Err(ParseError::MixedTypes(op)),
        }
    }
}

enum Grammar {
    Arithmetic,
    Full,
}

fn parse(
    expr: &str,
    vars: &Variables,
    format: &NumberFormat,
    grammar: Grammar,
) -> Parsed {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err(ParseError::EmptyExpression);
    }
    let tokens = tokenize(&normalize(trimmed, format), format)?;
    let mut parser = Parser { tokens: &tokens, vars, pos: 0, depth: 0 };
    let tree = match grammar {
        Grammar::Arithmetic => parser.additive()?,
        Grammar::Full => parser.conditional()?,
    };
    match parser.peek() {
        Some(token) => Err(ParseError::UnexpectedToken(token.to_string())),
        None => Ok(tree),
    }
}

/// The numeric entry: arithmetic only, a boolean anywhere is an error.
pub fn evaluate(
    expr: &str,
    vars: &Variables,
    format: &NumberFormat,
    random: Option<&RandomContext>,
) -> Result<(f64, NumericKind), ParseError> {
    let tree = parse(expr, vars, format, Grammar::Arithmetic)?;
    match (Evaluator { vars, random, typed: false }).eval(&tree)? {
        Scalar::Number(v, kind) => Ok((v, kind)),
        Scalar::Bool(_) => Err(ParseError::BooleanExpression),
    }
}

/// The typed entry: comparisons, logic and conditionals included.
pub fn evaluate_typed(
    expr: &str,
    vars: &Variables,
    format: &NumberFormat,
    random: Option<&RandomContext>,
) -> Result<Scalar, ParseError> {
    let tree = parse(expr, vars, format, Grammar::Full)?;
    Evaluator { vars, random, typed: true }.eval(&tree)
}

/// What an operand looks like to the percentage phrases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperandShape {
    Plain,
    Percent,
    Multiplier,
    Fraction,
}

pub fn evaluate_operand(
    expr: &str,
    vars: &Variables,
    format: &NumberFormat,
) -> Result<(f64, NumericKind, OperandShape), ParseError> {
    let tree = parse(expr, vars, format, Grammar::Arithmetic)?;
    match (Evaluator { vars, random: None, typed: false }).eval(&tree)? {
        Scalar::Number(v, kind) => Ok((v, kind, operand_shape(&tree, vars))),
        Scalar::Bool(_) => Err(ParseError::BooleanExpression),
    }
}

fn operand_shape(node: &Expr, vars: &Variables) -> OperandShape {
    match node {
        Expr::Unary(UnaryOp::Percent, _) => OperandShape::Percent,
        Expr::Unary(UnaryOp::Multiplier, _) => OperandShape::Multiplier,
        Expr::Binary(BinaryOp::Of, magnitude, _) => operand_shape(magnitude, vars),
        Expr::Variable(name) => match vars.get(name) {
            Some(Scalar::Number(_, NumericKind::Percent)) => OperandShape::Percent,
            Some(Scalar::Number(_, NumericKind::Multiplier)) => OperandShape::Multiplier,
            Some(Scalar::Number(_, NumericKind::Fraction)) => OperandShape::Fraction,
            _ => OperandShape::Plain,
        },
        _ if node.is_simple_rational() => OperandShape::Fraction,
        _ => OperandShape::Plain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_bottomless_nesting() {
        let deep = format!("{}1{}", "(".repeat(50_000), ")".repeat(50_000));
        let signs = format!("{}1", "-".repeat(50_000));
        for text in [deep, signs] {
            let result = evaluate(&text, &Variables::new(), &NumberFormat::legacy(), None);
            assert_eq!(result, Err(ParseError::TooDeep));
        }
    }
}
