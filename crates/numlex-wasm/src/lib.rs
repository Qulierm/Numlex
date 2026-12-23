//! The engine for hosts that run WebAssembly: a JSON request in, the sheet as
//! it is drawn out. Nothing is saved or downloaded here; the host brings the
//! exchange rates.

use numlex_core::geo::GeoContext;
use numlex_core::random::RandomSampleStore;
use numlex_core::rates::Rates;
use numlex_core::weather::WeatherContext;
use numlex_shell::environment::Environment;
use numlex_shell::rates::{Document, Snapshot};
use numlex_shell::store::Sheet;
use numlex_shell::view::view;
use serde::Deserialize;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Deserialize)]
#[serde(tag = "request", rename_all = "camelCase")]
enum Request {
    /// Random numbers stay the same for the same `sheet`.
    Edit { sheet: String, content: String, environment: Box<Environment> },
    /// New exchange rates; answers whether they were usable.
    Rates { document: Document },
}

thread_local! {
    static SAMPLES: Rc<RandomSampleStore> = Rc::default();
    static RATES: RefCell<Rates> = RefCell::default();
}

/// The reply as JSON, or `{"error": …}`.
pub fn answer(request: &str) -> String {
    match serde_json::from_str::<Request>(request).and_then(reply) {
        Ok(text) => text,
        Err(error) => json!({ "error": error.to_string() }).to_string(),
    }
}

fn reply(request: Request) -> serde_json::Result<String> {
    match request {
        Request::Edit { sheet, content, environment } => draw(&sheet, &content, &environment),
        Request::Rates { document } => {
            let snapshot = Snapshot::received(document);
            if let Some(snapshot) = &snapshot {
                RATES.set(snapshot.table());
            }
            serde_json::to_string(&snapshot.is_some())
        }
    }
}

fn draw(name: &str, content: &str, environment: &Environment) -> serde_json::Result<String> {
    let line_ids: Vec<String> = (0..content.split('\n').count()).map(|i| i.to_string()).collect();
    let sheet: Sheet = serde_json::from_value(json!({
        "id": name,
        "title": "",
        "content": content,
        "lineIds": line_ids,
    }))?;
    let view = RATES.with_borrow(|rates| {
        view(
            &sheet,
            &[],
            environment,
            rates,
            &SAMPLES.with(Rc::clone),
            &WeatherContext::default(),
            &GeoContext::default(),
            Vec::new(),
            Vec::new(),
        )
    });
    serde_json::to_string(&view)
}

/// Memory for a request of `length` bytes, which `numlex_answer` takes back.
#[no_mangle]
pub extern "C" fn numlex_allocate(length: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; length].into_boxed_slice()).cast()
}

/// Answers the request and returns the reply: its address in the upper half
/// and its length in the lower one. `numlex_release` frees it.
///
/// # Safety
/// `request` comes from `numlex_allocate(length)` and is not used again.
#[no_mangle]
pub unsafe extern "C" fn numlex_answer(request: *mut u8, length: usize) -> u64 {
    let request = Box::from_raw(std::ptr::slice_from_raw_parts_mut(request, length));
    let reply = answer(&String::from_utf8_lossy(&request)).into_bytes().into_boxed_slice();
    let length = reply.len() as u64;
    (Box::into_raw(reply).cast::<u8>() as u64) << 32 | length
}

/// # Safety
/// The address and length are those of one reply, released once.
#[no_mangle]
pub unsafe extern "C" fn numlex_release(reply: *mut u8, length: usize) {
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(reply, length)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn ask(request: &str) -> Value {
        serde_json::from_str(&answer(request)).unwrap()
    }

    fn first(content: &str) -> Value {
        let environment = r#"{"today":[2026,1,1],"decimalSeparator":".","groupingSeparator":",",
            "region":"standard","decimalPlaces":2,"showThousands":true,"compact":false}"#;
        ask(&format!(
            r#"{{"request":"edit","sheet":"note","content":"{content}","environment":{environment}}}"#
        ))["rows"][0].clone()
    }

    #[test]
    fn answers_a_sheet_or_says_why_not() {
        assert_eq!(first("1200 * 2")["text"], "2,400");
        assert_eq!(first("text")["text"], Value::Null);
        assert!(ask("{}")["error"].is_string() && ask("")["error"].is_string());
    }

    #[test]
    fn keeps_usable_rates() {
        let rates = |result: &str, euro: f64| {
            ask(&format!(
                r#"{{"request":"rates","document":{{"result":"{result}","base_code":"USD","rates":{{"USD":1,"EUR":{euro}}}}}}}"#
            ))
        };
        assert_eq!(first("100 USD to EUR")["note"]["kind"], "ratesUnavailable");
        assert_eq!(rates("success", 0.5), true);
        assert_eq!(first("100 USD to EUR")["text"], "€50.00");
        assert_eq!(rates("error", 0.9), false);
        assert_eq!(rates("success", -1.0), false);
        assert_eq!(first("100 USD to EUR")["text"], "€50.00");
    }
}
