//! The workspace of a window: where its data comes from, the changes made to
//! it, the profiles written in the studio and how the window was left. It is
//! what Save writes, into one file (`cimlens::workspace`), and nothing else is
//! written by saving: the loaded files stay as they are.
//!
//! While a workspace has something that its file does not, a draft of it is
//! kept in the app's own folder, so that quitting or a crash loses nothing. A
//! workspace that was never saved lives there alone and comes back with the
//! next start, like the saved ones that were open.

use crate::docs::{self, Doc, Docs};
use crate::plugins::Shared;
use crate::{menu, App, Opened};
use cimlens::diff::ImportReport;
use cimlens::project::Projects;
use cimlens::schema::Schema;
use cimlens::stamp::new_uuid;
use cimlens::store::Store;
use cimlens::view::{Session, Summary};
use cimlens::workspace::{self as file, FileChanges, PathRef, PluginUse, SchemaRef, SourceRef, TabRef, Ui, WorkspaceFile, EXTENSION};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, WebviewWindow};

pub struct Workspace {
    /// The file it is saved in; none while it was never saved.
    pub path: Option<PathBuf>,
    /// The name of its draft in the app's folder.
    pub draft: String,
    pub projects: Projects,
    /// The project the window works on in the studio.
    pub active: Option<String>,
    /// Schema chosen for the loaded model instead of the one its namespace calls for.
    pub picked: Option<String>,
    /// The standard the studio shows while no model is loaded.
    pub base: Option<String>,
    /// Where the model came from, paths in full.
    pub source: Option<SourceRef>,
    /// Changes that belong to the workspace and are not made on the model: it is not loaded yet, or has no place for them.
    pub orphans: Vec<FileChanges>,
    /// The installed plugins that are switched on in this workspace, by id. None until it is asked
    /// for the first time: a new workspace starts with all that are installed then.
    pub plugins: Option<BTreeSet<String>>,
    /// Whether AI clients of the MCP server may read and change the data of this workspace. None
    /// until the user has said: they are asked when a client first wants to.
    pub shared: Option<bool>,
    pub ui: Ui,
    /// Counts what changes besides the model's edits: projects, the schema chosen, the source.
    rev: u64,
    /// `rev` and the revision of the model's edits as the file has them.
    saved: (u64, u64),
    /// The same for the draft.
    drafted: Option<(u64, u64)>,
    /// The model that is loaded next is the one the file was saved with: it counts as saved.
    settle: bool,
    /// The window goes without keeping what is not saved: no draft is written any more.
    dropped: bool,
}

impl Default for Workspace {
    fn default() -> Workspace {
        Workspace {
            path: None,
            draft: new_uuid(),
            projects: Projects::default(),
            active: None,
            picked: None,
            base: None,
            source: None,
            orphans: Vec::new(),
            plugins: None,
            shared: None,
            ui: Ui::default(),
            rev: 0,
            saved: (0, 0),
            drafted: None,
            settle: false,
            dropped: false,
        }
    }
}

impl Workspace {
    /// Something of the workspace changed that is not an edit of the model.
    pub fn touch(&mut self) {
        self.rev += 1;
    }

    /// The project the window works on: the one it chose, else the first there is.
    pub fn active(&self) -> Option<String> {
        self.active.clone().filter(|id| self.projects.get(id).is_some()).or_else(|| self.projects.list().first().map(|p| p.id.clone()))
    }

    /// Whether anything was put into it yet. An empty one takes what is opened next; any other gets a window of its own for that.
    pub fn is_empty(&self) -> bool {
        self.path.is_none() && self.source.is_none() && self.projects.is_empty() && self.orphans.is_empty() && self.base.is_none()
    }

    fn name(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_stem()).map_or_else(|| "Untitled".to_string(), |s| s.to_string_lossy().into_owned())
    }
}

/// The schema a session is read against as things stand: for a model the one chosen or the one
/// its namespace calls for, without a model the standard the studio was opened with.
pub fn schema_now(app: &App, store: &Store, ws: &Workspace) -> Option<Schema> {
    let library = app.library.lock().unwrap();
    let projects = ws.projects.list();
    if store.graphs.is_empty() {
        return ws.base.as_deref().and_then(|id| library.schema_of(id, projects));
    }
    match &ws.picked {
        Some(id) => library.schema_of(id, projects),
        None => library.schema_for(&store.syms, projects),
    }
}

impl App {
    /// Where the workspace stands: its own count and the model's. None while the model is busy.
    fn stand(&self) -> Option<((u64, u64), usize)> {
        let session = self.session.try_lock().ok()?;
        let (revision, changes) = session.as_ref().map_or((0, 0), |s| (s.store.edits.revision(), s.store.edit_state().changes));
        Some(((self.workspace.lock().unwrap().rev, revision), changes))
    }

    /// Whether the workspace holds something its file does not. One that was never saved does
    /// once there is something to save: opening files alone is not that. A busy model counts.
    pub fn dirty(&self) -> bool {
        let Some((stand, changes)) = self.stand() else { return true };
        let ws = self.workspace.lock().unwrap();
        if ws.dropped || stand == ws.saved {
            return false;
        }
        ws.path.is_some() || !ws.projects.is_empty() || !ws.orphans.is_empty() || changes > 0
    }

    pub fn titled(&self) -> bool {
        self.workspace.lock().unwrap().path.is_some()
    }

    /// The window gives up what is not saved.
    pub fn drop_unsaved(&self, handle: &AppHandle) {
        let mut ws = self.workspace.lock().unwrap();
        ws.dropped = true;
        ws.drafted = None;
        remove_draft(handle, &ws.draft);
    }

    /// It stays after all: what is not saved counts again.
    pub fn keep_unsaved(&self) {
        self.workspace.lock().unwrap().dropped = false;
    }
}

#[derive(Serialize)]
pub struct WsOut {
    name: String,
    path: Option<String>,
    untitled: bool,
    dirty: bool,
    /// Nothing was put into it yet.
    empty: bool,
    projects: usize,
    /// Changes kept that the loaded model has no place for.
    orphans: usize,
    base: Option<String>,
    /// Schema chosen for the model by hand.
    picked: Option<String>,
}

pub fn state(app: &App) -> WsOut {
    let dirty = app.dirty();
    let ws = app.workspace.lock().unwrap();
    WsOut {
        name: ws.name(),
        path: ws.path.as_ref().map(|p| p.display().to_string()),
        untitled: ws.path.is_none(),
        dirty,
        empty: ws.is_empty(),
        projects: ws.projects.list().len(),
        orphans: ws.orphans.iter().map(|c| c.forward.len().max(c.reverse.len())).sum(),
        base: ws.base.clone(),
        picked: ws.picked.clone(),
    }
}

#[tauri::command]
pub fn workspace_state(app: Doc) -> WsOut {
    state(&app)
}

/// Make `graphs` the model of the window. The edits of the model that goes, and whatever else the
/// workspace holds for a model, are made again on the new one; what came of that is returned.
pub fn install(app: &App, graphs: Vec<cimlens::build::Input>, source: SourceRef) -> Result<(Summary, Option<ImportReport>), String> {
    let mut guard = app.session.lock().unwrap();
    let mut ws = app.workspace.lock().unwrap();
    let (store, _) = Store::build_from(graphs)?;
    let carried = match guard.as_ref().filter(|old| old.has_model()) {
        Some(old) => file::merged(file::capture(&old.store), &ws.orphans),
        None => std::mem::take(&mut ws.orphans),
    };
    let schema = schema_now(app, &store, &ws);
    let mut session = Session::with_schema(store, schema);
    let mut report = None;
    ws.orphans = Vec::new();
    if !carried.is_empty() {
        let (again, replayed) = file::replay(session, &carried);
        session = again;
        ws.orphans = replayed.orphans;
        report = Some(replayed.report);
    }
    // Another model in a workspace without a file is not the one the user answered for.
    if ws.path.is_none() && ws.source.as_ref().is_some_and(|before| *before != source) {
        ws.shared = None;
    }
    ws.source = Some(source);
    if std::mem::take(&mut ws.settle) {
        ws.saved = (ws.rev, session.store.edits.revision());
    } else {
        ws.touch();
    }
    let summary = session.summary();
    app.generation.fetch_add(1, Ordering::SeqCst);
    // A comparison is with the model that was loaded: it ends with it.
    *app.compared.lock().unwrap() = None;
    *guard = Some(session);
    Ok((summary, report))
}

/// Show the standard `id` with the workspace's projects while no model is loaded.
pub fn bare(app: &App, id: &str) -> Result<Summary, String> {
    let mut guard = app.session.lock().unwrap();
    if guard.as_ref().is_some_and(|s| s.has_model()) {
        return Err("A model is loaded: it is read against the schema chosen for it.".into());
    }
    let mut ws = app.workspace.lock().unwrap();
    let was = ws.base.replace(id.to_string());
    let (store, _) = Store::build_from(Vec::new())?;
    let Some(schema) = schema_now(app, &store, &ws) else {
        ws.base = was;
        return Err(format!("The standard {id} is not installed."));
    };
    if was.as_deref() != Some(id) && ws.path.is_some() {
        ws.touch();
    }
    let session = Session::with_schema(store, Some(schema));
    let summary = session.summary();
    app.generation.fetch_add(1, Ordering::SeqCst);
    *guard = Some(session);
    Ok(summary)
}

/// Open the studio on a standard, without a model.
#[tauri::command(async)]
pub fn workspace_standard(app: Doc, id: &str) -> Result<Summary, String> {
    bare(&app, id)
}

// ---------------------------------------------------------------- what the window shows

fn tab_of(stop: &Value, session: Option<&Session>) -> Option<TabRef> {
    let id = |res: &Value| {
        let s = session?;
        let res = u32::try_from(res.as_u64()?).ok().filter(|&r| (r as usize) < s.store.resource_count())?;
        Some(String::from_utf8_lossy(s.store.id(res)).into_owned())
    };
    if let Some(res) = stop.get("res") {
        id(res).map(|id| TabRef::Object { id })
    } else if let Some(iri) = stop.get("iri").and_then(Value::as_str) {
        Some(TabRef::Def { iri: iri.to_string() })
    } else if stop.get("studio").is_some() {
        Some(TabRef::Studio)
    } else if let Some(class) = stop.get("table").and_then(Value::as_str) {
        Some(TabRef::Table { class: class.to_string() })
    } else if let Some(page) = stop.get("page").and_then(Value::as_str) {
        // Pages of plugins. The file knows the two it always had; a diagram is kept by its identifier, since numbers do not last.
        match page {
            "map/map" => Some(TabRef::Map),
            "diagrams/diagram" => stop.pointer("/state/diagram").and_then(id).map(|id| TabRef::Diagram { id }),
            _ => None,
        }
    } else if stop.get("query").is_some() {
        Some(TabRef::Query)
    } else {
        None
    }
}

fn stop_of(tab: &TabRef, session: Option<&Session>) -> Option<Value> {
    let res = |id: &str| session.and_then(|s| s.store.lookup(id.as_bytes()));
    Some(match tab {
        TabRef::Object { id } => json!({ "res": res(id)? }),
        TabRef::Def { iri } => json!({ "iri": iri }),
        TabRef::Studio => json!({ "studio": true }),
        TabRef::Table { class } => json!({ "table": class }),
        TabRef::Map => json!({ "page": "map/map", "state": null }),
        TabRef::Diagram { id } => json!({ "page": "diagrams/diagram", "state": { "diagram": res(id)? } }),
        TabRef::Query => json!({ "query": true }),
    })
}

/// How the window stands, as it tells it: objects go by the numbers of the loaded model.
#[derive(Deserialize)]
pub struct UiIn {
    mode: String,
    tab: String,
    tabs: Vec<Value>,
    front: usize,
}

#[derive(Serialize, Default)]
pub struct UiOut {
    mode: String,
    tab: String,
    tabs: Vec<Value>,
    front: usize,
}

fn ui_out(ui: &Ui, session: Option<&Session>) -> UiOut {
    // A page whose object is gone leaves its tab out; the one in front moves along.
    let kept: Vec<(usize, Value)> = ui.tabs.iter().enumerate().filter_map(|(i, t)| Some((i, stop_of(t, session)?))).collect();
    let front = kept.iter().position(|(i, _)| *i == ui.front).unwrap_or(0);
    UiOut { mode: ui.mode.clone(), tab: ui.tab.clone(), tabs: kept.into_iter().map(|(_, stop)| stop).collect(), front }
}

/// The window says how it stands, to be kept with the workspace. This alone is no change to save.
#[tauri::command(async)]
pub fn workspace_ui(app: Doc, ui: UiIn) {
    let guard = app.session.lock().unwrap();
    let kept: Vec<(usize, TabRef)> = ui.tabs.iter().enumerate().filter_map(|(i, stop)| Some((i, tab_of(stop, guard.as_ref())?))).collect();
    let front = kept.iter().position(|(i, _)| *i == ui.front).unwrap_or(0);
    app.workspace.lock().unwrap().ui = Ui { mode: ui.mode, tab: ui.tab, tabs: kept.into_iter().map(|(_, t)| t).collect(), front };
}

// ---------------------------------------------------------------- saving

/// The workspace as a file in the folder `beside` would hold it.
fn snapshot(app: &App, handle: &AppHandle, beside: Option<&Path>) -> WorkspaceFile {
    let guard = app.session.lock().unwrap();
    let ws = app.workspace.lock().unwrap();
    let made = guard.as_ref().filter(|s| s.has_model()).map(|s| file::capture(&s.store)).unwrap_or_default();
    let source = ws.source.clone().map(|source| match source {
        SourceRef::Files { paths } => SourceRef::Files { paths: paths.iter().map(|p| PathRef::new(Path::new(&p.abs), beside)).collect() },
        plugin => plugin,
    });
    // The plugins it runs with, each with the version it has now.
    let installed = handle.try_state::<crate::manager::Manager>().map(|m| m.versions()).unwrap_or_default();
    let plugins = ws.plugins.as_ref().map(|on| on.iter().map(|id| PluginUse { id: id.clone(), version: installed.iter().find(|i| &i.0 == id).map(|i| i.1.clone()).unwrap_or_default() }).collect());
    WorkspaceFile {
        plugins,
        ai_clients: ws.shared,
        sources: source.into_iter().collect(),
        schema: SchemaRef { picked: ws.picked.clone(), base: ws.base.clone() },
        projects: ws.projects.list().to_vec(),
        active_project: ws.active(),
        changes: file::merged(made, &ws.orphans),
        ui: ws.ui.clone(),
        ..WorkspaceFile::new(&handle.package_info().version.to_string())
    }
}

/// Save the workspace: into `target`, or where it was saved before. The loaded files are not touched.
#[tauri::command(async)]
pub fn workspace_save(app: Doc, handle: AppHandle, target: Option<String>) -> Result<WsOut, String> {
    let known = app.workspace.lock().unwrap().path.clone();
    let mut path = target.map(PathBuf::from).or(known).ok_or("The workspace has no file yet.")?;
    if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case(EXTENSION)) {
        path.as_mut_os_string().push(format!(".{EXTENSION}"));
    }
    if drafts(&handle).is_some_and(|dir| path.starts_with(dir)) {
        return Err("This folder is the app's own. Choose another place for the workspace.".into());
    }
    // The state the file is written from: what changes while it is written is not saved yet.
    let stand = app.stand().map(|s| s.0);
    file::write(&path, &snapshot(&app, &handle, path.parent()))?;
    {
        let mut ws = app.workspace.lock().unwrap();
        ws.path = Some(path.clone());
        if let Some(stand) = stand {
            ws.saved = stand;
        }
        ws.drafted = None;
        ws.dropped = false;
        remove_draft(&handle, &ws.draft);
    }
    menu::remember(&handle, &[path.display().to_string()]);
    note_windows(&handle);
    Ok(state(&app))
}

// ---------------------------------------------------------------- drafts

pub fn drafts(handle: &AppHandle) -> Option<PathBuf> {
    handle.path().app_data_dir().ok().map(|d| d.join("drafts"))
}

fn draft_file(handle: &AppHandle, id: &str) -> Option<PathBuf> {
    drafts(handle).map(|d| d.join(format!("{id}.{EXTENSION}")))
}

fn remove_draft(handle: &AppHandle, id: &str) {
    if let Some(path) = draft_file(handle, id) {
        let _ = std::fs::remove_file(path);
    }
}

/// A draft: a workspace as it stood, and the file it belongs to if it has one.
#[derive(Serialize, Deserialize)]
struct Draft {
    origin: Option<String>,
    workspace: WorkspaceFile,
}

/// Keep what the workspace of a window holds beyond its file, or let the draft go where there is nothing of the kind.
pub fn keep_draft(app: &App, handle: &AppHandle) {
    let Some((stand, _)) = app.stand() else { return };
    let dirty = app.dirty();
    let (id, origin, wanted, fresh) = {
        let ws = app.workspace.lock().unwrap();
        // A workspace without a file is nowhere else: it is kept whole. One with a file only while it differs from it.
        let wanted = !ws.dropped && if ws.path.is_some() { dirty } else { !ws.is_empty() };
        (ws.draft.clone(), ws.path.as_ref().map(|p| p.display().to_string()), wanted, ws.drafted != Some(stand))
    };
    let Some(path) = draft_file(handle, &id) else { return };
    if !wanted {
        let _ = std::fs::remove_file(path);
        app.workspace.lock().unwrap().drafted = None;
        return;
    }
    if !fresh && path.is_file() {
        return;
    }
    let draft = Draft { origin, workspace: snapshot(app, handle, None) };
    if let Ok(bytes) = serde_json::to_vec(&draft) {
        if file::write_whole(&path, &bytes).is_ok() {
            app.workspace.lock().unwrap().drafted = Some(stand);
        }
    }
}

/// The window changed something: its draft follows. Called a moment after the change, not with every keystroke.
#[tauri::command(async)]
pub fn workspace_draft(app: Doc, handle: AppHandle) {
    keep_draft(&app, &handle);
    note_windows(&handle);
}

/// What was open, to open it again at the next start.
#[derive(Serialize, Deserialize, Default)]
struct Windows {
    windows: Vec<Kept>,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    path: Option<String>,
    draft: Option<String>,
}

fn windows_file(handle: &AppHandle) -> Option<PathBuf> {
    handle.path().app_data_dir().ok().map(|d| d.join("session.json"))
}

/// Note which workspaces are open. Not while the app quits: the windows going then are the ones to come back.
pub fn note_windows(handle: &AppHandle) {
    let docs = handle.state::<Docs>();
    if docs.quitting() {
        return;
    }
    write_windows(handle);
}

pub fn write_windows(handle: &AppHandle) {
    let Some(target) = windows_file(handle) else { return };
    let windows: Vec<Kept> = handle
        .state::<Docs>()
        .all()
        .iter()
        .filter_map(|(_, app)| {
            let ws = app.workspace.lock().unwrap();
            let draft = draft_file(handle, &ws.draft).filter(|f| f.is_file()).map(|_| ws.draft.clone());
            let path = ws.path.as_ref().map(|p| p.display().to_string());
            (path.is_some() || draft.is_some()).then_some(Kept { path, draft })
        })
        .collect();
    if let Ok(bytes) = serde_json::to_vec_pretty(&Windows { windows }) {
        let _ = file::write_whole(&target, &bytes);
    }
}

/// What to open at the start, a window each: the workspaces that were open when the app was left, as drafts where
/// they held more than their files. Drafts nothing names any more are cleared away.
pub fn to_restore(handle: &AppHandle) -> Vec<String> {
    let kept: Windows = windows_file(handle).and_then(|f| std::fs::read(f).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let mut out = Vec::new();
    let mut named = Vec::new();
    for k in kept.windows {
        let draft = k.draft.as_deref().and_then(|id| draft_file(handle, id)).filter(|f| f.is_file());
        match (draft, k.path) {
            (Some(draft), _) => {
                named.push(draft.clone());
                out.push(draft.display().to_string());
            }
            (None, Some(path)) if Path::new(&path).is_file() => out.push(path),
            _ => {}
        }
    }
    if let Some(dir) = drafts(handle) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if !named.contains(&entry.path()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    out
}

// ---------------------------------------------------------------- opening

/// A data source whose form is to come up, with what the workspace kept for it.
#[derive(Serialize)]
pub struct Ask {
    id: String,
    title: String,
    values: cimlens::source::Values,
}

#[derive(Serialize)]
pub struct WsOpened {
    state: WsOut,
    /// The model, where the workspace has files and they were found.
    opened: Option<Opened>,
    /// The schema alone, where the workspace has no data.
    bare: Option<Summary>,
    /// Files of the workspace that are not where it says, nor beside it.
    missing: Vec<String>,
    /// The data comes from a source that asks first.
    ask: Option<Ask>,
    /// What the workspace cannot get its model without, in words for the user.
    needs: Option<String>,
    ui: UiOut,
}

/// Where a file to open goes: `here`, or `elsewhere` when another window has it or was opened for it.
#[tauri::command(async)]
pub fn workspace_route(app: Doc, handle: AppHandle, window: WebviewWindow, paths: Vec<String>) -> Result<&'static str, String> {
    let is_workspace = |p: &String| Path::new(p).extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION));
    if let [one] = paths.as_slice() {
        if is_workspace(one) {
            let wanted = Path::new(one).canonicalize().unwrap_or_else(|_| PathBuf::from(one));
            let docs = handle.state::<Docs>();
            let open = docs.all().into_iter().find(|(_, doc)| doc.workspace.lock().unwrap().path.as_ref().is_some_and(|p| p.canonicalize().unwrap_or_else(|_| p.clone()) == wanted));
            if let Some((label, _)) = open {
                if label != window.label() {
                    if let Some(other) = handle.get_webview_window(&label) {
                        let _ = other.set_focus();
                    }
                    return Ok("elsewhere");
                }
                return Err("This workspace is open in this window.".into());
            }
        }
    } else if paths.iter().any(is_workspace) {
        // Several workspaces, or one among files: a window each.
        for p in &paths {
            docs::new_window(&handle, Some(&window), vec![p.clone()])?;
        }
        return Ok("elsewhere");
    }
    let taken = {
        let ws = app.workspace.lock().unwrap();
        if paths.iter().any(is_workspace) {
            !ws.is_empty()
        } else {
            ws.source.is_some()
        }
    };
    if taken {
        docs::new_window(&handle, Some(&window), paths)?;
        return Ok("elsewhere");
    }
    Ok("here")
}

/// Open a workspace file in this window, which holds nothing yet. Its files are loaded and its changes made on them again.
#[tauri::command(async)]
pub fn workspace_open(app: Doc, handle: AppHandle, plugins: tauri::State<Shared>, path: String) -> Result<WsOpened, String> {
    if !app.workspace.lock().unwrap().is_empty() {
        return Err("This window has a workspace already.".into());
    }
    let at = PathBuf::from(&path);
    let drafted = drafts(&handle).is_some_and(|dir| at.starts_with(dir));
    let (origin, read) = if drafted {
        let bytes = std::fs::read(&at).map_err(|e| format!("{}: {e}", at.display()))?;
        let draft: Draft = serde_json::from_slice(&bytes).map_err(|e| format!("The draft could not be read: {e}"))?;
        (draft.origin.map(PathBuf::from), draft.workspace)
    } else {
        (Some(at.clone()), file::read(&at)?)
    };
    let beside = origin.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
    let plugins = plugins.read();
    let source = read.sources.into_iter().next().map(|s| s.cleaned(plugins.sources()));
    // Plugins the workspace was saved with that are not on this computer.
    let absent: Vec<String> = read.plugins.iter().flatten().filter(|p| !plugins.has(&p.id)).map(|p| if p.version.is_empty() { p.id.clone() } else { format!("{} {}", p.id, p.version) }).collect();
    {
        let mut ws = app.workspace.lock().unwrap();
        *ws = Workspace {
            path: origin.clone(),
            plugins: read.plugins.map(|list| list.into_iter().map(|p| p.id).collect()),
            // The answer is kept with a workspace that has a file; without one it held for the window that went.
            shared: origin.as_ref().and(read.ai_clients),
            projects: Projects::new(read.projects),
            active: read.active_project,
            picked: read.schema.picked,
            base: read.schema.base,
            orphans: read.changes,
            ui: read.ui,
            ..Workspace::default()
        };
        if drafted {
            // It held more than its file, or had none: it is not saved.
            ws.draft = at.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(new_uuid);
            ws.rev = 1;
        } else {
            ws.settle = true;
        }
        // Without data the studio shows the standard the workspace names, else the one its project is written against.
        if ws.base.is_none() {
            let library = app.library.lock().unwrap();
            ws.base = ws.active().and_then(|id| ws.projects.get(&id).and_then(|p| library.base_of(p)));
        }
    }
    let mut out = WsOpened { state: state(&app), opened: None, bare: None, missing: Vec::new(), ask: None, needs: None, ui: UiOut::default() };
    match source {
        Some(SourceRef::Files { paths }) => {
            let found: Vec<PathBuf> = paths.iter().map(|p| p.resolve(beside.as_deref())).collect();
            out.missing = found.iter().filter(|p| !p.exists()).map(|p| p.display().to_string()).collect();
            // Kept also where files are missing: the workspace still says where its data was.
            app.workspace.lock().unwrap().source = Some(SourceRef::Files { paths: found.iter().map(|p| PathRef::new(p, None)).collect() });
            if out.missing.is_empty() {
                out.opened = Some(crate::open_files(&app, &plugins, found.iter().map(|p| p.display().to_string()).collect())?);
            }
        }
        Some(SourceRef::Plugin { plugin, source, title, values }) => {
            app.workspace.lock().unwrap().source = Some(SourceRef::Plugin { plugin: plugin.clone(), source: source.clone(), title: title.clone(), values: values.clone() });
            if plugins.sources().get(&source).is_some() && plugins.sources().owner(&source).is_none_or(|owner| app.runs(&plugins, owner)) {
                out.ask = Some(Ask { id: source, title, values });
            } else {
                // Its plugin is switched off or gone: the rest of the workspace opens, and says what it waits for.
                let which = if plugin.is_empty() { format!("the data source \"{source}\"") } else { format!("the plugin \"{plugin}\"") };
                out.needs = Some(format!("This workspace gets its model{} through {which}, which is not installed or is switched off.\n\nWhat the workspace holds besides is kept. Install or switch on the plugin under Settings → Plugins and open the workspace again.", if title.is_empty() { String::new() } else { format!(" ({title})") }));
            }
        }
        None => {}
    }
    if out.opened.is_none() {
        // No model yet: the next one loaded is the one the file was saved with.
        let base = app.workspace.lock().unwrap().base.clone();
        out.bare = base.and_then(|id| bare(&app, &id).ok());
        let mut ws = app.workspace.lock().unwrap();
        if !drafted && out.ask.is_none() && out.needs.is_none() && out.missing.is_empty() {
            ws.settle = false;
            ws.saved = (ws.rev, 0);
        }
    }
    if out.needs.is_none() && !absent.is_empty() {
        out.needs = Some(format!(
            "This workspace was saved with {} that {} not installed on this computer:\n\n{}\n\nEverything else of the workspace is there. Install {} under Settings → Plugins to have what {} with it.",
            if absent.len() == 1 { "a plugin" } else { "plugins" },
            if absent.len() == 1 { "is" } else { "are" },
            absent.join("\n"),
            if absent.len() == 1 { "it" } else { "them" },
            if absent.len() == 1 { "it brings" } else { "they bring" }
        ));
    }
    {
        let guard = app.session.lock().unwrap();
        out.ui = ui_out(&app.workspace.lock().unwrap().ui, guard.as_ref());
    }
    if let Some(origin) = origin.filter(|_| !drafted) {
        menu::remember(&handle, &[origin.display().to_string()]);
    }
    out.state = state(&app);
    note_windows(&handle);
    Ok(out)
}

/// Another window with the same workspace, not saved anywhere: what it holds is a copy of this one's.
#[tauri::command(async)]
pub fn workspace_duplicate(app: Doc, handle: AppHandle, window: WebviewWindow) -> Result<(), String> {
    let id = new_uuid();
    let path = draft_file(&handle, &id).ok_or("No folder to keep the copy in")?;
    let draft = Draft { origin: None, workspace: snapshot(&app, &handle, None) };
    file::write_whole(&path, &serde_json::to_vec(&draft).map_err(|e| e.to_string())?)?;
    docs::new_window(&handle, Some(&window), vec![path.display().to_string()])
}

/// Changes the workspace keeps that the loaded model has no place for: let them go.
#[tauri::command(async)]
pub fn workspace_forget_orphans(app: Doc) -> WsOut {
    {
        let mut ws = app.workspace.lock().unwrap();
        if !ws.orphans.is_empty() {
            ws.orphans.clear();
            ws.touch();
        }
    }
    state(&app)
}

/// The changes kept without a place, for looking at: the file, the object and what was to become of it.
#[tauri::command(async)]
pub fn workspace_orphans(app: Doc) -> Vec<(String, String, String)> {
    let ws = app.workspace.lock().unwrap();
    let said = |v: &cimlens::diff::Value| match v {
        cimlens::diff::Value::Literal(v) | cimlens::diff::Value::Resource(v) => v.clone(),
    };
    let mut out = Vec::new();
    for c in &ws.orphans {
        out.extend(c.forward.iter().map(|s| (c.file.clone(), s.subject.clone(), format!("{} = {}", cimlens::names::local(&s.pred), said(&s.value)))));
        out.extend(
            c.reverse
                .iter()
                .filter(|r| !c.forward.iter().any(|f| f.subject == r.subject && f.pred == r.pred))
                .map(|s| (c.file.clone(), s.subject.clone(), format!("{} removed", cimlens::names::local(&s.pred)))),
        );
    }
    out
}
