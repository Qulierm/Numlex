//! Shared loading rules of the bundled finance catalogs: the recorded
//! SHA-256 in `sources.json` is verified and malformed resources fail
//! closed, as in Swift's `IncomeTaxCatalog`, `TaxPresetCatalog` and
//! `CPICatalog`.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    MissingResource(String),
    IntegrityFailure(String),
    Malformed(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::MissingResource(name) => write!(f, "missing resource {name}"),
            LoadError::IntegrityFailure(name) => write!(f, "integrity failure {name}"),
            LoadError::Malformed(name) => write!(f, "malformed {name}"),
        }
    }
}

impl std::error::Error for LoadError {}

pub(crate) fn verify_resource(
    data: &[u8],
    manifest: &str,
    resource: &str,
) -> Result<Value, LoadError> {
    let manifest_json: Value =
        serde_json::from_str(manifest).map_err(|_| LoadError::MissingResource("sources.json".into()))?;
    let expected = manifest_json
        .get("resources")
        .and_then(|resources| resources.get(resource))
        .and_then(|entry| entry.get("sha256"))
        .and_then(Value::as_str)
        .ok_or_else(|| LoadError::IntegrityFailure(resource.to_owned()))?;
    let digest = Sha256::digest(data);
    let actual: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    if actual != expected {
        return Err(LoadError::IntegrityFailure(resource.to_owned()));
    }
    Ok(manifest_json)
}
