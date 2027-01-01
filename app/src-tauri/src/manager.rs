//! The plugin manager: which plugins there are, and installing, switching and removing the ones that are
//! not part of CIMlens. A change takes effect at once, in every window: the menu is made again and the
//! windows are told to look at what there is now.

use crate::docs::{Doc, Docs};
use crate::menu;
use crate::plugins::Shared;
use crate::App;
use cimlens_wasm::{Grants, Info, Library, Runtime};
use serde::Serialize;
use tauri::http::{header, Response, StatusCode};
use tauri::{AppHandle, Emitter, Manager as _, State};

/// The scheme the window gets a plugin's user interface by.
pub const SCHEME: &str = "cimlens-plugin";

/// The installed plugins and what runs them. Without a runtime there are none: `why` says what went wrong.
pub struct Manager {
    library: Option<Library>,
    why: String,
}

/// A plugin as the manager's dialog lists it.
#[derive(Serialize)]
pub struct Row {
    /// Part of this CIMlens: always there, and not to be removed.
    standard: bool,
    /// The part of the settings that is this plugin's, where it has one.
    settings: Option<&'static str>,
    #[serde(flatten)]
    info: Info,
}

/// Where in the settings a part of CIMlens is set up.
fn settings_of(id: &str) -> Option<&'static str> {
    match id {
        "mcp" => Some("mcp"),
        "rules" => Some("standards"),
        _ => None,
    }
}

impl Manager {
    /// Open the folder of installed plugins and take on those that are switched on.
    pub fn start(app: &AppHandle) -> Manager {
        let library = match Runtime::new() {
            Ok(runtime) => Library::open(app.path().app_data_dir().ok().map(|d| d.join("plugins")), runtime),
            Err(why) => return Manager { library: None, why },
        };
        crate::timing::mark("plugin runtime");
        let shared = app.state::<Shared>();
        // Every installed plugin is taken on; which of them a window runs with is its workspace's to say.
        for id in library.list().into_iter().map(|i| i.id) {
            // One that does not load stays listed, with the reason.
            if let Err(e) = library.load(&id).and_then(|plugin| shared.0.write().unwrap().add(Box::new(plugin), false)) {
                library.failed(&id, e);
            }
            crate::timing::mark(&format!("plugin {id}"));
        }
        Manager { library: Some(library), why: String::new() }
    }

    /// The installed plugins, each with its version.
    pub fn versions(&self) -> Vec<(String, String)> {
        self.library.as_ref().map(Library::list).unwrap_or_default().into_iter().map(|i| (i.id, i.version)).collect()
    }

    fn library(&self) -> Result<&Library, String> {
        self.library.as_ref().ok_or_else(|| self.why.clone())
    }
}

fn rows(app: &AppHandle, doc: &App, shared: &Shared, manager: &Manager) -> Vec<Row> {
    // Installed is of this computer; switched on is of the window's workspace.
    let scope = doc.scope(&shared.read());
    let installed: Vec<Info> = manager.library.as_ref().map(Library::list).unwrap_or_default().into_iter().map(|i| Info { enabled: scope.contains(&i.id), ..i }).collect();
    // What was compiled in comes first, as of the application's maker and version; an installed plugin is listed as what its package says.
    let version = app.package_info().version.to_string();
    let own = shared.read().list().into_iter().filter(|p| !installed.iter().any(|i| i.id == p.id)).map(|p| Row {
        standard: true,
        settings: settings_of(&p.id),
        info: Info {
            id: p.id,
            title: p.title,
            version: version.clone(),
            author: crate::update::MAKER.to_string(),
            brings: p.brings.into_iter().map(|(kind, title)| (kind.to_string(), title)).collect(),
            enabled: true,
            asks: Grants::default(),
            ..Info::default()
        },
    });
    own.chain(installed.iter().cloned().map(|info| Row { standard: false, settings: None, info })).collect()
}

/// The plugins changed: the menu is made again and every window looks at what there is now.
fn changed(app: &AppHandle) {
    if let Err(e) = menu::rebuild(app) {
        eprintln!("the menu could not be made again: {e}");
    }
    let _ = app.emit("plugins-changed", ());
}

fn package(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

/// All plugins: the ones CIMlens comes with, then the installed ones.
#[tauri::command]
pub fn plugins_installed(app: AppHandle, doc: Doc, shared: State<Shared>, manager: State<Manager>) -> Vec<Row> {
    rows(&app, &doc, &shared, &manager)
}

/// Open the website an installed plugin names, in the browser. Only a web address is opened.
#[tauri::command]
pub fn plugin_site(manager: State<Manager>, id: &str) -> Result<(), String> {
    let site = manager.library()?.list().into_iter().find(|i| i.id == id).map(|i| i.website).unwrap_or_default();
    if !site.starts_with("https://") && !site.starts_with("http://") {
        return Err("The plugin names no website.".into());
    }
    open::that(&site).map_err(|e| e.to_string())
}

/// What the package at `path` is, brings and asks for. Nothing is kept of it yet.
#[tauri::command(async)]
pub fn plugin_inspect(manager: State<Manager>, path: &str) -> Result<Info, String> {
    manager.library()?.inspect(&package(path)?)
}

/// Switch the installed plugin `id` on or off in the workspace of a window. The workspace has something to save then.
fn scoped(doc: &App, shared: &Shared, id: &str, on: bool) {
    let mut scope = doc.scope(&shared.read());
    if if on { scope.insert(id.to_string()) } else { scope.remove(id) } {
        let mut ws = doc.workspace.lock().unwrap();
        ws.plugins = Some(scope);
        ws.touch();
    }
}

/// Install the package at `path` on this computer, in place of the same plugin if it is there, and switch it on in
/// the workspace of the window that asked. Other workspaces have it switched off until they say otherwise.
#[tauri::command(async)]
pub fn plugin_install(app: AppHandle, doc: Doc, shared: State<Shared>, manager: State<Manager>, path: &str) -> Result<Vec<Row>, String> {
    let library = manager.library()?;
    let bytes = package(path)?;
    let seen = library.inspect(&bytes)?;
    if shared.read().list().iter().any(|p| p.id == seen.id && p.standard) {
        return Err(format!("{} is part of this CIMlens already", seen.title));
    }
    // The other windows settle what they run with before there is one more to run.
    for (_, other) in app.state::<Docs>().all() {
        other.scope(&shared.read());
    }
    let info = library.install(&bytes)?;
    switch(&shared, library, &info.id, true);
    scoped(&doc, &shared, &info.id, true);
    changed(&app);
    Ok(rows(&app, &doc, &shared, &manager))
}

/// Take the installed plugin `id` on or let go of it, in step with whether it is switched on.
fn switch(shared: &Shared, library: &Library, id: &str, on: bool) {
    let mut plugins = shared.0.write().unwrap();
    plugins.remove(id);
    if on {
        if let Err(e) = library.load(id).and_then(|plugin| plugins.add(Box::new(plugin), false)) {
            library.failed(id, e);
        }
    }
}

/// Switch the installed plugin `id` on or off in the workspace of the window that asks. It stays installed, and
/// other workspaces keep it as they have it.
#[tauri::command(async)]
pub fn plugin_enable(app: AppHandle, doc: Doc, shared: State<Shared>, manager: State<Manager>, id: &str, on: bool) -> Result<Vec<Row>, String> {
    if !manager.library()?.list().iter().any(|i| i.id == id) {
        return Err(format!("There is no plugin \"{id}\" installed"));
    }
    scoped(&doc, &shared, id, on);
    changed(&app);
    Ok(rows(&app, &doc, &shared, &manager))
}

/// Remove the installed plugin `id` from this computer: no workspace runs with it any more.
#[tauri::command(async)]
pub fn plugin_remove(app: AppHandle, doc: Doc, shared: State<Shared>, manager: State<Manager>, id: &str) -> Result<Vec<Row>, String> {
    let library = manager.library()?;
    library.remove(id)?;
    switch(&shared, library, id, false);
    changed(&app);
    Ok(rows(&app, &doc, &shared, &manager))
}

/// A user interface a plugin brings: the plugin and where the window loads its module from.
#[derive(Serialize)]
pub struct Ui {
    plugin: String,
    url: String,
}

/// The user interfaces of the plugins that run.
#[tauri::command]
pub fn plugin_uis(doc: Doc, shared: State<Shared>, manager: State<Manager>) -> Vec<Ui> {
    let Some(library) = &manager.library else { return Vec::new() };
    let scope = doc.scope(&shared.read());
    let running: Vec<_> = shared.read().list().into_iter().filter(|p| scope.contains(&p.id)).collect();
    // The address a custom scheme goes by differs: Windows and Android have it as a host of http.
    let origin = if cfg!(any(windows, target_os = "android")) { format!("http://{SCHEME}.localhost") } else { format!("{SCHEME}://localhost") };
    running.iter().filter(|p| !p.standard).filter_map(|p| library.ui(&p.id).map(|(path, installed)| Ui { plugin: p.id.clone(), url: format!("{origin}/{}/{path}?{installed}", p.id) })).collect()
}

fn kind(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn decoded(path: &str) -> String {
    let (bytes, mut out, mut i) = (path.as_bytes(), Vec::new(), 0);
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| path.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Answer the window's request for a file of a plugin's user interface: `/<plugin>/<path below its folder>`.
pub fn serve(app: &AppHandle, path: &str) -> Response<Vec<u8>> {
    let path = decoded(path);
    let found = path.trim_start_matches('/').split_once('/').and_then(|(id, file)| {
        let manager = app.try_state::<Manager>()?;
        Some((manager.library.as_ref()?.ui_file(id, file)?, kind(file)))
    });
    let answer = Response::builder().header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*").header(header::CACHE_CONTROL, "no-store");
    match found {
        Some((body, kind)) => answer.header(header::CONTENT_TYPE, kind).body(body),
        None => answer.status(StatusCode::NOT_FOUND).body(Vec::new()),
    }
    .unwrap_or_default()
}
