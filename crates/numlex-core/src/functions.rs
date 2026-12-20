//! The one registry of built-in functions, and the rules for call syntax.

use crate::random::RandomContext;
use crate::statistics;
use std::f64::consts::PI;
use std::fmt;

/// Name, minimum and maximum argument count (`None` is variadic).
const TABLE: &[(&str, usize, Option<usize>)] = &[
    ("sqrt", 1, Some(1)),
    ("abs", 1, Some(1)),
    ("round", 1, Some(2)),
    ("min", 1, None),
    ("max", 1, None),
    ("sum", 1, None),
    ("average", 1, None),
    ("pow", 2, Some(2)),
    ("ln", 1, Some(1)),
    ("log", 1, Some(2)),
    ("log10", 1, Some(1)),
    ("sin", 1, Some(1)),
    ("cos", 1, Some(1)),
    ("tan", 1, Some(1)),
    ("asin", 1, Some(1)),
    ("acos", 1, Some(1)),
    ("atan", 1, Some(1)),
    ("radians", 1, Some(1)),
    ("degrees", 1, Some(1)),
    ("int", 1, Some(1)),
    ("bin", 1, Some(1)),
    ("oct", 1, Some(1)),
    ("hex", 1, Some(1)),
    ("count", 1, None),
    ("median", 1, None),
    ("stdev", 2, None),
    ("rand", 2, Some(2)),
];

/// Argument bounds of a built-in, case-insensitively.
pub fn arity(name: &str) -> Option<(usize, Option<usize>)> {
    let key = name.to_lowercase();
    TABLE.iter().find(|row| row.0 == key).map(|row| (row.1, row.2))
}

pub fn is_known(name: &str) -> bool {
    arity(name).is_some()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FunctionError {
    Arity { name: String, got: usize, min: usize, max: Option<usize> },
    Domain { name: String, detail: &'static str },
    NonFinite { name: String },
}

impl fmt::Display for FunctionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Arity { name, got, min, max } => match max {
                Some(max) if max == min => {
                    write!(f, "{name} expects exactly {min} argument (got {got})")
                }
                Some(max) => write!(f, "{name} expects {min}...{max} arguments (got {got})"),
                None => write!(f, "{name} expects at least {min} arguments (got {got})"),
            },
            Self::Domain { name, detail } => write!(f, "{name}: {detail}"),
            Self::NonFinite { name } => write!(f, "{name}: result is not finite"),
        }
    }
}

impl std::error::Error for FunctionError {}

/// Evaluates a built-in on finite arguments. The result is always finite.
pub fn evaluate(
    name: &str,
    args: &[f64],
    random: Option<&RandomContext>,
) -> Result<f64, FunctionError> {
    let key = name.to_lowercase();
    let domain = |detail| FunctionError::Domain { name: key.clone(), detail };
    let non_finite = || FunctionError::NonFinite { name: key.clone() };
    let require = |ok: bool, detail| if ok { Ok(()) } else { Err(domain(detail)) };

    let (min, max) = arity(&key).ok_or_else(|| domain("unknown function"))?;
    if args.len() < min || max.is_some_and(|max| args.len() > max) {
        return Err(FunctionError::Arity { name: key, got: args.len(), min, max });
    }
    if args.iter().any(|a| !a.is_finite()) {
        return Err(non_finite());
    }

    let x = args[0];
    let value = match key.as_str() {
        "count" => args.len() as f64,
        "median" => statistics::median(args).ok_or_else(non_finite)?,
        "stdev" => statistics::stdev(args).ok_or_else(non_finite)?,
        "average" => statistics::average(args).ok_or_else(non_finite)?,
        "rand" => {
            let random = random.ok_or_else(|| domain("no random context"))?;
            let (low, high) = statistics::rand_bounds(x, args[1])
                .ok_or_else(|| domain("bounds must be integers in ±2^53 with low <= high"))?;
            random.next_sample(low, high) as f64
        }
        "sqrt" => {
            require(x >= 0.0, "argument must be >= 0")?;
            x.sqrt()
        }
        "abs" => x.abs(),
        "round" => {
            let digits = args.get(1).copied().unwrap_or(0.0);
            require(
                digits.fract() == 0.0 && digits.abs() <= 15.0,
                "digits must be an integer in -15...15",
            )?;
            let scale = 10f64.powf(digits);
            let shifted = x * scale;
            if !shifted.is_finite() {
                return Err(non_finite());
            }
            // `f64::round` breaks ties away from zero.
            shifted.round() / scale
        }
        "min" => args.iter().copied().fold(x, f64::min),
        "max" => args.iter().copied().fold(x, f64::max),
        "sum" => args.iter().sum(),
        "pow" => x.powf(args[1]),
        "ln" => {
            require(x > 0.0, "argument must be > 0")?;
            x.ln()
        }
        "log" | "log10" => {
            require(x > 0.0, "argument must be > 0")?;
            match args.get(1) {
                None => x.log10(),
                Some(&base) => {
                    require(base > 0.0 && base != 1.0, "base must be > 0 and != 1")?;
                    x.ln() / base.ln()
                }
            }
        }
        "sin" => x.sin(),
        "cos" => x.cos(),
        "tan" => x.tan(),
        "asin" | "acos" => {
            require((-1.0..=1.0).contains(&x), "argument must be in -1...1")?;
            if key == "asin" { x.asin() } else { x.acos() }
        }
        "atan" => x.atan(),
        "radians" => x * PI / 180.0,
        "degrees" => x * 180.0 / PI,
        "int" | "bin" | "oct" | "hex" => {
            let limit = 9_223_372_036_854_775_808.0;
            require(x == x.round() && x > -limit && x < limit, "argument must be an exact integer")?;
            x
        }
        _ => return Err(domain("unknown function")),
    };
    if value.is_finite() { Ok(value) } else { Err(non_finite()) }
}

/// How many function calls are open at each character, and whether the line
/// has a call head (an identifier followed by `(`) at all.
pub struct CallContext {
    pub depth: Vec<usize>,
    pub has_head: bool,
}

pub fn call_context(chars: &[char]) -> CallContext {
    let mut stack: Vec<bool> = Vec::new();
    let mut open = 0;
    let mut has_head = false;
    let mut depth = Vec::with_capacity(chars.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == '(' {
            let head = is_call_head(chars, i);
            stack.push(head);
            open += usize::from(head);
            has_head |= head;
        } else if c == ')' {
            open -= usize::from(stack.pop().unwrap_or(false));
        }
        depth.push(open);
    }
    CallContext { depth, has_head }
}

pub fn has_call_head(s: &str) -> bool {
    s.contains('(') && call_context(&s.chars().collect::<Vec<_>>()).has_head
}

/// `a1(3)` is a call, `2(3)` is a group.
fn is_call_head(chars: &[char], paren: usize) -> bool {
    let before = &chars[..paren];
    let end = before.iter().rposition(|c| !matches!(c, ' ' | '\t')).map_or(0, |i| i + 1);
    before[..end]
        .iter()
        .rev()
        .take_while(|c| is_ident_char(**c))
        .any(|c| c.is_alphabetic() || *c == '_')
}

pub fn is_ident_char(c: char) -> bool {
    c.is_alphabetic() || c.is_numeric() || c == '_'
}

/// Inside a call, a comma groups thousands only between an integer part and
/// exactly three digits: `sum(1,234)` has one argument, `sum(1, 234)` two.
pub fn is_grouping_comma(chars: &[char], i: usize) -> bool {
    let left = chars[..i].iter().rev().take_while(|c| c.is_ascii_digit()).count();
    if left == 0 {
        return false;
    }
    if let Some(&before) = (i - left).checked_sub(1).and_then(|k| chars.get(k)) {
        if before == '.' || is_ident_char(before) {
            return false;
        }
    }
    chars[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count() == 3
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(name: &str, args: &[f64]) -> Result<f64, String> {
        evaluate(name, args, None).map_err(|e| e.to_string())
    }

    #[test]
    fn evaluates_builtins() {
        assert_eq!(eval("SQRT", &[9.0]), Ok(3.0));
        assert_eq!(eval("round", &[2.5]), Ok(3.0));
        assert_eq!(eval("round", &[-2.5]), Ok(-3.0));
        assert_eq!(eval("round", &[1234.0, -2.0]), Ok(1200.0));
        assert_eq!(eval("log", &[8.0, 2.0]), Ok(3.0));
        assert_eq!(eval("average", &[1e308, 1e308]), Ok(1e308));
        assert_eq!(eval("hex", &[255.0]), Ok(255.0));
    }

    #[test]
    fn reports_stable_errors() {
        assert_eq!(eval("sqrt", &[-1.0]), Err("sqrt: argument must be >= 0".into()));
        assert_eq!(eval("sqrt", &[1.0, 2.0]), Err("sqrt expects exactly 1 argument (got 2)".into()));
        assert_eq!(eval("stdev", &[1.0]), Err("stdev expects at least 2 arguments (got 1)".into()));
        assert_eq!(eval("round", &[1.0, 2.0, 3.0]), Err("round expects 1...2 arguments (got 3)".into()));
        assert_eq!(eval("pow", &[10.0, 400.0]), Err("pow: result is not finite".into()));
        assert_eq!(eval("rand", &[1.0, 6.0]), Err("rand: no random context".into()));
        assert_eq!(eval("int", &[1.5]), Err("int: argument must be an exact integer".into()));
    }

    #[test]
    fn tells_calls_from_groups() {
        assert!(has_call_head("sum (1, 2)"));
        assert!(has_call_head("a1(3)"));
        assert!(!has_call_head("2(3)"));
        assert!(!has_call_head("(1 + 2)"));
        let chars: Vec<char> = "f((1),2)+3".chars().collect();
        assert_eq!(call_context(&chars).depth, [0, 1, 1, 1, 1, 1, 1, 0, 0, 0]);
    }

    #[test]
    fn tells_grouping_commas_from_separators() {
        let grouping = |s: &str| {
            let chars: Vec<char> = s.chars().collect();
            is_grouping_comma(&chars, chars.iter().position(|c| *c == ',').unwrap())
        };
        assert!(grouping("sum(1,234)"));
        assert!(!grouping("sum(1, 234)"));
        assert!(!grouping("sum(1,2345)"));
        assert!(!grouping("sum(1.5,234)"));
        assert!(!grouping("sum(a1,234)"));
    }
}
