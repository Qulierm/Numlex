#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use numlex_shell::{Request, Shell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder};

#[tauri::command(async)]
fn request(request: Request, shell: State<Shell>) -> Result<serde_json::Value, String> {
    shell.call(request)
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("only https links open".into());
    }
    let status = if cfg!(target_os = "macos") {
        Command::new("open").arg(&url).status()
    } else if cfg!(target_os = "windows") {
        Command::new("cmd").args(["/C", "start", "", &url]).status()
    } else {
        Command::new("xdg-open").arg(&url).status()
    };
    status.map(|_| ()).map_err(|error| error.to_string())
}

const DARK_ICON: &[u8] = include_bytes!("../icons/app-icon-dark.png");
const LIGHT_ICON: &[u8] = include_bytes!("../icons/app-icon-light.png");

#[tauri::command]
fn set_app_icon(light: bool, app: tauri::AppHandle) -> Result<(), String> {
    let bytes = if light { LIGHT_ICON } else { DARK_ICON };
    #[cfg(target_os = "macos")]
    {
        use objc2::AnyThread;
        use objc2_app_kit::{NSApplication, NSImage};
        use objc2_foundation::NSData;
        let bytes = bytes.to_vec();
        app.run_on_main_thread(move || {
            let Some(mtm) = objc2::MainThreadMarker::new() else { return };
            let data = unsafe {
                NSData::dataWithBytes_length(bytes.as_ptr().cast(), bytes.len() as _)
            };
            if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
                let application = NSApplication::sharedApplication(mtm);
                unsafe { application.setApplicationIconImage(Some(&image)) };
            }
        })
        .map_err(|error| error.to_string())?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        let image = tauri::image::Image::from_bytes(bytes).map_err(|error| error.to_string())?;
        for window in app.webview_windows().values() {
            window.set_icon(image.clone()).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

static NEXT_WINDOW: AtomicUsize = AtomicUsize::new(1);

#[tauri::command]
fn new_window(app: tauri::AppHandle) -> Result<(), String> {
    let number = NEXT_WINDOW.fetch_add(1, Ordering::Relaxed);
    WebviewWindowBuilder::new(
        &app,
        format!("sheet-{number}"),
        WebviewUrl::App("index.html".into()),
    )
    .title("Numlex")
    .inner_size(900.0, 620.0)
    .min_inner_size(720.0, 360.0)
    .build()
    .map(|_| ())
    .map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn pick_sheet_file() -> Result<Option<serde_json::Value>, String> {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Numlex sheet", &["nlx", "json"])
        .pick_file()
    else {
        return Ok(None);
    };
    let content = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "sheet.nlx".into());
    Ok(Some(serde_json::json!({ "name": name, "content": content })))
}

#[tauri::command(async)]
fn save_sheet_file(name: String, content: String) -> Result<Option<String>, String> {
    let Some(mut path) = rfd::FileDialog::new()
        .set_file_name(&name)
        .add_filter("Numlex sheet", &["nlx"])
        .save_file()
    else {
        return Ok(None);
    };
    if path.extension().is_none() {
        path.set_extension("nlx");
    }
    std::fs::write(&path, content).map_err(|error| error.to_string())?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// `--data-dir <dir>` or `NUMLEX_DATA_DIR` keeps test runs away from the
/// user's sheets.
fn data_directory() -> Option<PathBuf> {
    let mut arguments = std::env::args_os().skip_while(|argument| argument != "--data-dir");
    arguments
        .nth(1)
        .or_else(|| std::env::var_os("NUMLEX_DATA_DIR"))
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

fn label(labels: &HashMap<String, String>, key: &str, default: &str) -> String {
    labels.get(key).cloned().unwrap_or_else(|| default.to_owned())
}

fn build_menu(app: &AppHandle, labels: &HashMap<String, String>) -> tauri::Result<Menu<tauri::Wry>> {
    let item = |id: &str, default: &str| {
        MenuItemBuilder::with_id(id, label(labels, id, default)).build(app)
    };
    let new_sheet = item("new-sheet", "New Sheet")?;
    let new_window = item("new-window", "New Window")?;
    let import_sheet = item("import-sheet", "Import Sheet (.nlx)")?;
    let export_sheet = item("export-sheet", "Export Sheet (.nlx)")?;
    let print_sheet = item("print-sheet", "Print…")?;
    let settings = item("settings", "Settings")?;
    let delete_sheet = item("delete-sheet", "Delete Sheet")?;
    let add_subtotal = item("add-subtotal", "Add Subtotal")?;
    let add_grand_total = item("add-grand-total", "Add Grand Total")?;
    let recalculate = item("recalculate", "Recalculate Dynamic Values")?;
    let minimal_mode = item("minimal-mode", "Minimal Mode")?;

    let application = SubmenuBuilder::new(
        app,
        label(labels, "menu-application", "Numlex"),
    )
    .about(None)
    .separator()
    .hide()
    .hide_others()
    .show_all()
    .separator()
    .quit()
    .build()?;
    let file = SubmenuBuilder::new(app, label(labels, "menu-file", "File"))
        .item(&new_sheet)
        .item(&new_window)
        .separator()
        .item(&import_sheet)
        .item(&export_sheet)
        .item(&print_sheet)
        .separator()
        .item(&settings)
        .separator()
        .item(&delete_sheet)
        .build()?;
    let edit = SubmenuBuilder::new(app, label(labels, "menu-edit", "Edit"))
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let format = SubmenuBuilder::new(app, label(labels, "menu-format", "Format"))
        .item(&add_subtotal)
        .item(&add_grand_total)
        .separator()
        .item(&recalculate)
        .build()?;
    let view = SubmenuBuilder::new(app, label(labels, "menu-view", "View"))
        .item(&minimal_mode)
        .build()?;
    let window = SubmenuBuilder::new(app, label(labels, "menu-window", "Window"))
        .minimize()
        .build()?;
    MenuBuilder::new(app)
        .item(&application)
        .item(&file)
        .item(&edit)
        .item(&format)
        .item(&view)
        .item(&window)
        .build()
}

#[tauri::command]
fn set_menu_labels(
    labels: HashMap<String, String>,
    app: AppHandle,
) -> Result<(), String> {
    let menu = build_menu(&app, &labels).map_err(|error| error.to_string())?;
    app.set_menu(menu).map(|_| ()).map_err(|error| error.to_string())
}

fn main() {
    tauri::Builder::default()
        .on_menu_event(|app, event| {
            let id = event.id().0.as_str();
            if id == "quit" {
                app.exit(0);
                return;
            }
            let script = format!("window.__numlexMenu?.({id:?})");
            for window in app.webview_windows().values() {
                if window.is_focused().unwrap_or(false) {
                    let _ = window.eval(&script);
                    return;
                }
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.eval(&script);
            }
        })
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .invoke_handler(tauri::generate_handler![
            request,
            open_url,
            set_app_icon,
            new_window,
            set_menu_labels,
            pick_sheet_file,
            save_sheet_file
        ])
        .setup(|app| {
            let directory = data_directory().map_or_else(|| app.path().app_data_dir(), Ok)?;
            app.manage(Shell::start(directory));
            let menu = build_menu(&app.handle(), &HashMap::new())?;
            app.set_menu(menu)?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the window could not be created")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<Shell>().flush();
            }
        });
}
