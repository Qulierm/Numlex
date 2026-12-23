//! Looks for a new version, downloads it and puts it in place of this one.

use numlex_shell::{Request, Shell};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use tauri::async_runtime::{self, JoinHandle};
use tauri::ipc::Channel;
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};
use tauri_plugin_window_state::{AppHandleExt, StateFlags};

const MANIFEST: &str = "https://numlex.tech/desktop/latest.json";

#[derive(Serialize, Debug, PartialEq)]
pub struct UpdateInfo {
    available: bool,
    /// This copy can replace itself. The others get the link.
    installable: bool,
    version: String,
    url: Option<String>,
    current: String,
}

/// How a download goes on, as the window is told.
#[derive(Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum Progress {
    Loaded { percent: u64 },
    Ready,
    Failed { error: String },
}

#[derive(Default)]
pub struct Updates(Mutex<Download>);

#[derive(Default)]
struct Download {
    task: Option<JoinHandle<()>>,
    /// A package whose signature is right.
    ready: Option<(Update, Vec<u8>)>,
}

/// The manifest can come from this computer in debug builds, to test an update.
fn manifest_url() -> String {
    std::env::var("NUMLEX_UPDATE_URL")
        .ok()
        .filter(|url| {
            url.starts_with("https://")
                || (cfg!(debug_assertions) && url.starts_with("http://127.0.0.1:"))
        })
        .unwrap_or_else(|| MANIFEST.into())
}

fn version_parts(version: &str) -> Vec<u64> {
    version
        .trim()
        .trim_start_matches('v')
        .split('.')
        .map(|part| part.split(['-', '+']).next().and_then(|n| n.parse().ok()).unwrap_or(0))
        .collect()
}

/// The manifest key of the package that replaces the program at `exe`, or
/// `None` for a copy that the user has to replace.
fn package_key(bundle: Option<BundleType>, exe: &Path) -> Option<String> {
    let system = match bundle? {
        // macOS runs a new download from a hidden read-only place until it is moved.
        BundleType::App | BundleType::Dmg => {
            let path = exe.to_string_lossy();
            let is_app = path.contains(".app/Contents/MacOS/") && !path.contains("/AppTranslocation/");
            is_app.then_some(("darwin", "app"))
        }
        // The portable program is the installed one, only without its uninstaller.
        BundleType::Nsis => exe.with_file_name("uninstall.exe").exists().then_some(("windows", "nsis")),
        BundleType::AppImage => Some(("linux", "appimage")),
        BundleType::Deb => Some(("linux", "deb")),
        _ => None,
    };
    system.map(|(system, bundle)| format!("{system}-{}-{bundle}", std::env::consts::ARCH))
}

fn read_manifest(text: &str, current: &str, package: Option<&str>) -> Result<UpdateInfo, String> {
    let manifest: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let version = manifest["version"]
        .as_str()
        .map(str::trim)
        .filter(|version| !version.is_empty())
        .ok_or("the update feed has no version")?;
    Ok(UpdateInfo {
        available: version_parts(version) > version_parts(current),
        installable: package.is_some_and(|key| manifest["platforms"][key].is_object()),
        version: version.to_owned(),
        url: manifest["url"].as_str().filter(|url| url.starts_with("https://")).map(str::to_owned),
        current: current.to_owned(),
    })
}

/// Builds without a public key cannot check a package, so they do not install any.
fn has_key(app: &AppHandle) -> bool {
    let updater = app.config().plugins.0.get("updater");
    updater.and_then(|updater| updater["pubkey"].as_str()).is_some_and(|key| !key.is_empty())
}

#[tauri::command(async)]
pub fn check_updates(app: AppHandle) -> Result<UpdateInfo, String> {
    let response = ureq::get(&manifest_url())
        .timeout(Duration::from_secs(8))
        .call()
        .map_err(|error| error.to_string())?;
    let text = response.into_string().map_err(|error| error.to_string())?;
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let package = package_key(bundle_type(), &exe).filter(|_| has_key(&app));
    read_manifest(&text, &app.package_info().version.to_string(), package.as_deref())
}

async fn download(app: &AppHandle, progress: &Channel<Progress>) -> Result<(Update, Vec<u8>), String> {
    let url = manifest_url().parse().map_err(|_| "the update address is wrong")?;
    let exiting = app.clone();
    let update = app
        .updater_builder()
        .endpoints(vec![url])
        .map_err(|error| error.to_string())?
        // Only for silence on the line: a slow download may take its time.
        .configure_client(|client| {
            client.connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(30))
        })
        .on_before_exit(move || exiting.cleanup_before_exit())
        .build()
        .map_err(|error| error.to_string())?
        .check()
        .await
        .map_err(|error| error.to_string())?
        .ok_or("there is no newer version")?;
    let mut loaded = 0;
    let mut shown = 0;
    let package = update
        .download(
            |chunk, total| {
                loaded += chunk as u64;
                let percent = total.map_or(0, |total| (loaded * 100 / total.max(1)).min(100));
                if percent != shown {
                    shown = percent;
                    let _ = progress.send(Progress::Loaded { percent });
                }
            },
            || {},
        )
        .await
        .map_err(|error| error.to_string())?;
    Ok((update, package))
}

/// Starts the download. `progress` hears how it goes and ends.
#[tauri::command]
pub fn download_update(app: AppHandle, updates: State<Updates>, progress: Channel<Progress>) -> Result<(), String> {
    let mut current = updates.0.lock().unwrap();
    if current.task.is_some() {
        return Err("an update is already being downloaded".into());
    }
    current.ready = None;
    current.task = Some(async_runtime::spawn(async move {
        let result = download(&app, &progress).await;
        let updates = app.state::<Updates>();
        let mut current = updates.0.lock().unwrap();
        current.task = None;
        let _ = progress.send(match result {
            Ok(ready) => {
                current.ready = Some(ready);
                Progress::Ready
            }
            Err(error) => Progress::Failed { error },
        });
    }));
    Ok(())
}

#[tauri::command]
pub fn cancel_update(updates: State<Updates>) {
    let mut current = updates.0.lock().unwrap();
    current.ready = None;
    if let Some(task) = current.task.take() {
        task.abort();
    }
}

/// Installs the downloaded package and starts the new version. On Windows the
/// installer does the second part, after this process has ended.
#[tauri::command(async)]
pub fn install_update(app: AppHandle, updates: State<Updates>, shell: State<Shell>) -> Result<(), String> {
    let (update, package) = updates.0.lock().unwrap().ready.take().ok_or("no update is ready")?;
    shell.call(Request::Written)?;
    let _ = app.save_window_state(StateFlags::all());
    update.install(package).map_err(|error| error.to_string())?;
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"{
        "version": "6.10.0",
        "url": "https://github.com/Qulierm/Numlex/releases/tag/6.10.0",
        "platforms": { "windows-x86_64-nsis": { "url": "https://example.com/setup.exe", "signature": "abc" } }
    }"#;

    #[test]
    fn a_newer_version_is_offered() {
        let key = Some("windows-x86_64-nsis");
        let info = read_manifest(FEED, "6.9.2", key).unwrap();
        assert!(info.available && info.installable);
        assert_eq!(info.version, "6.10.0");
        assert!(!read_manifest(FEED, "6.10.0", key).unwrap().available);
        assert!(!read_manifest(FEED, "7.0.0", key).unwrap().available);
    }

    #[test]
    fn a_copy_without_a_package_gets_the_link() {
        for key in [None, Some("linux-x86_64-deb")] {
            let info = read_manifest(FEED, "6.9.2", key).unwrap();
            assert!(info.available && !info.installable);
            assert!(info.url.is_some());
        }
        // The feed of 6.0.3 and older.
        let old = r#"{ "version": "6.10.0", "url": "http://example.com" }"#;
        let info = read_manifest(old, "6.9.2", Some("windows-x86_64-nsis")).unwrap();
        assert!(info.available && !info.installable && info.url.is_none());
    }

    #[test]
    fn a_broken_feed_is_an_error() {
        for text in ["", "[]", "{}", r#"{ "version": " " }"#, r#"{ "version": 6 }"#] {
            assert!(read_manifest(text, "6.0.0", None).is_err(), "{text}");
        }
    }

    #[test]
    fn only_installed_copies_replace_themselves() {
        let app = |path: &str| package_key(Some(BundleType::App), Path::new(path)).is_some();
        assert!(app("/Applications/Numlex Desktop.app/Contents/MacOS/numlex-desktop"));
        assert!(!app("/private/var/folders/x/AppTranslocation/1/d/Numlex Desktop.app/Contents/MacOS/numlex-desktop"));
        assert!(!app("/code/target/debug/numlex-desktop"));

        let directory = std::env::temp_dir().join(format!("numlex-portable-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let exe = directory.join("numlex-desktop.exe");
        assert_eq!(package_key(Some(BundleType::Nsis), &exe), None);
        std::fs::write(directory.join("uninstall.exe"), "").unwrap();
        assert!(package_key(Some(BundleType::Nsis), &exe).is_some());
        std::fs::remove_dir_all(&directory).unwrap();
        assert_eq!(package_key(None, &exe), None);
    }
}
