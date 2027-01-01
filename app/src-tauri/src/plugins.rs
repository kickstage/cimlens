//! What plugins brought, run for the window that asks: exports, checks, commands, and the
//! questions a plugin's own user interface puts to it.

use crate::docs::Doc;
use crate::{write_files, App};
use cimlens::edit::EditState;
use cimlens::plugin::{self, context, detached, Context, Done, Entry, PluginOut, Plugins, Report};
use cimlens::source::Values;
use cimlens::view::{Session, ValidationOut};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock, RwLockReadGuard};
use std::time::Instant;
use tauri::{Emitter, State, WebviewWindow};

/// The plugins the application runs with. They change while it runs: what works with them holds them
/// for as long as it takes, and a plugin comes or goes when nothing does.
pub struct Shared(pub RwLock<Plugins>);

impl Shared {
    pub fn read(&self) -> RwLockReadGuard<'_, Plugins> {
        self.0.read().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl App {
    /// The installed plugins that are switched on in this window's workspace. A workspace that was never
    /// asked starts with all that are installed now, and keeps that.
    pub fn scope(&self, plugins: &Plugins) -> BTreeSet<String> {
        self.workspace.lock().unwrap().plugins.get_or_insert_with(|| plugins.added().into_iter().collect()).clone()
    }

    /// Whether the plugin `id` runs in this window: the parts of CIMlens always, an installed one where the workspace has it switched on.
    pub fn runs(&self, plugins: &Plugins, id: &str) -> bool {
        // A source the application itself was started with is of no plugin.
        id.is_empty() || plugins.standard(id) || self.scope(plugins).contains(id)
    }

    /// Whether what goes by `key` (`plugin/id`, or a plugin's id alone) may run in this window; why not otherwise.
    pub fn allowed(&self, plugins: &Plugins, key: &str) -> Result<(), String> {
        let plugin = key.split('/').next().unwrap_or(key);
        if self.runs(plugins, plugin) {
            return Ok(());
        }
        Err(format!("The plugin \"{plugin}\" is switched off in this workspace (Settings → Plugins)."))
    }
}

/// What the parts of CIMlens bring that the application has a place of its own for: an entry of its menu with what
/// it built around it. Everything else of theirs is listed where an installed plugin's would be.
const PLACED: &[&str] = &["cimxml/files", "differences/models", "rules/run"];

/// What plugins brought besides data sources. `standard` is left on those the application places itself.
pub fn brought(plugins: &Plugins) -> Vec<Entry> {
    let mut all = plugins.entries();
    all.iter_mut().for_each(|e| e.standard = e.standard && PLACED.contains(&e.key.as_str()));
    all
}

#[derive(Serialize)]
pub struct Listed {
    plugins: Vec<PluginOut>,
    entries: Vec<Entry>,
    /// What files may end in for a plugin's format to read them.
    extensions: Vec<String>,
}

/// The plugins that run in this window and what they brought besides data sources.
#[tauri::command]
pub fn plugins_list(app: Doc, plugins: State<Shared>) -> Listed {
    let plugins = plugins.read();
    let scope = app.scope(&plugins);
    let runs = |id: &str| plugins.standard(id) || scope.contains(id);
    Listed {
        plugins: plugins.list().into_iter().filter(|p| runs(&p.id)).collect(),
        entries: brought(&plugins).into_iter().filter(|e| runs(e.key.split('/').next().unwrap_or(&e.key))).collect(),
        extensions: plugins.extensions_of(&runs),
    }
}

/// A step of long work, as the window is told of it (`plugin-step`).
#[derive(Serialize, Clone)]
struct Step<'a> {
    done: usize,
    of: usize,
    step: &'a str,
    found: usize,
}

/// Let a plugin work for the window. `held` says whether the model is held for as long as it takes, as
/// it is for all but checks that look at the model when they need to. Lines about the step at work go
/// to the window as `plugin-progress`, counted steps as `plugin-step`; `notes` takes what the plugin
/// leaves for the user to read afterwards.
/// On a thread of its own: commands run on the async runtime, and a plugin may bring one along.
fn work<T: Send>(
    app: &App,
    window: &WebviewWindow,
    selected: Option<String>,
    held: bool,
    notes: &Mutex<Vec<String>>,
    run: impl FnOnce(Option<&Session>, &Context) -> Result<T, String> + Send,
) -> Result<T, String> {
    let guard = held.then(|| app.session.lock().unwrap());
    let session = match &guard {
        Some(guard) => Some(guard.as_ref().ok_or("No model loaded")?),
        None => None,
    };
    let done = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let progress = |step: &str| {
                    let _ = window.emit_to(window.label(), "plugin-progress", step);
                };
                let report = |said: Report| match said {
                    Report::Step { done, of, step, found } => {
                        let _ = window.emit_to(window.label(), "plugin-step", Step { done, of, step, found });
                    }
                    Report::Note(line) => notes.lock().unwrap().push(line.to_string()),
                };
                let cancelled = || app.cancel.load(Ordering::SeqCst);
                let cx = match session {
                    Some(session) => context(session, selected, &progress),
                    None => detached(&app.session, &progress),
                };
                run(session, &cx.with_inner(&app.library).stoppable(&cancelled).reporting(&report))
            })
            .join()
    });
    done.map_err(|_| "The plugin failed unexpectedly".to_string())?
}

/// Let a plugin work on the window's model, which is held for as long as it takes.
fn with<T: Send>(app: &App, window: &WebviewWindow, selected: Option<String>, run: impl FnOnce(&Session, &Context) -> Result<T, String> + Send) -> Result<T, String> {
    work(app, window, selected, true, &Mutex::new(Vec::new()), |session, cx| run(session.ok_or("No model loaded")?, cx))
}

/// Write what the exporter `key` makes of the model into `dir`. Returns the paths written.
#[tauri::command(async)]
pub fn plugin_export(app: Doc, window: WebviewWindow, plugins: State<Shared>, key: &str, values: Values, selected: Option<String>, dir: &str) -> Result<Vec<String>, String> {
    app.allowed(&plugins.read(), key)?;
    with(&app, &window, selected, |session, cx| {
        let files = plugins.read().export(key, cx, &values)?;
        if files.is_empty() {
            return Err("There is nothing to export".into());
        }
        write_files(session, dir, files)
    })
}

#[derive(Serialize)]
pub struct Checked {
    /// How many findings the check has.
    findings: usize,
    validation: ValidationOut,
    /// What the check left to be read: what it did not run, or cut short, and why.
    notes: Vec<String>,
    /// The user stopped it: the findings are what it had by then.
    stopped: bool,
    seconds: f64,
}

/// Run the check `key`; its findings join the problems list in place of those it had before.
/// One at a time in a window. A check that takes long runs without the model held, and its findings
/// are dropped if the model was replaced meanwhile.
#[tauri::command(async)]
pub fn plugin_check(app: Doc, window: WebviewWindow, plugins: State<Shared>, key: &str, values: Values, selected: Option<String>) -> Result<Checked, String> {
    app.allowed(&plugins.read(), key)?;
    if app.running.swap(true, Ordering::SeqCst) {
        return Err("A check is already running in this window.".into());
    }
    struct Running<'a>(&'a AtomicBool);
    impl Drop for Running<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _running = Running(&app.running);
    app.cancel.store(false, Ordering::SeqCst);
    let clock = Instant::now();
    let generation = app.generation.load(Ordering::SeqCst);
    let notes = Mutex::new(Vec::new());
    let plugins = plugins.read();
    let results = work(&app, &window, selected, !plugins.detached(key), &notes, |_, cx| plugins.check(key, cx, &values))?;
    let findings = results.len();
    let mut guard = app.session.lock().unwrap();
    if app.generation.load(Ordering::SeqCst) != generation {
        return Err("The model changed while the check ran; the findings were dropped.".into());
    }
    let session = guard.as_mut().ok_or("No model loaded")?;
    Ok(Checked { findings, validation: session.set_findings(key, results), notes: notes.into_inner().unwrap(), stopped: app.cancel.load(Ordering::SeqCst), seconds: clock.elapsed().as_secs_f64() })
}

/// Ask the check that runs in the window to stop; it does so after the step at work and keeps what it found.
#[tauri::command]
pub fn plugin_cancel(app: Doc) {
    app.cancel.store(true, Ordering::SeqCst);
}

/// Run the command `key` and make the changes it asks for.
#[tauri::command(async)]
pub fn plugin_command(app: Doc, window: WebviewWindow, plugins: State<Shared>, key: &str, values: Values, selected: Option<String>) -> Result<(Done, EditState), String> {
    app.allowed(&plugins.read(), key)?;
    let outcome = with(&app, &window, selected, |_, cx| plugins.read().command(key, cx, &values))?;
    let mut guard = app.session.lock().unwrap();
    let session = guard.as_mut().ok_or("No model loaded")?;
    let done = plugin::settle(session, outcome)?;
    Ok((done, session.store.edit_state()))
}

/// Write text a plugin's user interface made, such as a drawing, where the user said to save it.
#[tauri::command(async)]
pub fn plugin_save_text(path: &str, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))
}

/// Put a question of a plugin's own user interface to the plugin.
#[tauri::command(async)]
pub fn plugin_call(app: Doc, window: WebviewWindow, plugins: State<Shared>, plugin: &str, method: &str, payload: Option<Value>, selected: Option<String>) -> Result<Value, String> {
    app.allowed(&plugins.read(), plugin)?;
    with(&app, &window, selected, |_, cx| plugins.read().call(plugin, cx, method, payload.unwrap_or(Value::Null)))
}

/// The object with this identifier, as the store numbers it.
#[tauri::command]
pub fn plugin_object(app: Doc, id: &str) -> Option<u32> {
    app.session.lock().unwrap().as_ref()?.store.lookup(id.as_bytes())
}
