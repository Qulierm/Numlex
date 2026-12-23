#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use numlex_shell::{Request, Shell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
#[cfg(target_os = "macos")]
use tauri::menu::{Menu, SubmenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

#[tauri::command(async)]
fn request(
    request: Request,
    shell: State<Shell>,
    window: WebviewWindow,
) -> Result<serde_json::Value, String> {
    let changes_library = request.changes_library();
    let answer = shell.call(request)?;
    if changes_library {
        for other in sheet_windows(window.app_handle()) {
            if other.label() != window.label() {
                let _ = other.eval("window.__numlexChanged?.()");
            }
        }
    }
    Ok(answer)
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("only https links open".into());
    }
    let status = if cfg!(target_os = "macos") {
        Command::new("open").arg(&url).status()
    } else if cfg!(target_os = "windows") {
        // Not `cmd /C start`, which would run what follows an `&` in the address.
        Command::new("rundll32").args(["url.dll,FileProtocolHandler", &url]).status()
    } else {
        Command::new("xdg-open").arg(&url).status()
    };
    status.map(|_| ()).map_err(|error| error.to_string())
}

#[cfg(target_os = "macos")]
const DARK_ICON: &[u8] = include_bytes!("../icons/app-icon-dark-mac.png");
#[cfg(target_os = "macos")]
const LIGHT_ICON: &[u8] = include_bytes!("../icons/app-icon-light-mac.png");
#[cfg(not(target_os = "macos"))]
const DARK_ICON: &[u8] = include_bytes!("../icons/app-icon-dark.png");
#[cfg(not(target_os = "macos"))]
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

struct QuickDrag {
    start_x: i32,
    start_y: i32,
    last_guides: Option<(i32, i32, u32, u32)>,
    last_state: Option<(bool, bool, String)>,
}

struct QuickState {
    data_dir: PathBuf,
    placement: Mutex<String>,
    drag: Mutex<Option<QuickDrag>>,
}

const QUICK_SNAP_THRESHOLD: f64 = 12.0;

fn is_quick_window(label: &str) -> bool {
    label == "quick" || label == "quick-guides"
}

fn hide_guides(app: &AppHandle) {
    if let Some(guides) = app.get_webview_window("quick-guides") {
        let _ = guides.hide();
    }
}

#[cfg(target_os = "macos")]
fn order_guides_below(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(guides) = handle.get_webview_window("quick-guides") else { return };
        let Some(quick) = handle.get_webview_window("quick") else { return };
        if let (Ok(g_ptr), Ok(q_ptr)) = (guides.ns_window(), quick.ns_window()) {
            let g = g_ptr as *mut objc2::runtime::AnyObject;
            let q = q_ptr as *mut objc2::runtime::AnyObject;
            unsafe {
                let num: isize = objc2::msg_send![q, windowNumber];
                // NSWindowOrderingMode::Below = -1.
                let _: () = objc2::msg_send![g, orderWindow: -1isize, relativeTo: num];
            }
        }
    });
}

fn monitor_for_point(app: &AppHandle, quick: &WebviewWindow, cx: i32, cy: i32) -> Option<tauri::Monitor> {
    if let Ok(monitors) = app.available_monitors() {
        for monitor in monitors {
            let p = monitor.position();
            let s = monitor.size();
            if cx >= p.x && cx < p.x + s.width as i32 && cy >= p.y && cy < p.y + s.height as i32 {
                return Some(monitor);
            }
        }
    }
    quick.current_monitor().ok().flatten().or_else(|| app.primary_monitor().ok().flatten())
}

const QUICK_ICON: &[u8] = include_bytes!("../icons/quick-template.png");

fn quick_position_path(app: &AppHandle, state: &QuickState) -> PathBuf {
    let _ = app;
    state.data_dir.join("quick-position.json")
}

fn read_quick_position(app: &AppHandle, state: &QuickState) -> Option<(i32, i32)> {
    let text = std::fs::read_to_string(quick_position_path(app, state)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some((
        value.get("x")?.as_i64()? as i32,
        value.get("y")?.as_i64()? as i32,
    ))
}

fn save_quick_position(app: &AppHandle, state: &QuickState, position: PhysicalPosition<i32>) {
    if state.placement.lock().map(|value| value.as_str() != "remembered").unwrap_or(true) {
        return;
    }
    let body = serde_json::json!({ "x": position.x, "y": position.y });
    if let Ok(text) = serde_json::to_string(&body) {
        let _ = std::fs::write(quick_position_path(app, state), text);
    }
}

fn fits_a_screen(
    at: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    areas: &[(PhysicalPosition<i32>, PhysicalSize<u32>)],
) -> bool {
    let inside = |at: i32, length: u32, start: i32, room: u32| {
        at >= start && i64::from(at) + i64::from(length) <= i64::from(start) + i64::from(room)
    };
    areas.iter().any(|(start, room)| {
        inside(at.x, size.width, start.x, room.width) && inside(at.y, size.height, start.y, room.height)
    })
}

fn place_quick(app: &AppHandle, state: &QuickState) -> Result<(), String> {
    let Some(window) = app.get_webview_window("quick") else {
        return Ok(());
    };
    let centered = state
        .placement
        .lock()
        .map(|value| value.as_str() == "centered")
        .unwrap_or(true);
    if !centered {
        let size = window.outer_size().map_err(|error| error.to_string())?;
        let areas: Vec<_> = app
            .available_monitors()
            .unwrap_or_default()
            .iter()
            .map(|monitor| (monitor.work_area().position, monitor.work_area().size))
            .collect();
        // The display it was left on may be gone.
        if let Some((x, y)) = read_quick_position(app, state)
            .filter(|&(x, y)| fits_a_screen(PhysicalPosition::new(x, y), size, &areas))
        {
            window
                .set_position(PhysicalPosition::new(x, y))
                .map_err(|error| error.to_string())?;
            return Ok(());
        }
    }
    let monitor = window
        .current_monitor()
        .map_err(|error| error.to_string())?
        .or_else(|| app.primary_monitor().ok().flatten());
    if let Some(monitor) = monitor {
        let size = window.outer_size().map_err(|error| error.to_string())?;
        let work = monitor.work_area();
        let x = work.position.x + (work.size.width as i32 - size.width as i32) / 2;
        let y = work.position.y + (work.size.height as i32 - size.height as i32) / 2;
        window
            .set_position(PhysicalPosition::new(x, y))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn show_quick(app: &AppHandle) {
    let state = app.state::<QuickState>();
    let Some(window) = app.get_webview_window("quick") else {
        return;
    };
    let _ = place_quick(app, &state);
    let _ = window.show();
    let _ = window.set_focus();
    let _ = window.eval("window.__quickOpened?.()");
}

fn hide_quick_window(app: &AppHandle, state: &QuickState) {
    if let Ok(mut drag) = state.drag.lock() {
        *drag = None;
    }
    hide_guides(app);
    if let Some(window) = app.get_webview_window("quick") {
        if window.is_visible().unwrap_or(false) {
            if let Ok(position) = window.outer_position() {
                save_quick_position(app, state, position);
            }
            let _ = window.hide();
        }
    }
}

fn hide_quick(app: &AppHandle) {
    let state = app.state::<QuickState>();
    hide_quick_window(app, &state);
}

fn toggle_quick(app: &AppHandle) {
    let state = app.state::<QuickState>();
    let visible = app
        .get_webview_window("quick")
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false);
    if visible {
        hide_quick_window(app, &state);
    } else {
        drop(state);
        show_quick(app);
    }
}

#[tauri::command(rename_all = "camelCase")]
fn configure_quick(
    app: AppHandle,
    state: State<QuickState>,
    menu_bar_icon: bool,
    shortcut: String,
    placement: String,
    labels: HashMap<String, String>,
) -> Result<bool, String> {
    *state.placement.lock().map_err(|error| error.to_string())? = placement;
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    let mut registered = false;
    if !shortcut.trim().is_empty() {
        registered = shortcuts
            .on_shortcut(shortcut.trim(), |app, _, event| {
                if event.state == ShortcutState::Pressed {
                    toggle_quick(app);
                }
            })
            .is_ok();
    }
    let _ = app.remove_tray_by_id("quick");
    if menu_bar_icon {
        let open = MenuItemBuilder::with_id(
            "quick-open",
            label(&labels, "quick-open", "Quick Calculator"),
        )
        .build(&app)
        .map_err(|error| error.to_string())?;
        let show = MenuItemBuilder::with_id(
            "quick-show",
            label(&labels, "quick-show", "Show Numlex"),
        )
        .build(&app)
        .map_err(|error| error.to_string())?;
        let quit = MenuItemBuilder::with_id(
            "quick-quit",
            label(&labels, "quick-quit", "Quit Numlex"),
        )
        .build(&app)
        .map_err(|error| error.to_string())?;
        let menu = MenuBuilder::new(&app)
            .item(&open)
            .item(&show)
            .separator()
            .item(&quit)
            .build()
            .map_err(|error| error.to_string())?;
        let icon = tauri::image::Image::from_bytes(QUICK_ICON)
            .map_err(|error| error.to_string())?;
        TrayIconBuilder::with_id("quick")
            .icon_templated(icon)
            .tooltip("Numlex")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    toggle_quick(tray.app_handle());
                }
            })
            .build(&app)
            .map_err(|error| error.to_string())?;
    }
    Ok(registered)
}

#[tauri::command]
fn hide_quick_command(app: AppHandle) {
    hide_quick(&app);
}

#[tauri::command]
fn begin_quick_drag(app: AppHandle, state: State<QuickState>) {
    let Some(quick) = app.get_webview_window("quick") else { return };
    let Ok(pos) = quick.outer_position() else { return };
    if let Ok(mut drag) = state.drag.lock() {
        *drag = Some(QuickDrag {
            start_x: pos.x,
            start_y: pos.y,
            last_guides: None,
            last_state: None,
        });
    }
}

#[tauri::command]
fn move_quick_drag(app: AppHandle, state: State<QuickState>, dx: f64, dy: f64, color: String) {
    let Some(quick) = app.get_webview_window("quick") else { return };
    let (start_x, start_y, prev_guides, prev_state) = {
        let Ok(guard) = state.drag.lock() else { return };
        let Some(drag) = guard.as_ref() else { return };
        (drag.start_x, drag.start_y, drag.last_guides, drag.last_state.clone())
    };
    let scale = quick.scale_factor().unwrap_or(1.0);
    let size = quick.outer_size().unwrap_or(PhysicalSize::new(600, 60));
    let proposed_x = start_x + (dx * scale).round() as i32;
    let proposed_y = start_y + (dy * scale).round() as i32;
    let center_pt_x = proposed_x + size.width as i32 / 2;
    let center_pt_y = proposed_y + size.height as i32 / 2;

    let Some(monitor) = monitor_for_point(&app, &quick, center_pt_x, center_pt_y) else {
        let _ = quick.set_position(PhysicalPosition::new(proposed_x, proposed_y));
        return;
    };
    let work = monitor.work_area();
    let centered_x = work.position.x + (work.size.width as i32 - size.width as i32) / 2;
    let centered_y = work.position.y + (work.size.height as i32 - size.height as i32) / 2;
    let threshold = (QUICK_SNAP_THRESHOLD * scale).round() as i32;
    let snap_x = (proposed_x - centered_x).abs() <= threshold;
    let snap_y = (proposed_y - centered_y).abs() <= threshold;
    let final_x = if snap_x { centered_x } else { proposed_x };
    let final_y = if snap_y { centered_y } else { proposed_y };
    let _ = quick.set_position(PhysicalPosition::new(final_x, final_y));

    if let Some(guides) = app.get_webview_window("quick-guides") {
        let rect = (work.position.x, work.position.y, work.size.width, work.size.height);
        if prev_guides != Some(rect) {
            let _ = guides.set_position(work.position);
            let _ = guides.set_size(work.size);
        }
        let next_state = (snap_x, snap_y, color.clone());
        if prev_state.as_ref() != Some(&next_state) {
            let encoded = serde_json::to_string(&color).unwrap_or_else(|_| "\"#99ceff\"".into());
            let _ = guides.eval(format!("window.__setGuides?.({snap_x}, {snap_y}, {encoded})"));
        }
        let was_visible = guides.is_visible().unwrap_or(false);
        if !was_visible {
            let _ = guides.show();
            #[cfg(target_os = "macos")]
            order_guides_below(&app);
        }
        if let Ok(mut guard) = state.drag.lock() {
            if let Some(drag) = guard.as_mut() {
                drag.last_guides = Some(rect);
                drag.last_state = Some(next_state);
            }
        }
    }
}

#[tauri::command]
fn end_quick_drag(app: AppHandle, state: State<QuickState>) {
    if let Ok(mut drag) = state.drag.lock() {
        *drag = None;
    }
    hide_guides(&app);
}

static NEXT_WINDOW: AtomicUsize = AtomicUsize::new(1);

/// Every window with sheets, so all but the quick calculator and its guides.
fn sheet_windows(app: &AppHandle) -> Vec<WebviewWindow> {
    app.webview_windows()
        .into_values()
        .filter(|window| !is_quick_window(window.label()))
        .collect()
}

fn front_window(app: &AppHandle) -> Option<WebviewWindow> {
    let mut windows = sheet_windows(app);
    let focused = windows.iter().position(|window| window.is_focused().unwrap_or(false));
    match focused {
        Some(at) => Some(windows.swap_remove(at)),
        None => windows.pop(),
    }
}

/// Another window like the first one.
#[tauri::command(async)]
fn new_window(app: AppHandle) -> Result<(), String> {
    let front = front_window(&app);
    let mut config = app.config().app.windows.first().cloned().ok_or("no window is configured")?;
    if app.get_webview_window(&config.label).is_some() {
        config.label = format!("sheet-{}", NEXT_WINDOW.fetch_add(1, Ordering::Relaxed));
    }
    let window = WebviewWindowBuilder::from_config(&app, &config)
        .and_then(|builder| builder.build())
        .map_err(|error| error.to_string())?;
    if let Some(at) = front.and_then(|front| front.outer_position().ok()) {
        let step = (28.0 * window.scale_factor().unwrap_or(1.0)) as i32;
        let _ = window.set_position(PhysicalPosition::new(at.x + step, at.y + step));
    }
    Ok(())
}

/// Windows cannot open a window from an event handler on the same thread.
fn open_window_soon(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(error) = new_window(app) {
            eprintln!("The window could not be opened: {error}");
        }
    });
}

fn show_sheets(app: &AppHandle) {
    match front_window(app) {
        Some(window) => {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
        None => open_window_soon(app),
    }
}

#[tauri::command]
fn print_main(window: tauri::WebviewWindow) -> Result<(), String> {
    window.print().map_err(|error| error.to_string())
}

#[derive(serde::Serialize)]
struct UpdateInfo {
    available: bool,
    version: String,
    url: Option<String>,
    current: String,
}

fn version_parts(version: &str) -> Vec<u64> {
    version
        .trim()
        .trim_start_matches('v')
        .split('.')
        .map(|part| part.split(['-', '+']).next().and_then(|n| n.parse().ok()).unwrap_or(0))
        .collect()
}

#[tauri::command(async)]
fn check_updates() -> Result<UpdateInfo, String> {
    let endpoint = std::env::var("NUMLEX_UPDATE_URL")
        .ok()
        .filter(|url| url.starts_with("https://"))
        .unwrap_or_else(|| "https://numlex.tech/desktop/latest.json".into());
    let response = ureq::get(&endpoint)
        .timeout(std::time::Duration::from_secs(8))
        .call()
        .map_err(|error| error.to_string())?;
    let text = response.into_string().map_err(|error| error.to_string())?;
    let manifest: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let version = manifest
        .get("version")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "the update feed has no version".to_owned())?;
    let url = manifest
        .get("url")
        .and_then(|value| value.as_str())
        .filter(|value| value.starts_with("https://"))
        .map(str::to_owned);
    let current = env!("CARGO_PKG_VERSION").to_owned();
    Ok(UpdateInfo {
        available: version_parts(version) > version_parts(&current),
        version: version.to_owned(),
        url,
        current,
    })
}

/// The name without the characters the system does not allow in files.
fn safe_file_name(name: &str, is_windows: bool) -> String {
    let is_allowed = |c: char| {
        !(c.is_control() || "/\\:".contains(c) || (is_windows && "<>\"|?*".contains(c)))
    };
    // The window cuts titles to 120 characters and adds the extension.
    name.chars().map(|c| if is_allowed(c) { c } else { '-' }).take(130).collect()
}

#[tauri::command(async)]
fn prepare_drag_file(name: String, content: String) -> Result<String, String> {
    let base = std::env::temp_dir().join("numlex-drag");
    let safe = safe_file_name(&name, cfg!(target_os = "windows"));
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_nanos())
        .unwrap_or(0);
    let directory = base.join(stamp.to_string());
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let path = directory.join(safe);
    std::fs::write(&path, content).map_err(|error| error.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command(async)]
fn remove_drag_file(path: String) -> Result<(), String> {
    let base = std::env::temp_dir().join("numlex-drag");
    let path = PathBuf::from(path);
    if path.starts_with(&base) {
        let _ = std::fs::remove_file(&path);
        if let Some(parent) = path.parent() {
            if parent != base && parent.starts_with(&base) {
                let _ = std::fs::remove_dir(parent);
            }
        }
    }
    Ok(())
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
        .set_file_name(safe_file_name(&name, cfg!(target_os = "windows")))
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

#[cfg(target_os = "macos")]
fn build_menu(app: &AppHandle, labels: &HashMap<String, String>) -> tauri::Result<Menu<tauri::Wry>> {
    let item = |id: &str, default: &str| {
        MenuItemBuilder::with_id(id, label(labels, id, default)).build(app)
    };
    let new_sheet = item("new-sheet", "New Sheet")?;
    let new_window = item("new-window", "New Window")?;
    let import_sheet = item("import-sheet", "Import Sheet (.nlx)")?;
    let export_sheet = item("export-sheet", "Export Sheet (.nlx)")?;
    let export_pdf = item("export-pdf", "Export Sheet as PDF…")?;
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
        .item(&export_pdf)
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
        .close_window()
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
    #[cfg(target_os = "macos")]
    {
        let menu = build_menu(&app, &labels).map_err(|error| error.to_string())?;
        app.set_menu(menu).map(|_| ()).map_err(|error| error.to_string())?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (labels, app);
    }
    Ok(())
}

fn main() {
    let mut builder = tauri::Builder::default();
    // Two processes would replace each other's store.json. Test runs with
    // their own data directory stay separate. This plugin has to come first.
    if data_directory().is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| show_sheets(app)));
    }
    builder
        .on_menu_event(|app, event| {
            let id = event.id().0.as_str();
            // The tray menu is handled here too: a handler of the tray icon
            // would stay registered every time the icon is made again.
            match id {
                "quit" | "quick-quit" => return app.exit(0),
                "quick-open" => return show_quick(app),
                "quick-show" => return show_sheets(app),
                _ => {}
            }
            let script = format!("window.__numlexMenu?.({id:?})");
            match front_window(app) {
                Some(window) => drop(window.eval(&script)),
                None => open_window_soon(app),
            }
        })
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_drag::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_filter(|label| !is_quick_window(label))
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            request,
            open_url,
            set_app_icon,
            new_window,
            set_menu_labels,
            configure_quick,
            hide_quick_command,
            begin_quick_drag,
            move_quick_drag,
            end_quick_drag,
            print_main,
            check_updates,
            prepare_drag_file,
            remove_drag_file,
            pick_sheet_file,
            save_sheet_file
        ])
        .setup(|app| {
            let directory = data_directory().map_or_else(|| app.path().app_data_dir(), Ok)?;
            app.manage(Shell::start(directory.clone()));
            app.manage(QuickState {
                data_dir: directory,
                placement: Mutex::new("remembered".into()),
                drag: Mutex::new(None),
            });
            #[cfg(target_os = "macos")]
            {
                let menu = build_menu(&app.handle(), &HashMap::new())?;
                app.set_menu(menu)?;
            }
            let _ = WebviewWindowBuilder::new(
                app,
                "quick",
                WebviewUrl::App("quick.html".into()),
            )
            .title("Quick Calculator")
            .inner_size(600.0, 60.0)
            .resizable(false)
            .decorations(false)
            .transparent(true)
            // On Windows the shadow comes with a native frame, which shows as a
            // white backing around the rounded panel.
            .shadow(cfg!(target_os = "macos"))
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .build()?;
            let guides = WebviewWindowBuilder::new(
                app,
                "quick-guides",
                WebviewUrl::App("quick-guides.html".into()),
            )
            .title("Quick Guides")
            .inner_size(600.0, 400.0)
            .resizable(false)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focusable(false)
            .focused(false)
            .visible(false)
            .build()?;
            let _ = guides.set_ignore_cursor_events(true);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the window could not be created")
        .run(|app, event| match event {
            RunEvent::Exit => app.state::<Shell>().flush(),
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { has_visible_windows: false, .. } => show_sheets(app),
            // The hidden quick calculator would keep the app running with
            // nothing to bring it back. macOS has the Dock for that.
            RunEvent::WindowEvent { event: WindowEvent::Destroyed, .. }
                if !cfg!(target_os = "macos")
                    && sheet_windows(app).is_empty()
                    && app.tray_by_id("quick").is_none() =>
            {
                app.exit(0);
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quick_calculator_opens_only_on_a_screen() {
        let screens = [
            (PhysicalPosition::new(0, 25), PhysicalSize::new(1440, 875)),
            (PhysicalPosition::new(-1920, 0), PhysicalSize::new(1920, 1080)),
        ];
        let fits = |x, y, screens: &[_]| fits_a_screen(PhysicalPosition::new(x, y), PhysicalSize::new(600, 60), screens);
        assert!(fits(100, 100, &screens));
        assert!(fits(-1500, 900, &screens));
        assert!(!fits(-1500, 900, &screens[..1]));
        assert!(!fits(1000, 100, &screens));
        assert!(!fits(0, 0, &[]));
    }

    #[test]
    fn file_names_fit_the_system() {
        assert_eq!(safe_file_name("rent? \"a/b\".nlx", true), "rent- -a-b-.nlx");
        assert_eq!(safe_file_name("rent?.nlx", false), "rent?.nlx");
        assert!(safe_file_name(&format!("{}.nlx", "a".repeat(120)), true).ends_with(".nlx"));
    }
}
