//! Everything between the engine and the window. The window sends requests as
//! JSON and gets JSON back, so it can also run against [`Shell`] in a browser.

pub mod rates;
pub mod store;
pub mod view;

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
use view::{view, Environment};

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
        environment: Environment,
    },
    /// New exchange rates; answers whether they were usable.
    Rates { document: Document },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Opened<'a> {
    library: &'a Library,
    issue: &'a Option<Issue>,
    /// Seconds since 1970.
    rates_fetched_at: u64,
}

enum Message {
    Request(Request, Sender<Result<Value, String>>),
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
        let (reply, answer) = channel();
        let stopped = |_| "the engine has stopped".to_owned();
        self.messages.send(Message::Request(request, reply)).map_err(|_| stopped(()))?;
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
}

/// Typing is saved this long after the last key.
const QUIET: Duration = Duration::from_millis(400);

impl Worker {
    fn new(directory: PathBuf) -> Worker {
        let cached = Snapshot::load(&directory);
        Worker {
            store: Store::open(&directory),
            rates: cached.as_ref().map(Snapshot::table).unwrap_or_default(),
            rates_fetched_at: cached.map_or(0, |cached| cached.fetched_at),
            samples: Rc::default(),
            changed: None,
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
                    let _ = reply.send(self.answer(request));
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
                };
                serde_json::to_value(opened).map_err(|error| error.to_string())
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
            Request::Edit { sheet, content, line_ids, links, modified_at, environment } => {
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
                let view = view(sheet, &environment, &self.rates, &self.samples);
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

    #[test]
    fn missing_rates_are_explained() {
        let view = edit(&mut worker(), "5 usd to eur", json!([]));
        assert_eq!(view["rows"][0]["note"], json!({ "kind": "ratesUnavailable" }));
    }
}
