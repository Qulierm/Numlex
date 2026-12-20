//! Everything between the engine and the window. The window sends requests as
//! JSON and gets JSON back, so it can also run against [`Shell`] in a browser.

pub mod environment;
pub mod fonts;
pub mod rates;
pub mod store;
pub mod view;

use environment::{Environment, Preview};
use numlex_core::random::RandomSampleStore;
use numlex_core::rates::Rates;
use rates::{Document, Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};
use store::{Issue, Library, Link, Store, VERSION};
use view::view;

#[derive(Debug, Deserialize)]
#[serde(tag = "request", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Request {
    /// The library as it was last saved.
    Open,
    /// Replaces the whole library: new, renamed, moved and deleted sheets.
    Save { library: Library },
    /// Replaces the text of one sheet and answers it.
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
    /// When the unsaved changes were made.
    changed: Option<Instant>,
    welcome: bool,
}

/// Typing is saved this long after the last key.
const QUIET: Duration = Duration::from_millis(400);

impl Worker {
    fn new(directory: PathBuf) -> Worker {
        let cached = Snapshot::load(&directory);
        let welcome = store::welcome_pending(&directory);
        Worker {
            store: Store::open(&directory),
            rates: cached.as_ref().map(Snapshot::table).unwrap_or_default(),
            rates_fetched_at: cached.map_or(0, |cached| cached.fetched_at),
            samples: Rc::default(),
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
                    self.save();
                    let _ = done.send(());
                }
                Err(RecvTimeoutError::Timeout) => self.save(),
                Err(RecvTimeoutError::Disconnected) => return self.save(),
            }
        }
    }

    fn save(&mut self) {
        // A failed write stays pending and is tried again.
        if self.changed.is_some() {
            self.changed = self.store.save().is_err().then(Instant::now);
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
            Request::Save { library } => {
                self.store.library = Library { version: VERSION, ..library };
                self.store.save().map_err(|error| {
                    self.changed = Some(Instant::now());
                    error.to_string()
                })?;
                self.changed = None;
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
            Request::Recalc => {
                self.samples.clear();
                Ok(json!(null))
            }
            Request::ImportMacOs => {
                let imported = store::macos_store().unwrap_or_default();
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
                let view = view::view(&sheet, &[], &environment, &self.rates, &self.samples);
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
                serde_json::to_value(view::region_examples(
                    &sheet,
                    &content,
                    &line_ids,
                    &links,
                    &old,
                    &new,
                    &self.rates,
                    &self.samples,
                ))
                .map_err(|error| error.to_string())
            }
            Request::Preview { environment } => {
                serde_json::to_value(Preview::new(&environment, &self.rates)).map_err(|error| error.to_string())
            }
            Request::Paste { text, environment } => Ok(json!(environment.localize(&text))),
            Request::Fonts => Err("fonts are read by the caller".into()),
            Request::Edit { sheet, content, line_ids, links, modified_at, typed, environment } => {
                let sheets = &mut self.store.library.sheets;
                let sheet = sheets.iter_mut().find(|s| s.id == sheet).ok_or("no such sheet")?;
                if sheet.content != content {
                    self.samples.clear();
                }
                if sheet.content != content || sheet.line_ids != line_ids || sheet.links != links {
                    sheet.content = content;
                    sheet.line_ids = line_ids;
                    sheet.links = links;
                    self.changed = Some(Instant::now());
                }
                if let Some(time) = modified_at {
                    sheet.modified_at = time;
                }
                let view = view(sheet, &typed, &environment, &self.rates, &self.samples);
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
        assert_eq!(view["title"], "flight = 1200");
        let sheet = &worker.store.library.sheets[0];
        assert_eq!((sheet.title.as_str(), sheet.modified_at), ("flight = 1200", 5.0));
        assert!(worker.changed.is_some());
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

    #[test]
    fn missing_rates_are_explained() {
        let view = edit(&mut worker(), "5 usd to eur", json!([]));
        assert_eq!(view["rows"][0]["note"], json!({ "kind": "ratesUnavailable" }));
    }
}
