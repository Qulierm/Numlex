//! The units one evaluation knows: the user's own on top of the catalog.

use super::catalog::{self, normalize};
use super::Unit;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub struct CustomUnit {
    pub id: String,
    pub name: String,
    pub definition: String,
    pub unit: Unit,
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UnitContext {
    units: Vec<CustomUnit>,
    aliases: Names,
    labels: Names,
}

/// Names to positions in `UnitContext::units`. Without regard to case a name
/// counts only when one unit owns it.
#[derive(Debug, Clone, Default)]
struct Names {
    exact: HashMap<String, usize>,
    folded: HashMap<String, Option<usize>>,
}

impl Names {
    fn add(&mut self, name: &str, unit: usize) {
        let name = normalize(name).into_owned();
        let owner = self.folded.entry(name.to_lowercase()).or_insert(Some(unit));
        if *owner != Some(unit) {
            *owner = None;
        }
        self.exact.entry(name).or_insert(unit);
    }

    fn get(&self, name: &str) -> Option<usize> {
        let exact = self.exact.get(name).copied();
        exact.or_else(|| self.folded.get(&name.to_lowercase()).copied().flatten())
    }
}

impl UnitContext {
    pub fn new(units: Vec<CustomUnit>) -> Self {
        let (mut aliases, mut labels) = (Names::default(), Names::default());
        for (i, custom) in units.iter().enumerate() {
            labels.add(&custom.unit.label, i);
            for alias in &custom.aliases {
                aliases.add(alias, i);
            }
        }
        UnitContext { units, aliases, labels }
    }

    pub fn custom_units(&self) -> &[CustomUnit] {
        &self.units
    }

    /// Words only custom units understand.
    pub fn custom_words(&self) -> HashSet<&str> {
        self.units.iter().flat_map(|u| &u.aliases).map(String::as_str).collect()
    }

    pub fn custom(&self, word: &str) -> Option<&Unit> {
        self.aliases.get(&normalize(word)).map(|i| &self.units[i].unit)
    }

    pub fn resolve_token(&self, raw: &str) -> Option<Unit> {
        self.custom(raw).cloned().or_else(|| catalog::resolve_token(raw))
    }

    pub fn resolve_label(&self, label: &str) -> Option<Unit> {
        match self.labels.get(&normalize(label)) {
            Some(i) => Some(self.units[i].unit.clone()),
            None => catalog::resolve_label(label),
        }
    }

    /// A custom unit is a single word here; it has no prefixes and takes no
    /// part in typed unit expressions.
    pub fn resolve_expression(&self, raw: &str) -> Option<Unit> {
        let text = normalize(raw);
        if text.chars().count() <= 24 && !text.contains([' ', '/', '*', '^', '(']) {
            let singular = || {
                let word = text.strip_suffix('s').filter(|w| w.chars().nth(1).is_some())?;
                self.aliases.exact.get(word).copied()
            };
            if let Some(i) = self.aliases.get(&text).or_else(singular) {
                return Some(self.units[i].unit.clone());
            }
        }
        catalog::resolve_expression(raw)
    }
}
