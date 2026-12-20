#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use numlex_shell::{Request, Shell};
use std::path::PathBuf;
use tauri::{Manager, RunEvent, State};

#[tauri::command(async)]
fn request(request: Request, shell: State<Shell>) -> Result<serde_json::Value, String> {
    shell.call(request)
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

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![request])
        .setup(|app| {
            let directory = data_directory().map_or_else(|| app.path().app_data_dir(), Ok)?;
            app.manage(Shell::start(directory));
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
