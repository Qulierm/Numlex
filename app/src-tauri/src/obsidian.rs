//! Puts the Obsidian plugin, which the app carries inside, into the user's vaults.

use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

type Files = &'static [(&'static str, &'static [u8])];

/// The files of the plugin. Empty when it was not built before the app.
const PLUGIN: Files = include!(concat!(env!("OUT_DIR"), "/plugin.rs"));

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum PluginState {
    Missing,
    Outdated,
    Current,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Vault {
    id: String,
    name: String,
    path: PathBuf,
    state: PluginState,
    /// Obsidian runs the plugin. Turning it on is left to the user there.
    enabled: bool,
}

/// Where Obsidian keeps its list of vaults, also as a Flatpak or Snap.
fn vault_lists(app: &AppHandle) -> Vec<PathBuf> {
    if let Some(path) = std::env::var_os("NUMLEX_OBSIDIAN_LIST") {
        return vec![path.into()];
    }
    let mut lists: Vec<PathBuf> = app.path().config_dir().into_iter().collect();
    if cfg!(target_os = "linux") {
        if let Ok(home) = app.path().home_dir() {
            lists.push(home.join(".var/app/md.obsidian.Obsidian/config"));
            lists.push(home.join("snap/obsidian/current/.config"));
        }
    }
    lists.into_iter().map(|directory| directory.join("obsidian/obsidian.json")).collect()
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn version(manifest: &Value) -> Vec<u64> {
    manifest["version"].as_str().unwrap_or("").split('.').map(|part| part.parse().unwrap_or(0)).collect()
}

fn plugin_directory(vault: &Path) -> PathBuf {
    vault.join(".obsidian/plugins/numlex")
}

/// Compares the files too: a build can change without a new version.
fn state(directory: &Path, plugin: Files) -> PluginState {
    let Some(installed) = read_json(&directory.join("manifest.json")) else {
        return PluginState::Missing;
    };
    let own = plugin.iter().find(|(name, _)| *name == "manifest.json");
    let own = own.and_then(|(_, bytes)| serde_json::from_slice(bytes).ok()).unwrap_or(Value::Null);
    let is_same = || plugin.iter().all(|(name, bytes)| fs::read(directory.join(name)).is_ok_and(|file| file == *bytes));
    if version(&installed) > version(&own) || is_same() {
        PluginState::Current
    } else {
        PluginState::Outdated
    }
}

/// The vaults that Obsidian knows and that are still there.
fn find_vaults(lists: &[PathBuf], plugin: Files) -> Vec<Vault> {
    let mut vaults: Vec<Vault> = Vec::new();
    for list in lists.iter().filter_map(|path| read_json(path)) {
        for (id, entry) in list["vaults"].as_object().into_iter().flatten() {
            let Some(path) = entry["path"].as_str().map(PathBuf::from) else { continue };
            if !path.join(".obsidian").is_dir() || vaults.iter().any(|vault| vault.path == path) {
                continue;
            }
            let enabled = read_json(&path.join(".obsidian/community-plugins.json"))
                .is_some_and(|list| list.as_array().is_some_and(|ids| ids.iter().any(|id| id == "numlex")));
            vaults.push(Vault {
                id: id.clone(),
                name: path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into(),
                state: state(&plugin_directory(&path), plugin),
                enabled,
                path,
            });
        }
    }
    vaults.sort_by_key(|vault| vault.name.to_lowercase());
    vaults
}

/// Replaces each file in one step and leaves the settings of the plugin alone.
fn install(vault: &Path, plugin: Files) -> std::io::Result<()> {
    let directory = plugin_directory(vault);
    fs::create_dir_all(&directory)?;
    for (name, bytes) in plugin {
        let temporary = directory.join(format!("{name}.new"));
        let written = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, directory.join(name)));
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written?;
    }
    Ok(())
}

/// Nothing when this build has no plugin inside.
#[tauri::command(async)]
pub fn obsidian_vaults(app: AppHandle) -> Option<Vec<Vault>> {
    (!PLUGIN.is_empty()).then(|| find_vaults(&vault_lists(&app), PLUGIN))
}

/// The page names a vault by its ID, so it cannot make up a place to write to.
#[tauri::command(async)]
pub fn install_obsidian_plugin(app: AppHandle, id: String) -> Result<(), String> {
    if PLUGIN.is_empty() {
        return Err("This build has no plugin".into());
    }
    let vaults = find_vaults(&vault_lists(&app), PLUGIN);
    let vault = vaults.iter().find(|vault| vault.id == id).ok_or("The vault is gone")?;
    if vault.state == PluginState::Current {
        return Ok(());
    }
    install(&vault.path, PLUGIN).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const OLD: Files = &[("main.js", b"old"), ("styles.css", b""), ("manifest.json", br#"{"version":"0.1.0"}"#)];
    const REBUILT: Files = &[("main.js", b"new"), ("styles.css", b""), ("manifest.json", br#"{"version":"0.1.0"}"#)];
    const NEWER: Files = &[("main.js", b"newer"), ("styles.css", b""), ("manifest.json", br#"{"version":"0.10.0"}"#)];

    /// A directory with one vault, "Notes", and a list that also names a lost one.
    fn setup(name: &str) -> (PathBuf, Vec<PathBuf>) {
        let root = std::env::temp_dir().join(format!("numlex-obsidian-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let vault = root.join("Notes");
        fs::create_dir_all(vault.join(".obsidian")).unwrap();
        let list = root.join("obsidian.json");
        let vaults = json!({ "vaults": { "a": { "path": vault }, "b": { "path": root.join("Lost") }, "c": {} } });
        fs::write(&list, vaults.to_string()).unwrap();
        let lists = vec![root.join("missing.json"), list.clone(), list];
        (root, lists)
    }

    #[test]
    fn finds_each_vault_once_and_leaves_out_lost_ones() {
        let (root, lists) = setup("find");
        let found = find_vaults(&lists, OLD);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id.as_str(), found[0].name.as_str()), ("a", "Notes"));
        assert_eq!((&found[0].state, found[0].enabled), (&PluginState::Missing, false));
        fs::write(&lists[1], "damaged").unwrap();
        assert!(find_vaults(&lists, OLD).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_plugin_inside_is_whole() {
        if let Some((name, manifest)) = PLUGIN.last() {
            let manifest: Value = serde_json::from_slice(manifest).unwrap();
            assert_eq!((*name, &manifest["id"]), ("manifest.json", &json!("numlex")));
            assert!(PLUGIN.len() == 3 && version(&manifest) > vec![0]);
        }
    }

    #[test]
    fn installs_and_updates_without_touching_other_files() {
        let (root, lists) = setup("install");
        let vault = root.join("Notes");
        let directory = plugin_directory(&vault);
        install(&vault, OLD).unwrap();
        fs::write(directory.join("data.json"), "settings").unwrap();
        fs::write(vault.join(".obsidian/community-plugins.json"), r#"["numlex"]"#).unwrap();
        let found = find_vaults(&lists, OLD);
        assert_eq!((&found[0].state, found[0].enabled), (&PluginState::Current, true));

        assert_eq!(state(&directory, REBUILT), PluginState::Outdated);
        assert_eq!(state(&directory, NEWER), PluginState::Outdated);
        install(&vault, NEWER).unwrap();
        assert_eq!(state(&directory, NEWER), PluginState::Current);
        assert_eq!(state(&directory, OLD), PluginState::Current, "a newer plugin stays");
        assert_eq!(fs::read(directory.join("data.json")).unwrap(), b"settings");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 4);
        fs::remove_dir_all(root).unwrap();
    }
}
