//! The user's sheets in one JSON file.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// A link to another line's answer; its marker stands at `location`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    /// The ID of the line the link points at.
    pub source: String,
    /// Its line number when the link was made, shown once the link breaks.
    pub label_line: usize,
    /// UTF-16 offset in the content.
    pub location: usize,
}

/// A persistent background color for one line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Highlight {
    pub line_id: String,
    pub color: String,
}

/// Per-line rounding and notation overrides for an answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnswerFormat {
    pub line_id: String,
    pub decimal_places: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notation: Option<String>,
}

/// Times are milliseconds since 1970.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub is_title_custom: bool,
    pub content: String,
    #[serde(default)]
    pub line_ids: Vec<String>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub created_at: f64,
    #[serde(default)]
    pub modified_at: f64,
    /// Per-line background colors, keyed by stable line ID.
    #[serde(default)]
    pub highlights: Vec<Highlight>,
    /// Per-line format overrides, keyed by stable line ID.
    #[serde(default)]
    pub answer_display: Vec<AnswerFormat>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub title: String,
}

/// `settings` belongs to the window; the engine only reads what it needs.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Library {
    pub version: u32,
    pub sheets: Vec<Sheet>,
    #[serde(default)]
    pub folders: Vec<Folder>,
    #[serde(default)]
    pub selected: Option<String>,
    #[serde(default)]
    pub settings: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Issue {
    /// Some of the file was damaged. A copy of the whole file is at `backup`.
    Recovered { backup: PathBuf },
    /// The file could be neither read nor copied, so it must not be replaced.
    Unreadable,
}

pub struct Store {
    directory: PathBuf,
    pub library: Library,
    pub issue: Option<Issue>,
}

impl Store {
    pub fn open(directory: &Path) -> Store {
        let opened = |library, issue| Store { directory: directory.to_owned(), library, issue };
        let data = match fs::read(directory.join(FILE)) {
            Ok(data) => data,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return opened(Library::default(), None);
            }
            Err(_) => return opened(Library::default(), Some(Issue::Unreadable)),
        };
        if let Ok(library) = serde_json::from_slice(&data) {
            return opened(library, None);
        }
        let issue = match back_up(directory, &data) {
            Ok(backup) => Issue::Recovered { backup },
            Err(_) => Issue::Unreadable,
        };
        opened(salvage(&data), Some(issue))
    }

    /// Replaces the file in one step, so a crash leaves the old or the new one.
    pub fn save(&self) -> io::Result<()> {
        if self.issue == Some(Issue::Unreadable) {
            return Ok(());
        }
        replace(&self.directory, FILE, &serde_json::to_vec(&self.library)?)
    }
}

const FILE: &str = "store.json";

pub(crate) fn replace(directory: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let temporary = directory.join(format!("{name}.tmp"));
    let mut file = File::create(&temporary)?;
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary, directory.join(name))
}

fn back_up(directory: &Path, data: &[u8]) -> io::Result<PathBuf> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut attempt = 0;
    loop {
        let path = directory.join(format!("store-backup-{}.json", seconds + attempt));
        match File::create_new(&path) {
            Ok(mut file) => {
                file.write_all(data)?;
                file.sync_all()?;
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => attempt += 1,
            Err(error) => return Err(error),
        }
    }
}

/// Keeps every sheet and folder that still reads on its own.
fn salvage(data: &[u8]) -> Library {
    let Ok(Value::Object(mut file)) = serde_json::from_slice(data) else {
        return Library::default();
    };
    fn each<T: DeserializeOwned>(list: Option<Value>) -> Vec<T> {
        let Some(Value::Array(items)) = list else { return vec![] };
        items.into_iter().filter_map(|item| serde_json::from_value(item).ok()).collect()
    }
    Library {
        version: VERSION,
        sheets: each(file.remove("sheets")),
        folders: each(file.remove("folders")),
        selected: None,
        settings: file.remove("settings").unwrap_or_default(),
    }
}

pub const VERSION: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;

    struct Directory(PathBuf);

    impl Directory {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("numlex-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Directory(path)
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const SHEET: &str = r#"{"id":"a","title":"One","content":"1 + 1"}"#;

    #[test]
    fn saved_sheets_come_back() {
        let directory = Directory::new("save");
        let mut store = Store::open(&directory.0);
        assert!(store.library.sheets.is_empty() && store.issue.is_none());
        store.library.sheets.push(serde_json::from_str(SHEET).unwrap());
        store.save().unwrap();
        assert_eq!(Store::open(&directory.0).library, store.library);
    }

    #[test]
    fn damaged_sheets_are_backed_up_and_the_rest_is_kept() {
        let directory = Directory::new("damage");
        let damaged = format!(r#"{{"version":1,"sheets":[{SHEET},{{"id":7}}]}}"#);
        fs::write(directory.0.join(FILE), &damaged).unwrap();
        let store = Store::open(&directory.0);
        assert_eq!(store.library.sheets.len(), 1);
        let Some(Issue::Recovered { backup }) = &store.issue else { panic!("{:?}", store.issue) };
        assert_eq!(fs::read_to_string(backup).unwrap(), damaged);
    }

    #[test]
    fn an_unreadable_file_is_never_replaced() {
        let directory = Directory::new("unreadable");
        fs::create_dir(directory.0.join(FILE)).unwrap();
        let store = Store::open(&directory.0);
        assert_eq!(store.issue, Some(Issue::Unreadable));
        store.save().unwrap();
        assert!(directory.0.join(FILE).is_dir());
    }
}
