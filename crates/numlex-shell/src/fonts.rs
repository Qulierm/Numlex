//! The fonts installed on this computer.

use fontdb::{Database, Style};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Debug, Serialize)]
pub struct Family {
    pub name: String,
    pub faces: Vec<Face>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Face {
    /// 100 to 900, as in CSS.
    pub weight: u16,
    pub italic: bool,
}

/// Reads every font file once.
pub fn families() -> &'static [Family] {
    static FAMILIES: OnceLock<Vec<Family>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let mut database = Database::new();
        database.load_system_fonts();
        let mut families: BTreeMap<String, (String, Vec<Face>)> = BTreeMap::new();
        for font in database.faces() {
            let Some((name, _)) = font.families.first() else { continue };
            // The system keeps these for itself.
            if name.starts_with('.') {
                continue;
            }
            let face = Face { weight: font.weight.0, italic: font.style != Style::Normal };
            let (_, faces) = families.entry(name.to_lowercase()).or_insert_with(|| (name.clone(), Vec::new()));
            if !faces.contains(&face) {
                faces.push(face);
            }
        }
        families
            .into_values()
            .map(|(name, mut faces)| {
                faces.sort();
                Family { name, faces }
            })
            .collect()
    })
}
