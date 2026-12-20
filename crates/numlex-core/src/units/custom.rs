//! Custom units: the rows edited in Settings, turned into a `UnitContext`.
//! A row that cannot be used is reported and left out.

use super::catalog::{self, normalize, positive};
use super::{CustomUnit, Dims, Family, Unit, UnitContext, UnitKind};
use crate::text::{is_number, trim};
use std::collections::{HashMap, HashSet};

pub const MAX_ROWS: usize = 100;
const MAX_ROUNDS: usize = 100;
const MAX_NAME_LENGTH: usize = 40;

#[derive(Debug, Clone, PartialEq)]
pub struct CustomUnitRow {
    pub id: String,
    pub name: String,
    /// `new unit`, or a number and a unit: `12 apple`.
    pub definition: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomUnitStatus {
    Active,
    Empty,
    Incomplete,
    InvalidName,
    Duplicate,
    BuiltInCollision,
    ConstantCollision,
    InvalidDefinition,
    UnknownDependency,
    Cycle,
    NonFinite,
    ExceedsLimit,
}

#[derive(Debug, Clone, PartialEq)]
enum Definition {
    New,
    Linear { factor: f64, unit: String },
}

/// One status per row, in order, and the units that can be used.
pub fn resolve(
    rows: &[CustomUnitRow],
    constant_names: &[&str],
) -> (Vec<(CustomUnitStatus, Option<Unit>)>, UnitContext) {
    let constants: HashSet<_> = constant_names.iter().map(|n| normalize(n).into_owned()).collect();
    let used = &rows[..rows.len().min(MAX_ROWS)];
    let names: Vec<String> = used.iter().map(|r| name_key(&r.name)).collect();

    let mut status: Vec<Option<CustomUnitStatus>> = Vec::new();
    let mut definitions = Vec::new();
    for (row, name) in used.iter().zip(&names) {
        let duplicate = names.iter().filter(|n| *n == name).count() > 1;
        let mut problem = check(row, name, duplicate, constants.contains(name));
        let definition = parse_definition(&row.definition);
        if problem.is_none() && definition.is_none() {
            problem = Some(CustomUnitStatus::InvalidDefinition);
        }
        status.push(problem);
        definitions.push(definition);
    }

    let mut active: Vec<Option<CustomUnit>> = vec![None; used.len()];
    let mut pending: Vec<usize> = (0..used.len()).filter(|&i| status[i].is_none()).collect();
    let mut axes = 0;
    // Units may build on each other in any order.
    for _ in 0..MAX_ROUNDS {
        if pending.is_empty() {
            break;
        }
        let context = UnitContext::new(active.iter().flatten().cloned().collect());
        let mut next = Vec::new();
        let mut progress = false;
        for &i in &pending {
            let label = trim(&used[i].name).to_owned();
            let unit = match definitions[i].as_ref() {
                Some(Definition::New) => {
                    axes += 1;
                    let unit = Unit::linear(Dims::ZERO, 1.0, Family::None, label);
                    Unit { axis: Some(axes - 1), ..unit }
                }
                Some(Definition::Linear { factor, unit }) => {
                    let Some(Unit { kind: UnitKind::Factor(dims, base), family, .. }) =
                        context.resolve_expression(unit)
                    else {
                        next.push(i);
                        continue;
                    };
                    let Some(factor) = positive(factor * base) else {
                        status[i] = Some(CustomUnitStatus::NonFinite);
                        progress = true;
                        continue;
                    };
                    Unit::linear(dims, factor, family, label)
                }
                None => continue,
            };
            progress = true;
            active[i] = Some(CustomUnit {
                id: used[i].id.clone(),
                name: unit.label.clone(),
                definition: trim(&used[i].definition).to_owned(),
                aliases: aliases(&unit.label),
                unit,
            });
        }
        pending = next;
        if !progress {
            let problem = unresolved(&names, &definitions, &active);
            for i in pending.drain(..) {
                status[i] = Some(problem);
            }
        }
    }
    for i in pending {
        status[i] = Some(CustomUnitStatus::ExceedsLimit);
    }

    let mut report: Vec<_> = status
        .into_iter()
        .zip(&active)
        .map(|(status, unit)| {
            (status.unwrap_or(CustomUnitStatus::Active), unit.as_ref().map(|u| u.unit.clone()))
        })
        .collect();
    report.resize(rows.len(), (CustomUnitStatus::ExceedsLimit, None));
    (report, UnitContext::new(active.into_iter().flatten().collect()))
}

fn check(row: &CustomUnitRow, name: &str, duplicate: bool, constant: bool) -> Option<CustomUnitStatus> {
    use CustomUnitStatus::*;
    match (trim(&row.name).is_empty(), trim(&row.definition).is_empty()) {
        (true, true) => return Some(Empty),
        (false, false) => {}
        _ => return Some(Incomplete),
    }
    let letters = |c: char| c.is_alphabetic() || crate::text::is_mark(c) || matches!(c, ' ' | '-' | '’');
    if name.chars().count() > MAX_NAME_LENGTH || !name.chars().all(letters) {
        Some(InvalidName)
    } else if duplicate {
        Some(Duplicate)
    } else if is_built_in(name) {
        Some(BuiltInCollision)
    } else if constant {
        Some(ConstantCollision)
    } else {
        None
    }
}

/// Custom names ignore case.
pub fn name_key(name: &str) -> String {
    normalize(&trim(name).to_lowercase()).into_owned()
}

fn known(name: &str) -> bool {
    catalog::resolve_token(name).is_some() || catalog::resolve_label(name).is_some()
}

fn is_built_in(name: &str) -> bool {
    known(name) || name.strip_suffix('s').is_some_and(|n| n.chars().nth(1).is_some() && known(n))
}

fn aliases(name: &str) -> Vec<String> {
    let singular = normalize(&name.to_lowercase()).into_owned();
    let plural = format!("{singular}s");
    let mut aliases = vec![singular];
    if !known(&plural) {
        aliases.push(plural);
    }
    aliases
}

fn parse_definition(source: &str) -> Option<Definition> {
    let source = trim(source);
    if source.to_lowercase() == "new unit" {
        return Some(Definition::New);
    }
    let (number, unit) = source.split_once(' ')?;
    let separators = number.chars().filter(|c| matches!(c, '.' | ',')).count();
    let digits = number.chars().filter(|c| is_number(*c)).count();
    let mixed = number.contains('.') && number.contains(',');
    if digits == 0 || separators > 2 || digits + separators != number.chars().count() || mixed {
        return None;
    }
    let factor = positive(number.replace(',', "").parse().ok()?)?;
    let unit = trim(unit).to_owned();
    (!unit.is_empty()).then_some(Definition::Linear { factor, unit })
}

/// Why the rest cannot be resolved: units defined through each other, or a
/// unit that does not exist.
fn unresolved(
    names: &[String],
    definitions: &[Option<Definition>],
    active: &[Option<CustomUnit>],
) -> CustomUnitStatus {
    let active: HashSet<&String> = active.iter().flatten().flat_map(|u| &u.aliases).collect();
    let mut needs: HashMap<&str, Vec<String>> = HashMap::new();
    for (name, definition) in names.iter().zip(definitions) {
        let Some(Definition::Linear { unit, .. }) = definition else { continue };
        let words = unit.to_lowercase();
        let words = words.split([' ', '/', '*', '^']).map(|w| normalize(w).into_owned());
        let missing: Vec<_> = words.filter(|w| names.contains(w) && !active.contains(w)).collect();
        if !name.is_empty() && !missing.is_empty() {
            needs.insert(name, missing);
        }
    }
    let in_cycle = |start: &str| {
        let mut stack = needs[start].clone();
        let mut seen = HashSet::new();
        while let Some(name) = stack.pop() {
            if name == start {
                return true;
            }
            if let Some(more) = needs.get(name.as_str()).filter(|_| seen.insert(name.clone())) {
                stack.extend(more.iter().cloned());
            }
        }
        false
    };
    if needs.keys().any(|name| in_cycle(name)) {
        CustomUnitStatus::Cycle
    } else {
        CustomUnitStatus::UnknownDependency
    }
}
