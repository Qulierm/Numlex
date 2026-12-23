//! Everything between the engine and the window. The window sends requests as
//! JSON and gets JSON back, so it can also run against [`Shell`] in a browser.

pub mod environment;
pub mod fonts;
pub mod rates;
pub mod store;
pub mod view;

use environment::{Environment, Preview};
use numlex_core::geo::{self, GeoContext, GeoQuery, GeoQueryKind, GeoRefresher, GeoStore};
use numlex_core::random::RandomSampleStore;
use numlex_core::weather::{self, WeatherContext, WeatherQuery, WeatherRefresher, WeatherStore};
use numlex_core::rates::Rates;
use rates::{Document, Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use store::{Changes, Issue, Library, Link, Store};
use view::view;

#[derive(Debug, Deserialize)]
#[serde(tag = "request", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Request {
    /// The library as it was last saved.
    Open,
    /// What one window changed: new, renamed, moved and deleted sheets,
    /// folders and settings. Other windows may have changed the rest.
    Save { changes: Changes },
    /// Writes typed text that is not on disk yet; fails when it cannot.
    Written,
    /// Answers the text of one sheet, and keeps it if it has a time.
    Edit {
        sheet: String,
        content: String,
        line_ids: Vec<String>,
        links: Vec<Link>,
        modified_at: Option<f64>,
        /// Lines that were just typed, counted from 0.
        #[serde(default)]
        typed: Vec<usize>,
        environment: Environment,
    },
    /// How answers look and which constants and units are usable.
    Preview { environment: Environment },
    /// Converts the numbers of pasted text to the format in use.
    Paste { text: String, environment: Environment },
    /// Every installed font.
    Fonts,
    /// New exchange rates; answers whether they were usable.
    Rates { document: Document },
    /// Provider documents for weather queries the window fetched.
    Weather { updates: Vec<WeatherUpdate> },
    /// Geocoder documents for place lookups the window fetched.
    Geo { updates: Vec<GeoUpdate> },
    /// Forgets all random draws, so the next pass draws again.
    Recalc,
    /// The bundled sales-tax presets for the settings dialog.
    TaxPresets,
    /// The holiday-region choices for the settings dialog.
    TemporalOptions,
    /// The live validation state of the custom timezone rows.
    ValidateTimeZones { zones: Vec<numlex_core::temporal::CustomTimeZone> },
    /// One line in the quick calculator.
    Quick { input: String, environment: Environment },
    /// Reads sheets and folders from the macOS app's store.
    ImportMacOs,
    /// Marks the first-launch welcome as seen.
    WelcomeDone,
    /// Evaluates a sheet under two regional formats and lists changed answers.
    RegionPreview {
        sheet: String,
        content: String,
        line_ids: Vec<String>,
        links: Vec<Link>,
        old: Environment,
        new: Environment,
    },
}

/// One weather lookup result: the provider documents, or `None` when the
/// window could not fetch them (offline, bad status, malformed JSON).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherUpdate {
    pub key: String,
    pub display: String,
    #[serde(default)]
    pub geocode: Option<Value>,
    #[serde(default)]
    pub forecast: Option<Value>,
}

/// One geography lookup result: the geocoder document, or `None` when the
/// window could not fetch it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoUpdate {
    pub key: String,
    pub display: String,
    #[serde(default)]
    pub geocode: Option<Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Opened<'a> {
    library: &'a Library,
    issue: &'a Option<Issue>,
    /// Seconds since 1970.
    rates_fetched_at: u64,
    /// Whether this is the first launch in an empty data directory.
    welcome: bool,
}

impl Request {
    /// Whether other windows have to show something new.
    pub fn changes_library(&self) -> bool {
        matches!(self, Request::Save { .. } | Request::Edit { modified_at: Some(_), .. })
    }
}

enum Message {
    Request(Box<Request>, Sender<Result<Value, String>>),
    /// Writes everything to disk and answers when it is there.
    Flush(Sender<()>),
}

/// A thread that owns the library, so requests never overlap.
#[derive(Clone)]
pub struct Shell {
    messages: Sender<Message>,
}

impl Shell {
    pub fn start(directory: PathBuf) -> Shell {
        let (messages, inbox) = channel();
        thread::spawn(move || Worker::new(directory).run(&inbox));
        Shell { messages }
    }

    pub fn call(&self, request: Request) -> Result<Value, String> {
        // Reading all fonts takes a moment; typing goes on meanwhile.
        if let Request::Fonts = request {
            return serde_json::to_value(fonts::families()).map_err(|error| error.to_string());
        }
        let (reply, answer) = channel();
        let stopped = |_| "the engine has stopped".to_owned();
        self.messages.send(Message::Request(Box::new(request), reply)).map_err(|_| stopped(()))?;
        answer.recv().map_err(|_| stopped(()))?
    }

    /// Returns once every change is on disk.
    pub fn flush(&self) {
        let (done, finished) = channel();
        if self.messages.send(Message::Flush(done)).is_ok() {
            let _ = finished.recv_timeout(Duration::from_secs(5));
        }
    }
}

struct Worker {
    directory: PathBuf,
    store: Store,
    rates: Rates,
    rates_fetched_at: u64,
    samples: Rc<RandomSampleStore>,
    /// Last-good weather snapshots and cache (weather.json).
    weather: WeatherRefresher,
    /// Last-good place coordinates and cache (locations.json).
    geo: GeoRefresher,
    /// Queries whose latest lookup failed with no cache.
    weather_failed: HashSet<String>,
    geo_failed: HashSet<String>,
    /// When the unsaved changes were made.
    changed: Option<Instant>,
    welcome: bool,
}

/// Contexts and provider lookups derived from the current sheet content.
struct Lookups {
    weather: WeatherContext,
    geo: GeoContext,
    weather_queries: Vec<view::QueryNeed>,
    geo_queries: Vec<view::QueryNeed>,
}

fn now_unix() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |time| time.as_secs_f64())
}

/// Typing is saved this long after the last key.
const QUIET: Duration = Duration::from_millis(400);

impl Worker {
    fn new(directory: PathBuf) -> Worker {
        let cached = Snapshot::load(&directory);
        let welcome = store::welcome_pending(&directory);
        let weather = WeatherRefresher::new(WeatherStore::new(&directory));
        let geo = GeoRefresher::new(GeoStore::new(&directory));
        let mut store = Store::open(&directory);
        view::name_sheets(&mut store.library.sheets);
        Worker {
            store,
            rates: cached.as_ref().map(Snapshot::table).unwrap_or_default(),
            rates_fetched_at: cached.map_or(0, |cached| cached.fetched_at),
            samples: Rc::default(),
            weather,
            geo,
            weather_failed: HashSet::new(),
            geo_failed: HashSet::new(),
            changed: None,
            welcome,
            directory,
        }
    }

    fn run(mut self, inbox: &Receiver<Message>) {
        loop {
            let message = match self.changed {
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(at) => inbox.recv_timeout(QUIET.saturating_sub(at.elapsed())),
            };
            match message {
                Ok(Message::Request(request, reply)) => {
                    let _ = reply.send(self.answer(*request));
                }
                Ok(Message::Flush(done)) => {
                    let _ = self.save();
                    let _ = done.send(());
                }
                Err(RecvTimeoutError::Timeout) => drop(self.save()),
                Err(RecvTimeoutError::Disconnected) => return drop(self.save()),
            }
        }
    }

    /// A failed write stays pending and is tried again.
    fn save(&mut self) -> std::io::Result<()> {
        if self.changed.is_some() {
            let result = self.store.save();
            self.changed = result.is_err().then(Instant::now);
            return result;
        }
        Ok(())
    }

    /// Current weather/geo contexts and the lookups the window should
    /// refresh for this content. Failed marks for queries no longer on the
    /// sheet are pruned, mirroring the Swift app's refresh.
    fn lookups(&mut self, content: &str, format: &numlex_core::region::NumberFormat) -> Lookups {
        let now = now_unix();
        let mut weather = WeatherContext::default();
        let mut weather_queries = Vec::new();
        let mut weather_keys = HashSet::new();
        for query in WeatherQuery::scan_queries(content) {
            let key = query.key.clone();
            weather_keys.insert(key.clone());
            let stale = self.weather.is_stale(&key, now);
            weather_queries.push(view::QueryNeed {
                key: key.clone(),
                display: query.display.clone(),
                geocode_url: weather::WeatherEndpoints::geocode_url(&query.display),
                stale,
            });
            if let Some(snapshot) = self.weather.snapshot_for_key(&key) {
                weather.snapshots.insert(key.clone(), snapshot.clone());
            } else if self.weather_failed.contains(&key) {
                weather.failed_keys.insert(key);
            } else {
                weather.pending_keys.insert(key);
            }
        }
        self.weather_failed.retain(|key| weather_keys.contains(key));

        let mut geo = GeoContext::default();
        let mut geo_queries = Vec::new();
        let mut geo_keys: HashSet<String> = HashSet::new();
        let mut places: Vec<(String, String)> = Vec::new();
        let mut add_place = |key: &str, display: &str| {
            if geo_keys.insert(key.to_owned()) {
                places.push((key.to_owned(), display.to_owned()));
            }
        };
        for query in GeoQuery::scan_queries(content, format) {
            match query.kind {
                GeoQueryKind::Location | GeoQueryKind::Latitude | GeoQueryKind::Longitude => {
                    add_place(query.key.get(4..).unwrap_or(""), &query.display);
                }
                GeoQueryKind::Distance { a, b } => {
                    for endpoint in [a, b] {
                        if let geo::GeoEndpoint::Place { key, display } = endpoint {
                            add_place(&key, &display);
                        }
                    }
                }
            }
        }
        drop(add_place);
        for (key, display) in places {
            let stale = self.geo.is_stale(&key, now);
            geo_queries.push(view::QueryNeed {
                key: key.clone(),
                display: display.clone(),
                geocode_url: geo::GeoEndpoints::geocode_url(&display),
                stale,
            });
            if let Some(snapshot) = self.geo.snapshot_for_place_key(&key) {
                geo.snapshots.insert(key.clone(), snapshot.clone());
            } else if self.geo_failed.contains(&key) {
                geo.failed_keys.insert(key);
            } else {
                geo.pending_keys.insert(key);
            }
        }
        self.geo_failed.retain(|key| geo_keys.contains(key));
        Lookups {
            weather,
            geo,
            weather_queries,
            geo_queries,
        }
    }

    fn answer(&mut self, request: Request) -> Result<Value, String> {
        match request {
            Request::Open => {
                let opened = Opened {
                    library: &self.store.library,
                    issue: &self.store.issue,
                    rates_fetched_at: self.rates_fetched_at,
                    welcome: self.welcome,
                };
                serde_json::to_value(opened).map_err(|error| error.to_string())
            }
            Request::WelcomeDone => {
                store::mark_welcome_done(&self.directory);
                self.welcome = false;
                Ok(json!(null))
            }
            Request::Save { changes } => {
                self.store.library.apply(changes);
                self.store.save().map_err(|error| {
                    self.changed = Some(Instant::now());
                    error.to_string()
                })?;
                self.changed = None;
                Ok(json!(null))
            }
            Request::Written => {
                self.save().map_err(|error| error.to_string())?;
                Ok(json!(null))
            }
            Request::Rates { document } => {
                let received = Snapshot::received(document);
                if let Some(snapshot) = &received {
                    snapshot.save(&self.directory);
                    self.rates = snapshot.table();
                    self.rates_fetched_at = snapshot.fetched_at;
                }
                Ok(json!(received.is_some()))
            }
            Request::Weather { updates } => {
                let now = now_unix();
                let mut usable = Vec::new();
                for update in updates {
                    let snapshot = self.weather.refresh_place(
                        &update.key,
                        &update.display,
                        update.geocode.as_ref(),
                        update.forecast.as_ref(),
                        now,
                    );
                    if snapshot.is_some() {
                        self.weather_failed.remove(&update.key);
                        usable.push(update.key);
                    } else {
                        self.weather_failed.insert(update.key);
                    }
                }
                Ok(json!(usable))
            }
            Request::Geo { updates } => {
                let now = now_unix();
                let mut usable = Vec::new();
                for update in updates {
                    let snapshot = self.geo.refresh_place(
                        &update.display,
                        &update.key,
                        update.geocode.as_ref(),
                        now,
                    );
                    if snapshot.is_some() {
                        self.geo_failed.remove(&update.key);
                        usable.push(update.key);
                    } else {
                        self.geo_failed.insert(update.key);
                    }
                }
                Ok(json!(usable))
            }
            Request::Recalc => {
                self.samples.clear();
                Ok(json!(null))
            }
            Request::ImportMacOs => {
                let mut imported = store::macos_store().unwrap_or_default();
                view::name_sheets(&mut imported.sheets);
                serde_json::to_value(imported).map_err(|error| error.to_string())
            }
            Request::Quick { input, environment } => {
                let text: String = input
                    .chars()
                    .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                    .take(1000)
                    .collect();
                if text.trim().is_empty() {
                    return Ok(json!(null));
                }
                let sheet = store::Sheet {
                    id: "quick".into(),
                    title: String::new(),
                    is_title_custom: false,
                    content: text,
                    line_ids: vec!["quick".into()],
                    links: Vec::new(),
                    folder: None,
                    created_at: 0.0,
                    modified_at: 0.0,
                    highlights: Vec::new(),
                    answer_display: Vec::new(),
                };
                let view = view::view(
                    &sheet,
                    &[],
                    &environment,
                    &self.rates,
                    &self.samples,
                    numlex_core::weather::empty_context(),
                    numlex_core::geo::empty_context(),
                    Vec::new(),
                    Vec::new(),
                );
                serde_json::to_value(view.rows.into_iter().next()).map_err(|error| error.to_string())
            }
            Request::TemporalOptions => Ok(json!({
                "holidayRegions": numlex_core::temporal::HolidayCatalog::shared()
                    .map(|catalog| catalog.countries.clone())
                    .unwrap_or_default(),
            })),
            Request::ValidateTimeZones { zones } => {
                let catalog = numlex_core::temporal::TimezoneCatalog::shared();
                let states = numlex_core::temporal::timezone_editor::custom_time_zone_states(
                    &zones,
                    catalog,
                );
                let names: Vec<&'static str> = states
                    .into_iter()
                    .map(|state| match state {
                        numlex_core::temporal::timezone_editor::CustomTimeZoneState::Empty => "empty",
                        numlex_core::temporal::timezone_editor::CustomTimeZoneState::Incomplete => "incomplete",
                        numlex_core::temporal::timezone_editor::CustomTimeZoneState::InvalidName => "invalidName",
                        numlex_core::temporal::timezone_editor::CustomTimeZoneState::Duplicate => "duplicate",
                        numlex_core::temporal::timezone_editor::CustomTimeZoneState::BuiltInCollision => "builtInCollision",
                        numlex_core::temporal::timezone_editor::CustomTimeZoneState::UnknownZone => "unknownZone",
                        numlex_core::temporal::timezone_editor::CustomTimeZoneState::Active => "active",
                    })
                    .collect();
                Ok(json!(names))
            }
            Request::TaxPresets => Ok(json!(numlex_core::financial::TaxPresets::all()
                .iter()
                .map(|preset| json!({
                    "region": preset.region,
                    "name": preset.name,
                    "ratePercent": preset.rate_percent,
                    "note": preset.note,
                }))
                .collect::<Vec<_>>())),
            Request::RegionPreview { sheet, content, line_ids, links, old, new } => {
                let format = new.number_format();
                let lookups = self.lookups(&content, &format);
                serde_json::to_value(view::region_examples(
                    &sheet,
                    &content,
                    &line_ids,
                    &links,
                    &old,
                    &new,
                    &self.rates,
                    &self.samples,
                    &lookups.weather,
                    &lookups.geo,
                ))
                .map_err(|error| error.to_string())
            }
            Request::Preview { environment } => {
                serde_json::to_value(Preview::new(&environment, &self.rates)).map_err(|error| error.to_string())
            }
            Request::Paste { text, environment } => Ok(json!(environment.localize(&text))),
            Request::Fonts => Err("fonts are read by the caller".into()),
            Request::Edit { sheet, content, line_ids, links, modified_at, typed, environment } => {
                let format = environment.number_format();
                let lookups = self.lookups(&content, &format);
                let sheets = &mut self.store.library.sheets;
                let stored = sheets.iter_mut().find(|s| s.id == sheet).ok_or("no such sheet")?;
                if stored.content != content {
                    self.samples.clear();
                }
                let mut shown = store::Sheet { content, line_ids, links, ..stored.clone() };
                let sheet = match modified_at {
                    Some(time) => {
                        shown.modified_at = time;
                        *stored = shown;
                        self.changed = Some(Instant::now());
                        stored
                    }
                    None => &mut shown,
                };
                let view = view(
                    sheet,
                    &typed,
                    &environment,
                    &self.rates,
                    &self.samples,
                    &lookups.weather,
                    &lookups.geo,
                    lookups.weather_queries,
                    lookups.geo_queries,
                );
                if let Some(title) = view.title.as_ref().filter(|_| !sheet.is_title_custom) {
                    sheet.title.clone_from(title);
                }
                serde_json::to_value(view).map_err(|error| error.to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn worker() -> Worker {
        let mut worker = Worker::new("/nonexistent/numlex".into());
        let sheet = json!({ "id": "s", "title": "Sheet", "content": "" });
        worker.store.library.sheets.push(serde_json::from_value(sheet).unwrap());
        worker
    }

    fn edit(worker: &mut Worker, content: &str, links: Value) -> Value {
        let ids: Vec<String> = (0..content.split('\n').count()).map(|i| format!("l{i}")).collect();
        let request = json!({
            "request": "edit", "sheet": "s", "content": content, "lineIds": ids, "links": links,
            "modifiedAt": 5.0,
            "environment": {
                "today": [2026, 3, 15], "decimalSeparator": ".", "groupingSeparator": ",",
                "region": "standard", "decimalPlaces": 2, "showThousands": true, "compact": false
            }
        });
        worker.answer(serde_json::from_value(request).unwrap()).unwrap()
    }

    #[test]
    fn an_edit_is_answered_and_kept() {
        let mut worker = worker();
        let links = json!([{ "source": "l1", "labelLine": 2, "location": 30 }]);
        let view = edit(&mut worker, "# Trip\nflight = 1200\n$3,400 + 10%\n\u{fffc} * 2\ntotal", links);
        let text = |i: usize| view["rows"][i]["text"].clone();
        assert_eq!([text(0), text(1), text(2)], [json!(null), json!("1,200"), json!("$3,740.00")]);
        assert_eq!(view["rows"][4]["isTotal"], true);
        assert_eq!(view["title"], "Trip");
        let sheet = &worker.store.library.sheets[0];
        assert_eq!((sheet.title.as_str(), sheet.modified_at), ("Trip", 5.0));
        assert!(worker.changed.is_some());
    }

    #[test]
    fn a_sheet_is_named_after_its_first_line() {
        let mut worker = worker();
        let mut name = |content: &str| edit(&mut worker, content, json!([]))["title"].clone();
        assert_eq!(name("#Shopping list\nmilk\n$4 + $3"), "Shopping list");
        assert_eq!(name("\n---\n# \n// Notes for  May\n1 + 1"), "Notes for May");
        assert_eq!(name("just some text\n1 + 1"), "just some text");
        assert_eq!(name("1 + 1"), "1 + 1");
        assert_eq!(name("Все расходы за прошлый месяц и год"), "Все расходы за прошлый меся…");
        assert_eq!(name("#\n\n---"), json!(null));
        assert_eq!(worker.store.library.sheets[0].title, "Все расходы за прошлый меся…");
    }

    #[test]
    fn a_link_in_the_name_of_a_sheet_is_written_out() {
        let mut worker = worker();
        let view = edit(&mut worker, "\u{fffc} days", json!([{ "source": "l9", "labelLine": 1, "location": 0 }]));
        assert_eq!(view["title"], "… days");
    }

    #[test]
    fn stored_sheets_are_named_when_they_are_read() {
        let sheet = |title: &str, content: &str, custom: bool| -> store::Sheet {
            serde_json::from_value(json!({ "id": title, "title": title, "content": content, "isTitleCustom": custom })).unwrap()
        };
        let mut sheets = [
            sheet("Sheet 5", "#Conversions\n5 km in m", false),
            sheet("Mine", "# Other", true),
            sheet("Sheet 6", "", false),
            sheet("Sheet 7", "\u{fffc} + 1", false),
        ];
        view::name_sheets(&mut sheets);
        assert_eq!(sheets.each_ref().map(|s| s.title.as_str()), ["Conversions", "Mine", "Sheet 6", "Sheet 7"]);
    }

    #[test]
    fn every_line_that_starts_with_a_hash_looks_like_a_heading() {
        let mut worker = worker();
        let view = edit(&mut worker, "#Conversions\n#Shopping list\n# Trip\n5 #food\n #food\n#", json!([]));
        let spans = |i: usize| view["rows"][i]["spans"].clone();
        assert_eq!(spans(0), json!([["heading-marker", 0, 1], ["heading", 1, 12]]));
        assert_eq!(spans(1), json!([["heading-marker", 0, 1], ["heading", 1, 14]]));
        assert_eq!(spans(2), json!([["heading-marker", 0, 2], ["heading", 2, 6]]));
        assert_eq!(spans(3)[1], json!(["tag-marker", 2, 3]));
        assert_eq!(spans(4), json!([["tag-marker", 1, 2], ["tag", 2, 6]]));
        // It only looks like one: tags and sums work as before.
        assert_eq!(edit(&mut worker, "5 #food\n#food\n3 #food\ncount of #food", json!([]))["rows"][3]["text"], "2");
    }

    #[test]
    fn windows_do_not_undo_each_other() {
        let dir = temp_dir("windows");
        let mut worker = worker_in(&dir);
        worker.store.library.settings = json!({ "sort": "name", "fontSize": 20 });
        apply_update(&mut worker, json!({ "request": "save", "changes": {
            "added": [{ "id": "new", "title": "New", "content": "1", "folder": "f" }],
            "folders": [{ "id": "f", "title": "Folder" }],
            "settings": { "fontSize": 24 }
        } }));
        edit(&mut worker, "2 + 2", json!([]));
        // A window that knows neither the sheet nor the text.
        apply_update(&mut worker, json!({ "request": "save", "changes": {
            "changed": [{ "id": "s", "folder": "f" }, { "id": "gone", "folder": "f" }],
            "selected": "s"
        } }));
        let library = &worker.store.library;
        let sheets: Vec<_> = library.sheets.iter().map(|s| (s.id.as_str(), s.content.as_str())).collect();
        assert_eq!(sheets, [("s", "2 + 2"), ("new", "1")]);
        assert_eq!(library.sheets[0].folder.as_deref(), Some("f"));
        assert_eq!(library.settings, json!({ "sort": "name", "fontSize": 24 }));
        assert_eq!(Store::open(&dir).library, *library);

        apply_update(&mut worker, json!({ "request": "save", "changes": {
            "removed": ["s"], "removedFolders": ["f"]
        } }));
        let library = &worker.store.library;
        assert_eq!((library.sheets.len(), library.folders.len()), (1, 0));
        assert_eq!(library.sheets[0].folder, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_is_reported_and_tried_again() {
        let dir = temp_dir("written");
        // A file where the directory has to be.
        let blocked = dir.join("data");
        std::fs::write(&blocked, "").unwrap();
        let mut worker = Worker::new(blocked.clone());
        worker.store.issue = None;
        let sheet = json!({ "id": "s", "title": "Sheet", "content": "" });
        worker.store.library.sheets.push(serde_json::from_value(sheet).unwrap());
        edit(&mut worker, "1 + 1", json!([]));
        assert!(worker.answer(Request::Written).is_err());
        std::fs::remove_file(&blocked).unwrap();
        assert!(worker.answer(Request::Written).is_ok());
        assert_eq!(Store::open(&blocked).library.sheets[0].content, "1 + 1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn showing_a_sheet_does_not_write_it() {
        let mut worker = worker();
        edit(&mut worker, "1 + 1", json!([]));
        let view = ask(&mut worker, "3 + 3", json!({ "modifiedAt": null }), json!({}));
        assert_eq!(view["rows"][0]["text"], "6");
        assert_eq!(worker.store.library.sheets[0].content, "1 + 1");
    }

    #[test]
    fn links_show_the_current_answer_or_their_line() {
        let mut worker = worker();
        let links = json!([
            { "source": "l0", "labelLine": 1, "location": 6 },
            { "source": "gone", "labelLine": 9, "location": 8 },
        ]);
        let view = edit(&mut worker, "2 * 3\n\u{fffc}\n\u{fffc}", links);
        assert_eq!(view["links"][0], json!({ "location": 6, "text": "6", "line": 1 }));
        assert_eq!(view["links"][1], json!({ "location": 8, "text": null, "line": 9 }));
        assert_eq!(view["rows"][2]["note"], json!({ "kind": "broken", "line": 9 }));
    }

    fn ask(worker: &mut Worker, content: &str, request: Value, environment: Value) -> Value {
        let ids: Vec<String> = (0..content.split('\n').count()).map(|i| format!("l{i}")).collect();
        let mut all = json!({
            "request": "edit", "sheet": "s", "content": content, "lineIds": ids, "links": [], "modifiedAt": null,
            "environment": {
                "today": [2026, 3, 15], "decimalSeparator": ".", "groupingSeparator": ",",
                "region": "standard", "decimalPlaces": 10, "showThousands": true, "compact": false
            }
        });
        for (key, value) in environment.as_object().unwrap() {
            all["environment"][key] = value.clone();
        }
        for (key, value) in request.as_object().unwrap() {
            all[key] = value.clone();
        }
        worker.answer(serde_json::from_value(all).unwrap()).unwrap()
    }

    #[test]
    fn typed_lines_are_formatted() {
        let typing = json!({ "typing": { "padOperators": true, "groupNumbers": true } });
        let view = ask(&mut worker(), "1+1\n1000+1", json!({ "typed": [1] }), typing);
        assert_eq!(
            view["edits"],
            json!([
                { "from": 5, "to": 5, "insert": "," },
                { "from": 8, "to": 8, "insert": " " },
                { "from": 9, "to": 9, "insert": " " },
            ])
        );
        let view = ask(&mut worker(), "1+1", json!({ "typed": [0] }), json!({}));
        assert_eq!(view["edits"], json!([]));
    }

    #[test]
    fn the_total_follows_its_settings() {
        let total = |options: Value| {
            let links = json!({ "links": [{ "source": "l0", "labelLine": 1, "location": 10 }] });
            ask(&mut worker(), "10\nx = 20\n\u{fffc} + 30", links, json!({ "total": options }))["total"].clone()
        };
        assert_eq!(total(json!({})), "70");
        assert_eq!(total(json!({ "statistic": "count" })), "3");
        assert_eq!(total(json!({ "statistic": "median" })), "20");
        assert_eq!(total(json!({ "includeVariables": false })), "50");
        assert_eq!(total(json!({ "includeLinked": false, "statistic": "average" })), "30");
    }

    #[test]
    fn long_answers_have_a_short_form() {
        let view = ask(&mut worker(), "10 / 3\n0.001234\n5", json!({}), json!({}));
        assert_eq!(view["rows"][0]["short"], "3.33");
        assert_eq!([&view["rows"][1]["short"], &view["rows"][2]["short"]], [&json!(null), &json!(null)]);
        assert_eq!(view["shortTotal"], "8.33");
    }

    #[test]
    fn constants_units_and_notations_are_used() {
        let environment = json!({
            "constants": [{ "name": "rent", "value": "$900" }, { "name": "bad", "value": "5 +" }],
            "units": [{ "name": "rope", "definition": "12 feet" }],
            "presentation": { "notation": "fraction", "maxDenominator": 8, "negative": "parentheses", "currency": "after" },
        });
        let links = json!({ "links": [{ "source": "l0", "labelLine": 1, "location": 33 }] });
        let content = "0.5\n2 * rent\n1 rope in feet\n-0.5\n\u{fffc}";
        let view = ask(&mut worker(), content, links, environment.clone());
        let texts: Vec<_> = view["rows"].as_array().unwrap().iter().map(|row| row["text"].clone()).collect();
        assert_eq!(texts, ["1/2", "1,800.00$", "12 ft", "(1/2)", "1/2"]);
        assert_eq!(view["links"][0]["text"], "1/2");

        let preview = ask(&mut worker(), "", json!({ "request": "preview" }), environment);
        assert_eq!(preview["constants"][0], json!({ "status": "active", "text": "900.00$" }));
        assert_eq!(preview["constants"][1], json!({ "status": "invalidValue", "text": null }));
        assert_eq!(preview["units"][0]["status"], "active");
        assert_eq!(preview["isPatternValid"], false);
    }

    #[test]
    fn pasted_numbers_take_the_format_in_use() {
        let region = json!({ "region": "westernEurope" });
        let text = ask(&mut worker(), "", json!({ "request": "paste", "text": "1,234.56 km" }), region);
        assert_eq!(text, "1.234,56 km");
    }

    #[test]
    fn temporal_settings_reach_the_lanes() {
        let view = ask(&mut worker(), "6pm\n6pm + 2 hours", json!({}), json!({
            "region": "system",
            "temporal": {
                "now": 1554112800.0, "timeZone": "UTC", "utcOffsetSeconds": 0,
                "clockStyle": "twentyFourHour", "hoursPerWorkday": 8,
                "holidayRegion": "automatic"
            }
        }));
        assert_eq!(view["rows"][0]["text"], "18:00");
        assert_eq!(view["rows"][1]["text"], "20:00");
    }

    #[test]
    fn tax_settings_reach_the_financial_phrases() {
        let view = ask(&mut worker(), "$100 + VAT", json!({}), json!({
            "tax": { "preset": "", "name": "VAT", "ratePercent": 20 }
        }));
        assert_eq!(view["rows"][0]["text"], "$120.00");
    }

    fn temp_dir(label: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "numlex-shell-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn worker_in(dir: &std::path::Path) -> Worker {
        let mut worker = Worker::new(dir.to_path_buf());
        let sheet = json!({ "id": "s", "title": "Sheet", "content": "" });
        worker.store.library.sheets.push(serde_json::from_value(sheet).unwrap());
        worker
    }

    fn weather_documents(name: &str, lat: f64, lon: f64) -> (Value, Value) {
        let geocode = json!({"results": [{"name": name, "country": "Testland",
            "latitude": lat, "longitude": lon}]});
        let forecast = json!({
            "current_units": {"temperature_2m": "°C", "apparent_temperature": "°C"},
            "current": {"temperature_2m": 18.5, "apparent_temperature": 17.25},
            "daily_units": {"temperature_2m_max": "°C", "temperature_2m_min": "°C"},
            "daily": {"temperature_2m_max": [25.1], "temperature_2m_min": [12.4]}
        });
        (geocode, forecast)
    }

    fn apply_update(worker: &mut Worker, request: Value) -> Value {
        worker.answer(serde_json::from_value(request).unwrap()).unwrap()
    }

    #[test]
    fn cached_weather_answers_and_reports_lookups() {
        let dir = temp_dir("weather-cache");
        let snapshot = numlex_core::weather::WeatherSnapshot::new(
            "london".into(), "London".into(), "London".into(), Some("United Kingdom".into()),
            51.5074, -0.1278, 18.5, super::now_unix(), Some(17.25), Some(25.1), Some(12.4),
        );
        let mut entries = std::collections::HashMap::new();
        entries.insert("london".to_string(), snapshot);
        numlex_core::weather::WeatherStore::new(&dir).save(&entries);

        let mut worker = worker_in(&dir);
        let content = "weather in London\nhigh in London\nlow in London\nfeels like in London\nLondon temperature";
        let view = ask(&mut worker, content, json!({}), json!({}));
        let texts: Vec<_> = view["rows"].as_array().unwrap().iter().map(|row| row["text"].clone()).collect();
        assert_eq!(texts, [json!("18.5 C°"), json!("25.1 C°"), json!("12.4 C°"), json!("17.25 C°"), json!("18.5 C°")]);
        assert_eq!(view["weatherQueries"].as_array().unwrap().len(), 1);
        let need = &view["weatherQueries"][0];
        assert_eq!(need["key"], "london");
        assert_eq!(need["display"], "London");
        assert_eq!(need["stale"], false);
        assert!(need["geocodeUrl"].as_str().unwrap().starts_with("https://geocoding-api.open-meteo.com/v1/search?name=London"));
        assert_eq!(view["geoQueries"], json!([]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn weather_lookup_fetches_then_reports_offline_and_recovers() {
        let dir = temp_dir("weather-fetch");
        let mut worker = worker_in(&dir);
        let content = "weather in Paris";
        let view = ask(&mut worker, content, json!({}), json!({}));
        assert_eq!(view["rows"][0]["text"], json!(null));
        assert_eq!(view["rows"][0].get("note"), None);
        let need = &view["weatherQueries"][0];
        assert_eq!(need["key"], "paris");
        assert_eq!(need["stale"], true);

        // Offline: no provider document produced, so the query is terminal
        // failure with no cache and shows the quiet status.
        let failed = apply_update(&mut worker, json!({
            "request": "weather",
            "updates": [{ "key": "paris", "display": "Paris", "geocode": null, "forecast": null }]
        }));
        assert_eq!(failed, json!([]));
        let view = ask(&mut worker, content, json!({}), json!({}));
        assert_eq!(view["rows"][0]["text"], json!(null));
        assert_eq!(view["rows"][0]["note"], json!({ "kind": "weatherUnavailable" }));

        // The provider answers: one update installs all four metrics and
        // persists the cache; failure marks clear.
        let (geocode, forecast) = weather_documents("Paris", 48.8566, 2.3522);
        let usable = apply_update(&mut worker, json!({
            "request": "weather",
            "updates": [{ "key": "paris", "display": "Paris", "geocode": geocode, "forecast": forecast }]
        }));
        assert_eq!(usable, json!(["paris"]));
        let view = ask(&mut worker, content, json!({}), json!({}));
        assert_eq!(view["rows"][0]["text"], json!("18.5 C°"));
        assert_eq!(view["rows"][0].get("note"), None);
        assert_eq!(view["weatherQueries"][0]["stale"], false);
        assert!(dir.join("weather.json").exists());

        // A fresh worker reads the durable cache, so the answer works offline.
        let mut next = worker_in(&dir);
        let view = ask(&mut next, "high in Paris", json!({}), json!({}));
        assert_eq!(view["rows"][0]["text"], json!("25.1 C°"));
        // Malformed provider documents keep the last-good cache and do not
        // overwrite it.
        let kept = apply_update(&mut next, json!({
            "request": "weather",
            "updates": [{ "key": "paris", "display": "Paris", "geocode": "garbage", "forecast": {} }]
        }));
        assert_eq!(kept, json!(["paris"]));
        let view = ask(&mut next, "low in Paris", json!({}), json!({}));
        assert_eq!(view["rows"][0]["text"], json!("12.4 C°"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cached_places_answer_and_distance_uses_both_coordinates() {
        let dir = temp_dir("geo-cache");
        let mut entries = std::collections::HashMap::new();
        for (key, name, lat, lon) in [
            ("paris", "Paris", 48.8566, 2.3522),
            ("london", "London", 51.5074, -0.1278),
        ] {
            entries.insert(
                key.to_string(),
                numlex_core::geo::GeoSnapshot::new(
                    key.into(), name.into(), name.into(), None, lat, lon, super::now_unix(),
                ),
            );
        }
        numlex_core::geo::GeoStore::new(&dir).save(&entries);
        let mut worker = worker_in(&dir);
        let content = "location of Paris\nlatitude of Paris\nlongitude of Paris\ndistance between Paris and London";
        let view = ask(&mut worker, content, json!({}), json!({}));
        let texts: Vec<_> = view["rows"].as_array().unwrap().iter().map(|row| row["text"].clone()).collect();
        assert_eq!(texts[0], json!("48.8566° N, 2.3522° E"));
        assert_eq!(texts[1], json!("48.8566 °"));
        assert_eq!(texts[2], json!("2.3522 °"));
        let distance = texts[3].as_str().unwrap();
        assert!(distance.starts_with("343.5565"), "{distance}");
        assert!(distance.ends_with(" km"), "{distance}");
        assert_eq!(view["geoQueries"].as_array().unwrap().len(), 2);
        assert!(view["geoQueries"].as_array().unwrap().iter().all(|need| need["stale"] == false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn place_lookup_offline_then_success() {
        let dir = temp_dir("geo-fetch");
        let mut worker = worker_in(&dir);
        let content = "location of Tokyo";
        let view = ask(&mut worker, content, json!({}), json!({}));
        assert_eq!(view["rows"][0]["text"], json!(null));
        assert_eq!(view["rows"][0].get("note"), None);
        assert_eq!(view["geoQueries"][0]["key"], "tokyo");
        assert_eq!(view["geoQueries"][0]["stale"], true);
        // Failed geocode marks the query but does not show a spinner.
        let failed = apply_update(&mut worker, json!({
            "request": "geo",
            "updates": [{ "key": "tokyo", "display": "Tokyo", "geocode": null }]
        }));
        assert_eq!(failed, json!([]));
        let view = ask(&mut worker, content, json!({}), json!({}));
        assert_eq!(view["rows"][0]["text"], json!(null));
        assert_eq!(view["rows"][0]["note"], json!({ "kind": "locationUnavailable" }));
        // A successful geocode shows coordinates and persists them.
        let geocode = json!({"results": [{"name": "Tokyo", "country": "Japan",
            "latitude": 35.6895, "longitude": 139.6917}]});
        let usable = apply_update(&mut worker, json!({
            "request": "geo",
            "updates": [{ "key": "tokyo", "display": "Tokyo", "geocode": geocode }]
        }));
        assert_eq!(usable, json!(["tokyo"]));
        let view = ask(&mut worker, content, json!({}), json!({}));
        assert_eq!(view["rows"][0]["text"], json!("35.6895° N, 139.6917° E"));
        assert_eq!(view["geoQueries"][0]["stale"], false);
        assert!(dir.join("locations.json").exists());
        // A fresh worker reads the durable cache.
        let mut next = worker_in(&dir);
        let view = ask(&mut next, "latitude of Tokyo", json!({}), json!({}));
        assert_eq!(view["rows"][0]["text"], json!("35.6895 °"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_caches_stay_offline_safe() {
        let dir = temp_dir("corrupt");
        std::fs::write(dir.join("weather.json"), b"not json").unwrap();
        std::fs::write(dir.join("locations.json"), b"not json").unwrap();
        let mut worker = worker_in(&dir);
        let view = ask(&mut worker, "weather in Nowhere\nlocation of Nowhere", json!({}), json!({}));
        // Missing entries are quiet loading until a lookup fails.
        assert_eq!(view["rows"][0]["text"], json!(null));
        assert_eq!(view["rows"][1]["text"], json!(null));
        assert_eq!(view["rows"][0].get("note"), None);
        assert_eq!(view["rows"][1].get("note"), None);
        let updated = apply_update(&mut worker, json!({
            "request": "weather",
            "updates": [{ "key": "nowhere", "display": "Nowhere", "geocode": null, "forecast": null }]
        }));
        assert_eq!(updated, json!([]));
        let view = ask(&mut worker, "weather in Nowhere", json!({}), json!({}));
        assert_eq!(view["rows"][0]["note"], json!({ "kind": "weatherUnavailable" }));
        let view = apply_update(&mut worker, json!({
            "request": "geo",
            "updates": [{ "key": "nowhere", "display": "Nowhere", "geocode": null }]
        }));
        assert_eq!(view, json!([]));
        let view = ask(&mut worker, "location of Nowhere", json!({}), json!({}));
        assert_eq!(view["rows"][0]["note"], json!({ "kind": "locationUnavailable" }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quick_calculates_one_line() {
        let mut worker = worker();
        let environment = json!({
            "today": [2026, 3, 15], "decimalSeparator": ".", "groupingSeparator": ",",
            "region": "standard", "decimalPlaces": 10, "showThousands": true, "compact": false
        });
        let mut request = |input: &str| {
            worker
                .answer(serde_json::from_value(json!({
                    "request": "quick", "input": input, "environment": environment
                })).unwrap())
                .unwrap()
        };
        assert_eq!(request("2+2")["text"], "4");
        assert_eq!(request("2+\n2")["text"], "4");
        assert_eq!(request("   "), Value::Null);
    }

    #[test]
    fn missing_rates_are_explained() {
        let view = edit(&mut worker(), "5 usd to eur", json!([]));
        assert_eq!(view["rows"][0]["note"], json!({ "kind": "ratesUnavailable" }));
    }
}
