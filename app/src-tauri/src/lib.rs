//! The desktop application. `run` starts it with the plugins it should have,
//! so that a build of its own can add some: data sources, exports, checks,
//! commands (`cimlens::plugin`).

// A step that fails hands the session back (`cimlens::structure`), so the error is as large as the result.
#![allow(clippy::result_large_err)]

use cimlens::diff::{self, FileOut, ImportReport};
use cimlens::edit::{ChangeOut, EditState};
use cimlens::input;
use cimlens::names::file_name;
use cimlens::plugin::{context, File, Plugin, Plugins};
use cimlens::source::{SourceOut, Values};
use cimlens::stamp::{new_uuid, now_utc};
use cimlens::standards::{self, Entry, Library, Manifest};
use cimlens::view::{ClassOut, DefOut, ObjectOut, RowsOut, SearchOut, Session, Summary, ValidationOut, ViewId};
use cimlens::workspace::{PathRef, SourceRef};
use docs::{Doc, Docs};
use plugins::Shared;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Instant;
use tauri::{Emitter, Manager};

mod compare;
mod docs;
mod help;
mod manager;
mod mcp;
mod menu;
mod plugins;
mod query;
mod structure;
mod studio;
mod table;
mod timing;
mod update;
mod workspace;

/// What one window has: its model and what goes on around it. `docs` keeps one per window.
struct App {
    session: Mutex<Option<Session>>,
    /// Schemas and rule sets: bundled, downloaded or added by the user. Shared by all windows.
    library: Arc<Mutex<Library>>,
    /// Paths the window opens when it is ready: from the command line, or the copy it was made for.
    initial: Mutex<Vec<String>>,
    /// Where the data comes from, what was changed, the profiles of the studio: what Save writes.
    workspace: Mutex<workspace::Workspace>,
    /// Counts models: a check that outlives its model must not report into the next one.
    generation: AtomicU64,
    /// One check of a plugin at a time; `cancel` asks it to stop after the step at work.
    running: AtomicBool,
    cancel: AtomicBool,
    /// The table of a class this window has on show.
    shown: table::Shown,
    /// The answer to the query this window asked last.
    asked: query::Asked,
    /// The model this window's is being compared with.
    compared: Mutex<Option<cimlens::compare::Comparison>>,
    /// The window agreed to close or quit, with its workspace saved or without.
    leaving: AtomicBool,
}

#[derive(Serialize)]
struct Opened {
    summary: Summary,
    load_ms: f64,
    paths: Vec<String>,
    /// What came of making the workspace's changes on the model again, where it had some.
    replayed: Option<ImportReport>,
    /// Set when the model came from a data source and not from `paths`.
    origin: Option<Origin>,
}

fn view(name: &str) -> Result<ViewId, String> {
    ViewId::parse(name).ok_or_else(|| format!("unknown view {name}"))
}

#[tauri::command]
fn initial_paths(app: Doc) -> Vec<String> {
    app.initial.lock().unwrap().clone()
}

/// Where a model that was not read from files came from.
#[derive(Serialize, Clone)]
struct Origin {
    source: String,
    title: String,
    /// What the source said about the load.
    notes: Vec<String>,
}

/// The plugins that are part of CIMlens and always there. CIMXML is first: folders are its to read.
fn standard(server: &cimlens_mcp::Mcp) -> Vec<Box<dyn Plugin>> {
    vec![
        Box::new(cimlens_cimxml::Cimxml),
        Box::new(cimlens_differences::Differences),
        Box::new(cimlens_rules::Rules),
        Box::new(cimlens_query::Query),
        Box::new(cimlens_diagrams::Diagrams),
        Box::new(cimlens_map::Map),
        Box::new(cimlens_curves::Curves),
        Box::new(cimlens_regions::Regions),
        Box::new(server.clone()),
    ]
}

/// Load files as the model of the window. What the workspace holds for a model is made on it again.
/// Every file is read by the plugin whose format claims it: CIMXML and archives of it by the one that is part of CIMlens.
fn open_files(app: &App, plugins: &Plugins, paths: Vec<String>) -> Result<Opened, String> {
    let clock = Instant::now();
    let files: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let scope = app.scope(plugins);
    let graphs = plugins.open_with(&files, &|id| plugins.standard(id) || scope.contains(id), &|_| {})?;
    if graphs.is_empty() {
        return Err("No files CIMlens can read were found".into());
    }
    let source = SourceRef::Files { paths: files.iter().map(|p| PathRef::new(&std::path::absolute(p).unwrap_or_else(|_| p.clone()), None)).collect() };
    let (summary, replayed) = workspace::install(app, graphs, source)?;
    let load_ms = clock.elapsed().as_secs_f64() * 1e3;
    Ok(Opened { summary, load_ms, paths, replayed, origin: None })
}

#[tauri::command(async)]
fn open(app: Doc, handle: tauri::AppHandle, plugins: tauri::State<Shared>, paths: Vec<String>) -> Result<Opened, String> {
    let opened = open_files(&app, &plugins.read(), paths)?;
    menu::remember(&handle, &opened.paths);
    Ok(opened)
}

/// The data sources this build offers besides files.
#[tauri::command]
fn sources_list(app: Doc, plugins: tauri::State<Shared>) -> Vec<SourceOut> {
    let plugins = plugins.read();
    let registry = plugins.sources();
    registry.list().into_iter().filter(|s| registry.owner(&s.id).is_none_or(|owner| app.runs(&plugins, owner))).collect()
}

/// Load a model from a data source. The workspace notes the source and what was entered for it, secrets left out.
#[tauri::command(async)]
fn open_source(app: Doc, handle: tauri::AppHandle, window: tauri::WebviewWindow, plugins: tauri::State<Shared>, id: String, values: Values) -> Result<Opened, String> {
    let plugins = plugins.read();
    let registry = plugins.sources();
    if let Some(owner) = registry.owner(&id) {
        app.allowed(&plugins, owner)?;
    }
    let clock = Instant::now();
    let label = window.label().to_string();
    let progress = |step: &str| {
        let _ = handle.emit_to(label.as_str(), "source-progress", step);
    };
    // On a thread of its own: commands run on the async runtime, and a source may bring one along (a database client does).
    // A source that panics fails this load and nothing else.
    let loaded = std::thread::scope(|scope| scope.spawn(|| registry.load(&id, &values, &progress)).join()).map_err(|_| "The data source failed unexpectedly".to_string())??;
    let origin = Origin { source: id.clone(), title: loaded.title, notes: loaded.notes };
    let kept = registry.storable(&id, &values);
    let (summary, replayed) = workspace::install(
        &app,
        loaded.graphs.into_iter().map(input::part).collect(),
        SourceRef::Plugin { plugin: registry.owner(&id).unwrap_or_default().to_string(), source: id.clone(), title: origin.title.clone(), values: kept.clone() },
    )?;
    let load_ms = clock.elapsed().as_secs_f64() * 1e3;
    menu::remember(&handle, &menu::source_entry(&id, &origin.title, &kept));
    Ok(Opened { summary, load_ms, paths: Vec::new(), replayed, origin: Some(origin) })
}

#[tauri::command(async)]
fn rows(app: Doc, view_id: &str, offset: usize, limit: usize) -> Result<RowsOut, String> {
    let id = view(view_id)?;
    let guard = app.session.lock().unwrap();
    Ok(match guard.as_ref() {
        Some(s) => s.rows(id, offset, limit.min(2000)),
        None => RowsOut { total: 0, rows: Vec::new() },
    })
}

#[tauri::command(async)]
fn toggle(app: Doc, view_id: &str, index: usize) -> Result<usize, String> {
    let id = view(view_id)?;
    Ok(app.session.lock().unwrap().as_mut().map_or(0, |s| s.toggle(id, index)))
}

#[tauri::command(async)]
fn search(app: Doc, view_id: &str, query: &str, class: Option<&str>, within: Option<u32>, profiles: Option<u16>) -> Result<SearchOut, String> {
    let id = view(view_id)?;
    if !matches!(id, ViewId::Search | ViewId::Quick) {
        return Err(format!("{view_id} is not a result view"));
    }
    Ok(match app.session.lock().unwrap().as_mut() {
        Some(s) => s.search(id, query, class, within, profiles),
        None => SearchOut { total: 0, micros: 0 },
    })
}

/// Expand the hierarchy down to an object; returns its row index if it is in the tree.
#[tauri::command(async)]
fn reveal(app: Doc, res: u32) -> Option<usize> {
    app.session.lock().unwrap().as_mut().and_then(|s| s.reveal(res))
}

#[tauri::command(async)]
fn classes(app: Doc) -> Vec<ClassOut> {
    app.session.lock().unwrap().as_ref().map_or_else(Vec::new, |s| s.classes())
}

#[tauri::command(async)]
fn object(app: Doc, res: u32) -> Option<ObjectOut> {
    app.session.lock().unwrap().as_ref().and_then(|s| s.object(res))
}

/// What the standard says about a class, attribute or enumeration value.
#[tauri::command(async)]
fn define(app: Doc, iri: &str) -> Option<DefOut> {
    app.session.lock().unwrap().as_ref().and_then(|s| s.define(iri))
}

/// Sites and lines for the map; nothing when the model has no locations.
/// Narrow the schema list to names containing the words of `query`; returns the row count.
#[tauri::command(async)]
fn schema_filter(app: Doc, query: &str, profiles: Option<u16>, sheets: Option<Vec<String>>) -> usize {
    app.session.lock().unwrap().as_mut().map_or(0, |s| s.schema_filter_in(query, profiles.unwrap_or(u16::MAX), &sheets.unwrap_or_default()))
}

/// The profiles the schema in use is made of, with what their files say about them.
#[tauri::command(async)]
fn schema_profiles(app: Doc) -> Vec<cimlens::schema::Sheet> {
    app.session.lock().unwrap().as_ref().map_or_else(Vec::new, |s| s.sheets())
}

/// Check the model against the standard. The first call does the work, later ones return the same result.
#[tauri::command(async)]
fn validate(app: Doc) -> Option<ValidationOut> {
    app.session.lock().unwrap().as_mut().map(|s| s.validate())
}

/// Narrow the problems list by text and profiles; returns the number of findings left.
#[tauri::command(async)]
fn problems_filter(app: Doc, query: &str, profiles: Option<u16>) -> usize {
    app.session.lock().unwrap().as_mut().map_or(0, |s| s.problems_filter(query, profiles.unwrap_or(u16::MAX)))
}

#[tauri::command(async)]
fn standards_list(app: Doc) -> Vec<Entry> {
    entries(&app)
}

/// The standards there are, with the projects of this window's workspace among them.
fn entries(app: &App) -> Vec<Entry> {
    let ws = app.workspace.lock().unwrap();
    app.library.lock().unwrap().list(ws.projects.list())
}

/// Get an archive over HTTPS. Only called with addresses from the built-in catalogue.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    fetch_within(url, 180)
}

fn fetch_within(url: &str, seconds: u64) -> Result<Vec<u8>, String> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(std::time::Duration::from_secs(seconds)))
        .user_agent("cimlens")
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| format!("Download failed: {e}"))?;
    response.body_mut().with_config().limit(512 << 20).read_to_vec().map_err(|e| format!("Download failed: {e}"))
}

/// Download a package of the catalogue, or a fresh copy of one already installed.
#[tauri::command(async)]
fn standards_download(app: Doc, id: &str) -> Result<Vec<Entry>, String> {
    let offer = standards::CATALOG.iter().find(|o| o.id == id).ok_or_else(|| format!("{id} is not in the catalogue"))?;
    let zip = fetch(offer.url)?;
    let (files, commit) = standards::from_archive(&zip, offer.folder, offer.ext).map_err(|e| format!("Could not read the download: {e}"))?;
    let manifest = Manifest {
        id: offer.id.into(),
        title: offer.title.into(),
        version: offer.version.into(),
        kind: offer.kind.into(),
        source: offer.url.into(),
        licence: offer.licence.into(),
        commit,
        ..Default::default()
    };
    app.library.lock().unwrap().install(manifest, files)?;
    Ok(entries(&app))
}

/// Seconds since the Unix epoch as GitHub wants a time: 2026-12-19T08:30:00Z.
fn iso(seconds: u64) -> String {
    let (days, rest) = (seconds / 86400, seconds % 86400);
    // Days to a date of the Gregorian calendar, counted from 1 March of year 0.
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// The downloaded packages whose files changed at the source since they were downloaded.
/// Asks GitHub once per package; nothing about the model or this computer is sent.
#[tauri::command(async)]
fn standards_updates(app: Doc) -> Result<Vec<String>, String> {
    let installed: Vec<Entry> = entries(&app).into_iter().filter(|e| e.state == "installed" && !e.repo.is_empty()).collect();
    let mut out = Vec::new();
    for e in installed {
        let url = format!("https://api.github.com/repos/{}/commits?sha=main&path={}&since={}&per_page=1", e.repo, e.folder, iso(e.installed));
        let body = fetch_within(&url, 10).map_err(|err| err.replace("Download failed", "Could not look for updates"))?;
        // An empty list when nothing was committed to the folder since.
        if String::from_utf8_lossy(&body).contains("\"sha\"") {
            out.push(e.id);
        }
    }
    Ok(out)
}

/// Add RDFS files, folders or zip archives from disk as a schema of their own.
#[tauri::command(async)]
fn standards_import(app: Doc, paths: Vec<String>) -> Result<Vec<Entry>, String> {
    let files: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    app.library.lock().unwrap().import(&files)?;
    Ok(entries(&app))
}

#[tauri::command(async)]
fn standards_remove(app: Doc, id: &str) -> Result<Vec<Entry>, String> {
    app.library.lock().unwrap().remove(id)?;
    Ok(entries(&app))
}

#[tauri::command(async)]
fn standards_enable(app: Doc, id: &str, enabled: bool) -> Result<Vec<Entry>, String> {
    app.library.lock().unwrap().set_enabled(id, enabled)?;
    Ok(entries(&app))
}

/// Look at the loaded model with the standards as they are now. The model
/// itself is kept; lists and findings start afresh.
#[tauri::command(async)]
fn reload_schema(app: Doc) -> Option<Summary> {
    let mut guard = app.session.lock().unwrap();
    let store = guard.take()?.into_store();
    let schema = workspace::schema_now(&app, &store, &app.workspace.lock().unwrap());
    let session = Session::with_schema(store, schema);
    let summary = session.summary();
    app.generation.fetch_add(1, Ordering::SeqCst);
    *guard = Some(session);
    Some(summary)
}

/// Read the loaded model against one schema (`id`), or against whatever its namespace calls for (`None`).
/// The workspace keeps the choice.
#[tauri::command(async)]
fn pick_schema(app: Doc, id: Option<String>) -> Option<Summary> {
    {
        let mut ws = app.workspace.lock().unwrap();
        if ws.picked != id {
            ws.picked = id;
            ws.touch();
        }
    }
    reload_schema(app)
}

/// A step back or forward in the edit history, and an object it touched.
#[derive(Serialize)]
struct EditMove {
    state: EditState,
    res: Option<u32>,
    /// The step added or removed objects: the model was read again and objects have new numbers.
    rebuilt: bool,
}

fn with_session<T>(app: &App, f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
    f(app.session.lock().unwrap().as_mut().filter(|s| s.has_model()).ok_or("No model loaded")?)
}

/// The model in numbers, as it stands now.
#[tauri::command]
fn summary(app: Doc) -> Option<cimlens::view::Summary> {
    app.session.lock().unwrap().as_ref().map(|s| s.summary())
}

#[tauri::command]
fn edit_state(app: Doc) -> Option<EditState> {
    app.session.lock().unwrap().as_ref().map(|s| s.store.edit_state())
}

/// Give one attribute a new value: text for a literal, an IRI for an enumeration value.
#[tauri::command]
fn edit_set(app: Doc, prop: u32, value: String) -> Result<EditState, String> {
    with_session(&app, |s| {
        // What the attribute's type cannot take is refused here, not found by the validation later.
        let iri = s.store.props.get(prop as usize).map(|p| s.store.syms[(p.pred & cimlens::parse::SYM_MASK) as usize].clone());
        if let Some(fault) = iri.and_then(|iri| s.schema.as_ref().and_then(|sc| sc.value_fault(&iri, &value))) {
            return Err(fault);
        }
        s.store.set(vec![(prop, value)])?;
        s.edited();
        Ok(s.store.edit_state())
    })
}

/// Put attributes back to the file's value; with none given, all of them.
#[tauri::command]
fn edit_revert(app: Doc, props: Vec<u32>) -> Result<EditState, String> {
    with_session(&app, |s| {
        let props = if props.is_empty() { s.store.edits.props() } else { props };
        s.store.revert(&props);
        s.edited();
        Ok(s.store.edit_state())
    })
}

#[tauri::command]
fn edit_step(app: Doc, back: bool) -> Result<EditMove, String> {
    let structural = with_session(&app, |s| Ok(s.store.edits.structure.next(back, s.store.edits.depth())))?;
    if structural {
        let moved = structure::restructure(&app, |s| cimlens::structure::travel(s, back))?;
        return Ok(EditMove { state: moved.state, res: moved.res, rebuilt: true });
    }
    with_session(&app, |s| {
        let prop = if back { s.store.undo() } else { s.store.redo() };
        s.edited();
        Ok(EditMove { state: s.store.edit_state(), res: prop.map(|p| s.store.res_of(p as usize)), rebuilt: false })
    })
}

/// Take every step back, values and objects alike: the model is again what the files say. Redo brings the steps back.
#[tauri::command(async)]
fn edit_revert_all(app: Doc) -> Result<EditMove, String> {
    let mut rebuilt = false;
    loop {
        let (more, structural) = with_session(&app, |s| Ok((s.store.edit_state().can_undo, s.store.edits.structure.next(true, s.store.edits.depth()))))?;
        if !more {
            break;
        }
        if structural {
            structure::restructure(&app, |s| cimlens::structure::travel(s, true))?;
            rebuilt = true;
        } else {
            with_session(&app, |s| Ok(s.store.undo()))?;
        }
    }
    with_session(&app, |s| {
        s.edited();
        Ok(EditMove { state: s.store.edit_state(), res: None, rebuilt })
    })
}

#[tauri::command(async)]
fn edit_changes(app: Doc) -> Vec<ChangeOut> {
    app.session.lock().unwrap().as_ref().map_or_else(Vec::new, Session::changes)
}

/// The difference models an export would write, to look at first.
#[tauri::command(async)]
fn difference_preview(app: Doc) -> Vec<FileOut> {
    app.session.lock().unwrap().as_ref().map_or_else(Vec::new, |s| cimlens::structure::difference_models(&s.store, &now_utc(), new_uuid))
}

/// Write `files` into `dir` and return the paths written. A loaded file is never written over.
fn write_files(s: &Session, dir: &str, files: Vec<File>) -> Result<Vec<String>, String> {
    let loaded: Vec<PathBuf> = s.store.graphs.iter().filter_map(|src| PathBuf::from(src.name.split('!').next().unwrap_or(&src.name)).canonicalize().ok()).collect();
    let targets: Vec<PathBuf> = files.iter().map(|f| PathBuf::from(dir).join(&f.name)).collect();
    if let Some(hit) = targets.iter().find(|t| t.canonicalize().is_ok_and(|c| loaded.contains(&c))) {
        return Err(format!("{} is one of the loaded files. Choose another folder so that it is not written over.", hit.display()));
    }
    for (target, file) in targets.iter().zip(&files) {
        std::fs::write(target, &file.data).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    Ok(targets.iter().map(|t| t.display().to_string()).collect())
}

/// Write the changes into `dir`: as difference models, or as the changed files in full.
/// Returns the paths written.
#[tauri::command(async)]
fn export_changes(app: Doc, plugins: tauri::State<Shared>, dir: &str, full: bool) -> Result<Vec<String>, String> {
    with_session(&app, |s| {
        let files = plugins.read().export(if full { cimlens_cimxml::FILES } else { cimlens_differences::MODELS }, &context(s, None, &|_| {}), &Values::new())?;
        if files.is_empty() {
            return Err("There are no changes to export".into());
        }
        write_files(s, dir, files)
    })
}

/// Apply difference models (files or archives of them) to the loaded model.
#[tauri::command(async)]
fn import_difference(app: Doc, paths: Vec<String>) -> Result<(ImportReport, EditState), String> {
    let files: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let sources = input::load(&files).map_err(|e| e.to_string())?;
    if sources.is_empty() {
        return Err("No .xml or .zip files found".into());
    }
    // Read all of them before touching the model, so that a broken file changes nothing.
    let mut all = diff::Difference::default();
    for src in &sources {
        let part = diff::parse(&String::from_utf8_lossy(&src.data)).map_err(|e| format!("{}: {e}", file_name(&src.name)))?;
        all.forward.extend(part.forward);
        all.reverse.extend(part.reverse);
    }
    with_session(&app, |s| {
        let report = diff::apply(&mut s.store, &all)?;
        s.edited();
        Ok((report, s.store.edit_state()))
    })
}

/// Start the application. `plugins` are what it has besides what CIMlens comes with.
pub fn run(context: tauri::Context, plugins: Vec<Box<dyn Plugin>>) {
    timing::mark("run");
    let initial = std::env::args().skip(1).filter(|a| !a.starts_with('-')).collect();
    // The MCP server works on the windows; it is told of them once there are some.
    let windows = Arc::new(mcp::Windows::default());
    let server = cimlens_mcp::Mcp::new(windows.clone(), &context.package_info().name, &context.package_info().version.to_string());
    let registry = Plugins::new(standard(&server), plugins);
    timing::mark("parts of CIMlens registered");
    tauri::Builder::default()
        .manage(Shared(std::sync::RwLock::new(registry)))
        .manage(server)
        .register_uri_scheme_protocol(manager::SCHEME, |cx, request| manager::serve(cx.app_handle(), request.uri().path()))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::Updates::default())
        .manage(menu::Pending::default())
        .manage(menu::Scope::default())
        .manage(Docs::new(initial))
        .setup(move |app| {
            timing::mark("setup begins");
            windows.started(app.handle());
            timing::mark("mcp told of windows");
            if let Ok(dir) = app.path().app_data_dir() {
                let _ = std::fs::create_dir_all(&dir);
                app.state::<cimlens_mcp::Mcp>().attach(dir.join("mcp.json"));
            }
            timing::mark("mcp settings read");
            let dir = app.path().app_data_dir().ok().map(|d| d.join("standards"));
            *app.state::<Docs>().library.lock().unwrap() = Library::open(dir);
            timing::mark("mcp and standards");
            // The installed plugins, before any workspace comes back: it may get its model from one.
            app.manage(manager::Manager::start(app.handle()));
            timing::mark("installed plugins");
            // Nothing was asked for: the workspaces that were open come back, a window each.
            let docs = app.state::<Docs>();
            if let Some(main) = docs.of("main").filter(|main| main.initial.lock().unwrap().is_empty()) {
                let mut again = workspace::to_restore(app.handle()).into_iter();
                if let Some(first) = again.next() {
                    *main.initial.lock().unwrap() = vec![first];
                }
                let (handle, rest): (tauri::AppHandle, Vec<String>) = (app.handle().clone(), again.collect());
                std::thread::spawn(move || rest.into_iter().for_each(|path| drop(docs::new_window(&handle, None, vec![path]))));
            }
            let (bar, entries, recent) = menu::build(app.handle())?;
            app.set_menu(bar)?;
            app.manage(entries);
            app.manage(recent);
            update::look_at_start(app.handle());
            timing::mark("setup ends");
            Ok(())
        })
        .on_menu_event(|app, event| menu::chosen(app, event.id().as_ref()))
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } if docs::closing(window.app_handle(), window.label()) => api.prevent_close(),
            // Help holds no model: the menu stays with the window that was in front before it.
            tauri::WindowEvent::Focused(true) if window.label() != help::LABEL => {
                docs::focused(window.app_handle(), window.label());
                menu::follow(window.app_handle(), window.label());
            }
            tauri::WindowEvent::Destroyed => docs::closed(window.app_handle(), window.label()),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            initial_paths,
            open,
            sources_list,
            open_source,
            rows,
            toggle,
            search,
            reveal,
            classes,
            object,
            define,
            schema_filter,
            schema_profiles,
            validate,
            problems_filter,
            standards_list,
            standards_updates,
            standards_download,
            standards_import,
            standards_remove,
            standards_enable,
            reload_schema,
            pick_schema,
            summary,
            edit_state,
            edit_set,
            edit_revert,
            edit_revert_all,
            edit_step,
            edit_changes,
            difference_preview,
            export_changes,
            import_difference,
            menu::menu_state,
            docs::quit,
            docs::stay,
            docs::close_window,
            docs::save_model,
            workspace::workspace_state,
            workspace::workspace_standard,
            workspace::workspace_ui,
            workspace::workspace_save,
            workspace::workspace_draft,
            workspace::workspace_route,
            workspace::workspace_open,
            workspace::workspace_duplicate,
            workspace::workspace_orphans,
            workspace::workspace_forget_orphans,
            menu::take_opened,
            table::table_open,
            table::table_rows,
            table::table_sort,
            table::table_export,
            table::object_xml,
            table::model_export,
            crate::plugins::plugin_save_text,
            structure::object_delete_plan,
            structure::object_delete,
            structure::object_copy,
            structure::reference_candidates,
            structure::reference_set,
            structure::structure_changes,
            structure::attribute_add,
            structure::attribute_candidates,
            compare::compare_open,
            compare::compare_rows,
            compare::compare_export,
            compare::compare_close,
            plugins::plugins_list,
            plugins::plugin_export,
            plugins::plugin_check,
            plugins::plugin_cancel,
            plugins::plugin_command,
            plugins::plugin_call,
            plugins::plugin_object,
            manager::plugins_installed,
            manager::plugin_inspect,
            manager::plugin_install,
            manager::plugin_enable,
            manager::plugin_remove,
            manager::plugin_site,
            manager::plugin_uis,
            query::sparql_vocabulary,
            query::sparql_check,
            query::sparql_run,
            query::sparql_stop,
            query::sparql_rows,
            query::sparql_export,
            query::object_iri,
            query::queries_list,
            query::query_keep,
            query::query_drop,
            studio::studio_state,
            studio::studio_create,
            studio::studio_select,
            studio::studio_enable,
            studio::studio_remove,
            studio::studio_apply,
            studio::studio_step,
            studio::studio_infer,
            studio::studio_effect,
            studio::studio_choices,
            studio::studio_preview,
            studio::studio_export,
            studio::studio_import,
            studio::studio_library,
            studio::studio_adopt,
            studio::studio_bases,
            update::about,
            update::update_check,
            update::update_download,
            update::update_restart,
            update::update_auto,
            update::open_site,
            mcp::mcp_status,
            mcp::mcp_set,
            mcp::mcp_renew,
            mcp::mcp_sharing,
            mcp::mcp_private,
            timing::startup_marks
        ])
        .build(context)
        .expect("failed to start")
        .run(|_app, _event| {
            // Files opened in the Finder or dropped on the Dock icon.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = _event {
                let paths = urls.iter().filter_map(|u| u.to_file_path().ok()).map(|p| p.to_string_lossy().into_owned()).collect();
                menu::opened(_app, paths);
            }
        });
}
