//! Who made the app, and new versions of it. A new version is looked for at the
//! address in the configuration (`plugins.updater`), downloaded on request and put
//! in place when the app restarts, after every window has settled what becomes of
//! its edits. The request names the version that asks and nothing else.

use crate::docs;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

pub(crate) const MAKER: &str = "Kickstage";
/// The company by its registered name, for the copyright line.
const MAKER_LEGAL: &str = "Kick Stage d.o.o.";
const MAKER_SITE: &str = "https://kickstage.com";

/// What is known about a newer version while the app runs.
#[derive(Default)]
pub struct Updates {
    found: Mutex<Option<Update>>,
    /// The downloaded version, signature checked, waiting for the restart.
    package: Mutex<Option<Vec<u8>>>,
    /// The app is quitting to put the download in place and start again.
    restarting: AtomicBool,
}

#[derive(Serialize, Clone)]
pub struct Found {
    version: String,
    notes: String,
}

#[derive(Serialize)]
pub struct About {
    name: String,
    version: String,
    maker: &'static str,
    legal: &'static str,
    site: &'static str,
    /// Whether a new version is looked for when the app starts.
    auto: bool,
    found: Option<Found>,
    /// The new version is downloaded and waits for the restart.
    ready: bool,
}

fn found_of(update: &Update) -> Found {
    Found { version: update.version.clone(), notes: update.body.clone().unwrap_or_default() }
}

/// Present while the user does not want the app to look for new versions by itself.
fn off_file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("updates-off"))
}

fn auto(app: &AppHandle) -> bool {
    !off_file(app).is_some_and(|f| f.exists())
}

async fn look(app: &AppHandle) -> Result<Option<Found>, String> {
    let failed = |e: tauri_plugin_updater::Error| format!("Could not look for updates: {e}");
    let updater = app.updater_builder().timeout(Duration::from_secs(20)).build().map_err(failed)?;
    let update = updater.check().await.map_err(failed)?;
    let found = update.as_ref().map(found_of);
    let updates = app.state::<Updates>();
    // A download of the version found before stays good; one of an older version does not.
    let mut known = updates.found.lock().unwrap();
    if known.as_ref().map(|u| &u.version) != update.as_ref().map(|u| &u.version) {
        *updates.package.lock().unwrap() = None;
    }
    *known = update;
    Ok(found)
}

/// Look once after the start, quietly: a window says so when there is a new version.
pub fn look_at_start(app: &AppHandle) {
    // A development build is never the one to replace.
    if cfg!(debug_assertions) || !auto(app) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(Some(found)) = look(&app).await {
            let _ = app.emit("update-found", found);
        }
    });
}

#[tauri::command]
pub fn about(app: AppHandle, updates: State<Updates>) -> About {
    let info = app.package_info();
    About {
        name: info.name.clone(),
        version: info.version.to_string(),
        maker: MAKER,
        legal: MAKER_LEGAL,
        site: MAKER_SITE,
        auto: auto(&app),
        found: updates.found.lock().unwrap().as_ref().map(found_of),
        ready: updates.package.lock().unwrap().is_some(),
    }
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Option<Found>, String> {
    look(&app).await
}

/// Fetch the version found and check its signature. Nothing is replaced yet.
#[tauri::command]
pub async fn update_download(app: AppHandle) -> Result<(), String> {
    let update = app.state::<Updates>().found.lock().unwrap().clone().ok_or("There is no new version to download")?;
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| format!("Could not download the update: {e}"))?;
    *app.state::<Updates>().package.lock().unwrap() = Some(bytes);
    Ok(())
}

/// Quit to put the download in place. Windows with something to lose ask first, as on any quit.
#[tauri::command]
pub fn update_restart(app: AppHandle, updates: State<Updates>) {
    updates.restarting.store(true, Ordering::SeqCst);
    docs::ask_quit(&app, true);
}

#[tauri::command]
pub fn update_auto(app: AppHandle, on: bool) -> Result<(), String> {
    let file = off_file(&app).ok_or("There is no folder to keep the setting in")?;
    if on {
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    } else {
        file.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::write(&file, "")).map_err(|e| e.to_string())
    }
}

/// The maker's website, in the browser. The address is fixed: the window cannot open another.
#[tauri::command]
pub fn open_site() -> Result<(), String> {
    open::that_detached(MAKER_SITE).map_err(|e| e.to_string())
}

/// Quitting was called off: the download waits for another restart.
pub fn stay(app: &AppHandle) {
    app.state::<Updates>().restarting.store(false, Ordering::SeqCst);
}

/// Every window agreed to quit. Leaves the app, with the new version in its place if that is what the quit was for.
pub fn leave(app: &AppHandle) {
    let updates = app.state::<Updates>();
    if updates.restarting.load(Ordering::SeqCst) {
        let update = updates.found.lock().unwrap().clone();
        let package = updates.package.lock().unwrap().take();
        if let (Some(update), Some(package)) = (update, package) {
            // On Windows the installer takes over here and ends the app itself.
            if update.install(package).is_ok() {
                app.restart();
            }
        }
    }
    app.exit(0);
}
