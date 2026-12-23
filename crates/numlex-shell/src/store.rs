//! The user's sheets in one JSON file.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{Map, Value};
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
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

/// What one window changed since it last saved.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Changes {
    pub added: Vec<Sheet>,
    /// Sheets with an `id` and only the fields that changed.
    pub changed: Vec<Map<String, Value>>,
    pub removed: Vec<String>,
    /// New and renamed folders.
    pub folders: Vec<Folder>,
    pub removed_folders: Vec<String>,
    pub settings: Map<String, Value>,
    pub selected: Option<String>,
}

impl Library {
    pub fn apply(&mut self, changes: Changes) {
        self.version = VERSION;
        self.sheets.retain(|sheet| !changes.removed.contains(&sheet.id));
        for sheet in changes.added {
            match self.sheets.iter_mut().find(|known| known.id == sheet.id) {
                Some(known) => *known = sheet,
                None => self.sheets.push(sheet),
            }
        }
        for fields in changes.changed {
            // Another window may have deleted the sheet meanwhile.
            let id = fields.get("id").and_then(Value::as_str);
            let Some(sheet) = self.sheets.iter_mut().find(|sheet| Some(sheet.id.as_str()) == id) else { continue };
            let Ok(Value::Object(mut merged)) = serde_json::to_value(&*sheet) else { continue };
            merged.extend(fields);
            if let Ok(merged) = serde_json::from_value(Value::Object(merged)) {
                *sheet = merged;
            }
        }
        for folder in changes.folders {
            match self.folders.iter_mut().find(|known| known.id == folder.id) {
                Some(known) => *known = folder,
                None => self.folders.push(folder),
            }
        }
        self.folders.retain(|folder| !changes.removed_folders.contains(&folder.id));
        // A sheet in a folder that is gone would not be listed anywhere.
        for sheet in &mut self.sheets {
            sheet.folder.take_if(|id| self.folders.iter().all(|folder| folder.id != *id));
        }
        if let Value::Object(settings) = &mut self.settings {
            settings.extend(changes.settings);
        } else {
            self.settings = Value::Object(changes.settings);
        }
        if changes.selected.is_some() {
            self.selected = changes.selected;
        }
    }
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

const WELCOME_MARKER: &str = "welcome-v1";
const ARTIFACTS: [&str; 2] = ["store.json", "rates.json"];

/// The Swift app's first-launch rule: show the welcome only for a directory
/// with no marker and no prior artifacts; record the marker for an old user
/// who simply has no marker yet.
pub fn welcome_pending(directory: &Path) -> bool {
    if directory.join(WELCOME_MARKER).exists() {
        return false;
    }
    if ARTIFACTS.iter().any(|name| directory.join(name).exists()) {
        let _ = mark_welcome_done(directory);
        return false;
    }
    true
}

pub fn mark_welcome_done(directory: &Path) {
    let _ = replace(directory, WELCOME_MARKER, b"1\n");
}

/// The sheets and folders found in the macOS app's store.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct MacImport {
    pub sheets: Vec<Sheet>,
    pub folders: Vec<Folder>,
}

fn apple_time(value: Option<&Value>) -> f64 {
    value
        .and_then(Value::as_f64)
        .map(|seconds| (seconds + 978_307_200.0) * 1000.0)
        .unwrap_or(0.0)
}

/// Titles the macOS app gives itself. Its old files do not say who named a
/// sheet, so any other title counts as the user's.
fn is_generic_title(title: &str) -> bool {
    let title = title.trim();
    let base = match title.rsplit_once(' ') {
        Some((base, number)) if number.chars().all(char::is_numeric) => base,
        _ => title,
    };
    ["Sheet", "Лист", "Blatt", "Feuille", "Foglio", "工作表"].contains(&base)
}

/// Reads the macOS app's store JSON (seconds since 2001, `lineIDs`,
/// `references`) and converts the parts that survive into this app's model.
pub fn parse_macos_store(data: &[u8]) -> Option<MacImport> {
    let root: Value = serde_json::from_slice(data).ok()?;
    let object = root.as_object()?;
    let folders: Vec<Folder> = object
        .get("folders")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|folder| {
            let folder = folder.as_object()?;
            Some(Folder {
                id: folder.get("id")?.as_str()?.to_owned(),
                title: folder.get("title")?.as_str()?.to_owned(),
                icon: None,
            })
        })
        .collect();
    let mut sheets = Vec::new();
    for raw in object.get("sheets").and_then(Value::as_array).into_iter().flatten() {
        let Some(sheet) = raw.as_object() else { continue };
        let (Some(id), Some(title), Some(content)) = (
            sheet.get("id").and_then(Value::as_str),
            sheet.get("title").and_then(Value::as_str),
            sheet.get("content").and_then(Value::as_str),
        ) else {
            continue;
        };
        let strings = |key: &str| -> Vec<String> {
            sheet
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        let line_ids = strings("lineIDs");
        let links = sheet
            .get("references")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|reference| {
                let reference = reference.as_object()?;
                let source = reference.get("sourceLineID")?.as_str()?.to_owned();
                let label_line = reference.get("labelLine")?.as_u64()? as usize;
                let location = reference.get("location")?.as_u64()? as usize;
                Some(Link { source, label_line, location })
            })
            .collect();
        let answer_display = sheet
            .get("answerDisplay")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|format| {
                let format = format.as_object()?;
                let line_id = format.get("lineID")?.as_str()?.to_owned();
                let decimal_places = format.get("decimalPlaces")?.as_i64()?;
                let notation = format
                    .get("notation")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                Some(AnswerFormat {
                    line_id,
                    decimal_places: decimal_places.clamp(0, 10) as usize,
                    notation,
                })
            })
            .collect();
        let highlights = sheet
            .get("highlights")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|highlight| {
                let highlight = highlight.as_object()?;
                Some(Highlight {
                    line_id: highlight.get("lineID")?.as_str()?.to_owned(),
                    color: highlight.get("color")?.as_str()?.to_owned(),
                })
            })
            .collect();
        sheets.push(Sheet {
            id: id.to_owned(),
            title: title.to_owned(),
            is_title_custom: sheet.get("isTitleCustom").and_then(Value::as_bool).unwrap_or_else(|| !is_generic_title(title)),
            content: content.to_owned(),
            line_ids,
            links,
            folder: sheet.get("folderID").and_then(Value::as_str).map(str::to_owned),
            created_at: apple_time(sheet.get("createdAt")),
            modified_at: apple_time(sheet.get("modifiedAt")),
            highlights,
            answer_display,
        });
    }
    Some(MacImport { sheets, folders })
}

/// The default macOS app store, or the one named by `NUMLEX_MACOS_STORE`.
pub fn macos_store() -> Option<MacImport> {
    let path = if let Some(path) = std::env::var_os("NUMLEX_MACOS_STORE") {
        PathBuf::from(path)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?)
            .join("Library/Application Support/Numlex/store.json")
    } else {
        return None;
    };
    parse_macos_store(&fs::read(path).ok()?)
}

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
    fn the_macos_store_keeps_sheets_folders_links_and_metadata() {
        let swift = br#"{
            "version": 2,
            "sheets": [{
                "id":"11111111-1111-4111-8111-111111111111",
                "title":"Trip",
                "content":"5\n\uFFFC",
                "lineIDs":["11111111-1111-4111-8111-111111111111","22222222-2222-4222-8222-222222222222"],
                "references":[{"id":"33333333-3333-4333-8333-333333333333","sourceLineID":"11111111-1111-4111-8111-111111111111","labelLine":1,"location":2}],
                "folderID":"44444444-4444-4444-8444-444444444444",
                "createdAt":0, "modifiedAt":60, "isTitleCustom":true,
                "answerDisplay":[{"lineID":"11111111-1111-4111-8111-111111111111","decimalPlaces":4,"notation":"scientific"}],
                "highlights":[{"lineID":"22222222-2222-4222-8222-222222222222","color":"green"}]
            }],
            "folders":[{"id":"44444444-4444-4444-8444-444444444444","title":"Travel"}]
        }"#;
        let imported = parse_macos_store(swift).unwrap();
        assert_eq!(imported.folders[0].title, "Travel");
        let sheet = &imported.sheets[0];
        assert_eq!(sheet.title, "Trip");
        assert_eq!(sheet.line_ids.len(), 2);
        assert_eq!(sheet.links[0].source, "11111111-1111-4111-8111-111111111111");
        assert_eq!(sheet.links[0].location, 2);
        assert_eq!(sheet.answer_display[0].decimal_places, 4);
        assert_eq!(sheet.highlights[0].color, "green");
        assert_eq!(sheet.created_at, 978_307_200_000.0);
        assert_eq!(sheet.modified_at, 978_307_260_000.0);
    }

    #[test]
    fn an_old_macos_file_keeps_the_names_of_its_sheets() {
        let sheet = |title: &str| format!(r#"{{"id":"{title}","title":"{title}","content":"1 + 1"}}"#);
        let swift = format!(r#"{{"sheets":[{},{},{}]}}"#, sheet("Rent"), sheet("Sheet 2"), sheet("Лист"));
        let imported = parse_macos_store(swift.as_bytes()).unwrap();
        let custom: Vec<bool> = imported.sheets.iter().map(|sheet| sheet.is_title_custom).collect();
        assert_eq!(custom, [true, false, false]);
    }

    #[test]
    fn the_welcome_shows_only_for_a_new_data_directory() {
        let directory = Directory::new("welcome");
        assert!(welcome_pending(&directory.0));
        mark_welcome_done(&directory.0);
        assert!(!welcome_pending(&directory.0));
        let old = Directory::new("welcome-old");
        fs::write(old.0.join(FILE), "{}").unwrap();
        assert!(!welcome_pending(&old.0));
        assert!(old.0.join("welcome-v1").exists());
    }

    #[test]
    fn older_store_without_folder_icon_opens() {
        let mut library = Library {
            version: VERSION,
            sheets: Vec::new(),
            folders: vec![serde_json::from_str::<Folder>(r#"{"id":"f1","title":"Work"}"#).unwrap()],
            selected: None,
            settings: Value::Null,
        };
        assert_eq!(library.folders[0].icon, None);
        library.apply(Changes {
            folders: vec![Folder {
                id: "f1".into(),
                title: "Work".into(),
                icon: Some("briefcase".into()),
            }],
            ..Default::default()
        });
        assert_eq!(library.folders[0].icon.as_deref(), Some("briefcase"));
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
