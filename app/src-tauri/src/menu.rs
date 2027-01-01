//! The application menu. It is the one home of the app's commands: each entry
//! sends its id to the window, which carries it out, and the window reports
//! back which entries make sense in its current state.

use crate::docs;
use crate::plugins::Shared;
use cimlens::plugin::{Entry, Menu as At};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu, HELP_SUBMENU_ID, WINDOW_SUBMENU_ID};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow, Wry};

/// The entries the window enables and disables, by id.
pub struct Entries(Mutex<HashMap<String, MenuItem<Wry>>>);

/// The workspaces and models opened last, newest first, each with the paths it was opened from. Kept in a file between runs.
/// A model from a data source is kept as `@id`, its title and the `key=value` pairs entered for it, secrets left out.
pub struct Recent {
    /// The submenu of the menu that is up now: the menu is made again when plugins change.
    menu: Mutex<Submenu<Wry>>,
    list: Mutex<Vec<Vec<String>>>,
    file: Option<PathBuf>,
}

/// Paths to open that reached the app from outside the window: the Finder, the Dock icon, Open Recent.
#[derive(Default)]
pub struct Pending(Mutex<Vec<String>>);

const RECENT_MAX: usize = 10;

impl Recent {
    /// One model a line, its paths apart by tabs.
    fn read(file: &Option<PathBuf>) -> Vec<Vec<String>> {
        let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        text.lines().filter(|l| !l.is_empty()).map(|l| l.split('\t').map(String::from).collect()).take(RECENT_MAX).collect()
    }

    fn fill(&self, app: &AppHandle) -> tauri::Result<()> {
        let menu = self.menu.lock().unwrap().clone();
        while menu.remove_at(0)?.is_some() {}
        let list = self.list.lock().unwrap();
        for (i, paths) in list.iter().enumerate() {
            let name = |p: &String| PathBuf::from(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone());
            let label = match paths.as_slice() {
                [source, title, ..] if source.starts_with('@') => title.clone(),
                [one] => name(one),
                [first, rest @ ..] => format!("{} and {} more", name(first), rest.len()),
                [] => continue,
            };
            menu.append(&MenuItem::with_id(app, format!("recent:{i}"), label, true, None::<&str>)?)?;
        }
        if !list.is_empty() {
            menu.append(&PredefinedMenuItem::separator(app)?)?;
        }
        menu.append(&MenuItem::with_id(app, "recent:clear", "Clear Menu", !list.is_empty(), None::<&str>)?)?;
        Ok(())
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let text: String = self.list.lock().unwrap().iter().map(|paths| paths.join("\t") + "\n").collect();
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, text);
    }
}

/// A model from a data source, as the recent list keeps it.
pub fn source_entry(id: &str, title: &str, values: &cimlens::source::Values) -> Vec<String> {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    [format!("@{id}"), clean(title)].into_iter().chain(values.iter().map(|(k, v)| format!("{k}={}", clean(v)))).collect()
}

/// A model was opened: it heads the recent ones.
pub fn remember(app: &AppHandle, paths: &[String]) {
    let Some(recent) = app.try_state::<Recent>() else { return };
    {
        let mut list = recent.list.lock().unwrap();
        list.retain(|p| p != paths);
        list.insert(0, paths.to_vec());
        list.truncate(RECENT_MAX);
    }
    recent.save();
    let _ = recent.fill(app);
}

/// Paths arrived from outside the window: it fetches them when it is ready for them.
pub fn opened(app: &AppHandle, paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    app.state::<Pending>().0.lock().unwrap().extend(paths);
    to_front(app, "opened", ());
}

#[tauri::command]
pub fn take_opened(pending: State<Pending>) -> Vec<String> {
    std::mem::take(&mut *pending.0.lock().unwrap())
}

/// id, label, shortcut.
type Spec = (&'static str, &'static str, Option<&'static str>);

const FILE: &[Spec] = &[
    ("new_window", "New Workspace", Some("CmdOrCtrl+N")),
    ("new_tab", "New Tab", Some("CmdOrCtrl+T")),
    ("open_workspace", "Open Workspace…", Some("CmdOrCtrl+O")),
    ("open", "Open Files…", Some("CmdOrCtrl+Shift+O")),
    // More files for the model on show: its files and these, loaded as one.
    ("assemble", "Add Files…", None),
    ("-", "", None),
    // Saving writes the workspace and nothing else: where the data is, what was changed, the profiles of the studio.
    ("save", "Save Workspace", Some("CmdOrCtrl+S")),
    ("save_as", "Save Workspace As…", Some("CmdOrCtrl+Shift+S")),
    ("duplicate", "Duplicate Workspace", None),
    ("-", "", None),
    // The model with its changes as files of its own. The loaded files are never written over.
    ("save_model", "Save Model As…", None),
];
/// The model, or a part of it, as tables or as a model of its own; a submenu of File.
const EXPORT: &[Spec] = &[
    ("export_csv", "Model as CSV Files…", None),
    ("export_xlsx", "Model as Excel Workbook…", None),
    ("export_table", "Table as CSV…", None),
    ("-", "", None),
    ("export_project", "Studio Project as RDFS and SHACL…", None),
];
const EDIT: &[Spec] = &[("undo", "Undo", Some("CmdOrCtrl+Z")), ("redo", "Redo", Some("CmdOrCtrl+Shift+Z"))];
const EDIT_END: &[Spec] = &[("find", "Filter List", Some("CmdOrCtrl+F")), ("clear_filters", "Clear Filters", None), ("refine", "Refine Filter in Query…", None)];
/// The lists of the left pane, then the pages that do not belong to one object.
const VIEW: &[Spec] = &[
    ("tab_hierarchy", "Hierarchy", Some("CmdOrCtrl+1")),
    ("tab_classes", "Classes", Some("CmdOrCtrl+2")),
    ("tab_models", "Models", Some("CmdOrCtrl+3")),
    ("tab_schema", "Studio", Some("CmdOrCtrl+4")),
    ("tab_problems", "Problems", Some("CmdOrCtrl+5")),
    ("-", "", None),
    ("show_diagrams", "Diagrams", None),
    ("show_map", "Map", None),
    ("query", "Query", Some("CmdOrCtrl+Shift+K")),
];
const GO: &[Spec] = &[
    // Backspace goes back as well; the window handles it, since a menu key would take it from text fields too.
    ("back", "Back", Some("CmdOrCtrl+[")),
    ("forward", "Forward", Some("CmdOrCtrl+]")),
    ("-", "", None),
    ("goto", "Go to Object…", Some("CmdOrCtrl+P")),
    ("-", "", None),
    ("reveal", "Show in Hierarchy", Some("CmdOrCtrl+Shift+H")),
    ("show_diagram", "Show in Diagram", Some("CmdOrCtrl+Shift+G")),
    ("show_on_map", "Show on Map", None),
    ("-", "", None),
    ("next_tab", "Show Next Tab", Some("CmdOrCtrl+Shift+]")),
    ("prev_tab", "Show Previous Tab", Some("CmdOrCtrl+Shift+[")),
];
/// What can be done with the object on show. The context menu of an object anywhere lists the same.
const OBJECT: &[Spec] = &[
    ("obj_open_tab", "Open in New Tab", None),
    ("-", "", None),
    ("obj_new", "New Object Like This", None),
    ("obj_duplicate", "Duplicate", None),
    ("obj_duplicate_deep", "Duplicate with Contents", None),
    ("obj_delete", "Delete…", Some("CmdOrCtrl+Backspace")),
    ("-", "", None),
    ("obj_xml", "Show as XML", None),
    ("obj_definition", "Show Class in Studio", None),
    ("obj_list_class", "List Objects of This Class", None),
    ("obj_table", "Show Class as Table", None),
    ("obj_contents", "Filter to Contents", None),
    ("-", "", None),
    ("obj_copy_name", "Copy Name", None),
    ("obj_copy_mrid", "Copy mRID", None),
];
/// What is done with the model as a whole: its rules, and how it differs from another model, from its files, and as difference models (IEC 61970-552) in and out.
const MODEL: &[Spec] = &[
    ("rules", "Run Rules…", Some("CmdOrCtrl+R")),
    ("-", "", None),
    ("compare", "Compare With…", Some("CmdOrCtrl+D")),
    ("changes", "Review Changes…", Some("CmdOrCtrl+Shift+D")),
    ("apply_difference", "Apply Difference Model…", None),
    ("-", "", None),
    ("export_differences", "Export Difference Models…", Some("CmdOrCtrl+E")),
    ("export_files", "Export Changed Files…", Some("CmdOrCtrl+Shift+E")),
];

fn submenu(app: &AppHandle, entries: &mut HashMap<String, MenuItem<Wry>>, menu: &Submenu<Wry>, specs: &[Spec]) -> tauri::Result<()> {
    for &(id, label, key) in specs {
        if id == "-" {
            menu.append(&PredefinedMenuItem::separator(app)?)?;
        } else {
            let item = MenuItem::with_id(app, id, label, true, key)?;
            menu.append(&item)?;
            entries.insert(id.to_string(), item);
        }
    }
    Ok(())
}

/// The entries plugins brought for `menu`, after a line of their own. Each goes by `plugin:` and its key.
fn brought(app: &AppHandle, entries: &mut HashMap<String, MenuItem<Wry>>, menu: &Submenu<Wry>, which: Place, all: &[Entry]) -> tauri::Result<()> {
    let mut first = true;
    for entry in all.iter().filter(|e| !e.standard && (e.kind == "exporter") == (which == Place::Export) && (which == Place::Export || Place::Menu(e.menu) == which)) {
        if std::mem::take(&mut first) {
            menu.append(&PredefinedMenuItem::separator(app)?)?;
        }
        let id = format!("plugin:{}", entry.key);
        // What asks for something first says so with the dots, as the other entries do.
        let label = if entry.params.is_empty() || entry.title.ends_with('…') { entry.title.clone() } else { format!("{}…", entry.title) };
        let item = MenuItem::with_id(app, &id, label, true, None::<&str>)?;
        menu.append(&item)?;
        entries.insert(id, item);
    }
    Ok(())
}

#[derive(PartialEq, Clone, Copy)]
enum Place {
    /// The Export submenu of File: where exporters go.
    Export,
    Menu(cimlens::plugin::Menu),
}

/// The menu for the first time, with what is kept beside it.
pub fn build(app: &AppHandle) -> tauri::Result<(Menu<Wry>, Entries, Recent)> {
    let (menu, entries, submenu) = bar(app)?;
    let file = app.path().app_data_dir().ok().map(|d| d.join("recent.txt"));
    let recent = Recent { menu: Mutex::new(submenu), list: Mutex::new(Recent::read(&file)), file };
    recent.fill(app)?;
    Ok((menu, Entries(Mutex::new(entries)), recent))
}

/// The plugins changed: the menu is made again with what they bring now. Which of its entries apply is
/// not known to it; the windows say so again.
/// The plugins the menu bar was made for: those of the window that was in front then.
#[derive(Default)]
pub struct Scope(Mutex<Option<std::collections::BTreeSet<String>>>);

/// Another window came to the front: where its workspace runs with other plugins, the menu bar is made again.
pub fn follow(app: &AppHandle, label: &str) {
    let Some(doc) = app.state::<crate::docs::Docs>().of(label) else { return };
    let now = Some(doc.scope(&app.state::<Shared>().read()));
    if *app.state::<Scope>().0.lock().unwrap() != now {
        if let Err(e) = rebuild(app) {
            eprintln!("the menu could not be made again: {e}");
        }
    }
}

pub fn rebuild(app: &AppHandle) -> tauri::Result<()> {
    let (menu, entries, submenu) = bar(app)?;
    *app.state::<Entries>().0.lock().unwrap() = entries;
    let recent = app.state::<Recent>();
    *recent.menu.lock().unwrap() = submenu;
    recent.fill(app)?;
    app.set_menu(menu)?;
    Ok(())
}

/// What `bar` makes.
type Bar = (Menu<Wry>, HashMap<String, MenuItem<Wry>>, Submenu<Wry>);

/// The menu bar, the entries the windows switch on and off, and the submenu of what was opened last, still empty.
fn bar(app: &AppHandle) -> tauri::Result<Bar> {
    let mut entries = HashMap::new();
    let plugins = app.state::<Shared>();
    let plugins = plugins.read();
    // What plugins brought is listed for the window in front: its workspace says which of them run.
    let front = crate::docs::front(app).and_then(|w| app.state::<crate::docs::Docs>().of(w.label()));
    let scope = front.as_ref().map(|doc| doc.scope(&plugins));
    let runs = |id: &str| id.is_empty() || plugins.standard(id) || scope.as_ref().is_none_or(|s| s.contains(id));
    *app.state::<Scope>().0.lock().unwrap() = scope.clone();
    let all: Vec<_> = crate::plugins::brought(&plugins).into_iter().filter(|e| runs(e.key.split('/').next().unwrap_or(&e.key))).collect();
    let sep = || PredefinedMenuItem::separator(app);
    // The name the build goes by: the same menu serves builds with further data sources.
    let name = app.package_info().name.clone();
    let quit = MenuItem::with_id(app, "quit", format!("Quit {name}"), true, Some("CmdOrCtrl+Q"))?;
    // Who made the app and whether there is a newer one: under the app's name on macOS, under Help elsewhere.
    let about = MenuItem::with_id(app, "about", format!("About {name}"), true, None::<&str>)?;
    let updates = MenuItem::with_id(app, "updates", "Check for Updates…", true, None::<&str>)?;
    // Plugins, standards and updates: what the app runs with whatever model is open. Under the app's name on macOS, under File elsewhere.
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, Some("CmdOrCtrl+,"))?;
    let menu = Menu::new(app)?;

    if cfg!(target_os = "macos") {
        let items: Vec<Box<dyn IsMenuItem<Wry>>> = vec![
            Box::new(about.clone()),
            Box::new(updates.clone()),
            Box::new(sep()?),
            Box::new(settings.clone()),
            Box::new(sep()?),
            Box::new(PredefinedMenuItem::services(app, None)?),
            Box::new(sep()?),
            Box::new(PredefinedMenuItem::hide(app, Some(&format!("Hide {name}")))?),
            Box::new(PredefinedMenuItem::hide_others(app, None)?),
            Box::new(PredefinedMenuItem::show_all(app, None)?),
            Box::new(sep()?),
            Box::new(quit.clone()),
        ];
        let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|i| i.as_ref()).collect();
        menu.append(&Submenu::with_items(app, &name, true, &refs)?)?;
    }

    let file = Submenu::new(app, "File", true)?;
    submenu(app, &mut entries, &file, FILE)?;
    let recent = Submenu::new(app, "Open Recent", true)?;
    file.insert(&recent, 4)?;
    // Data sources come after Open: "Open from …".
    let sources: Vec<_> = plugins.sources().list().into_iter().filter(|s| plugins.sources().owner(&s.id).is_none_or(runs)).collect();
    for (i, source) in sources.iter().enumerate() {
        file.insert(&MenuItem::with_id(app, format!("source:{}", source.id), format!("Open from {}…", source.title), true, None::<&str>)?, 4 + i)?;
    }
    let export = Submenu::new(app, "Export", true)?;
    submenu(app, &mut entries, &export, EXPORT)?;
    brought(app, &mut entries, &export, Place::Export, &all)?;
    file.append(&export)?;
    brought(app, &mut entries, &file, Place::Menu(At::File), &all)?;
    file.append(&sep()?)?;
    file.append(&PredefinedMenuItem::close_window(app, None)?)?;
    if !cfg!(target_os = "macos") {
        file.append(&settings)?;
        file.append(&sep()?)?;
        file.append(&quit)?;
    }

    let edit = Submenu::new(app, "Edit", true)?;
    submenu(app, &mut entries, &edit, EDIT)?;
    edit.append(&sep()?)?;
    edit.append(&PredefinedMenuItem::cut(app, None)?)?;
    edit.append(&PredefinedMenuItem::copy(app, None)?)?;
    edit.append(&PredefinedMenuItem::paste(app, None)?)?;
    edit.append(&PredefinedMenuItem::select_all(app, None)?)?;
    edit.append(&sep()?)?;
    submenu(app, &mut entries, &edit, EDIT_END)?;
    brought(app, &mut entries, &edit, Place::Menu(At::Edit), &all)?;

    let view = Submenu::new(app, "View", true)?;
    submenu(app, &mut entries, &view, VIEW)?;
    brought(app, &mut entries, &view, Place::Menu(At::View), &all)?;
    view.append(&sep()?)?;
    view.append(&PredefinedMenuItem::fullscreen(app, None)?)?;

    let go = Submenu::new(app, "Go", true)?;
    submenu(app, &mut entries, &go, GO)?;
    brought(app, &mut entries, &go, Place::Menu(At::Go), &all)?;
    let object = Submenu::new(app, "Object", true)?;
    submenu(app, &mut entries, &object, OBJECT)?;
    brought(app, &mut entries, &object, Place::Menu(At::Object), &all)?;
    let model = Submenu::new(app, "Model", true)?;
    submenu(app, &mut entries, &model, MODEL)?;
    brought(app, &mut entries, &model, Place::Menu(At::Model), &all)?;
    // What plugins place under Differences goes here too: the two were one menu each once.
    brought(app, &mut entries, &model, Place::Menu(At::Differences), &all)?;

    let window = Submenu::with_id(app, WINDOW_SUBMENU_ID, "Window", true)?;
    window.append(&PredefinedMenuItem::minimize(app, None)?)?;
    window.append(&PredefinedMenuItem::maximize(app, None)?)?;
    let help = Submenu::with_id(app, HELP_SUBMENU_ID, "Help", true)?;
    // The documentation the build came with, in a window of its own.
    help.append(&MenuItem::with_id(app, "help", format!("{name} Help"), true, None::<&str>)?)?;
    if !cfg!(target_os = "macos") {
        help.append(&sep()?)?;
        help.append(&updates)?;
        help.append(&sep()?)?;
        help.append(&about)?;
    }

    for sub in [&file, &edit, &view, &go, &object, &model, &window, &help] {
        menu.append(sub)?;
    }
    Ok((menu, entries, recent))
}

/// Send an event to the window the menu belongs to at the moment.
fn to_front<T: serde::Serialize + Clone>(app: &AppHandle, event: &str, payload: T) {
    if let Some(window) = docs::front(app) {
        let _ = app.emit_to(window.label(), event, payload);
    }
}

/// A menu entry was chosen: the window carries it out.
pub fn chosen(app: &AppHandle, id: &str) {
    if id == "quit" {
        docs::ask_quit(app, true);
    } else if id == "new_window" {
        let app = app.clone();
        std::thread::spawn(move || docs::new_window(&app, docs::front(&app).as_ref(), Vec::new()));
    } else if id == "help" {
        let app = app.clone();
        std::thread::spawn(move || crate::help::show(&app));
    } else if let Some(which) = id.strip_prefix("recent:") {
        let recent = app.state::<Recent>();
        match which.parse::<usize>() {
            Ok(i) => {
                let paths = recent.list.lock().unwrap().get(i).cloned().unwrap_or_default();
                opened(app, paths);
            }
            Err(_) => {
                recent.list.lock().unwrap().clear();
                recent.save();
                let _ = recent.fill(app);
            }
        }
    } else {
        to_front(app, "menu", id);
    }
}

/// A window's state changed: what it is called, and which entries apply now. The menu
/// follows the window in front; the others report again when they get the focus.
#[tauri::command]
pub fn menu_state(app: AppHandle, window: WebviewWindow, entries: State<Entries>, enabled: HashMap<String, bool>, labels: Option<HashMap<String, String>>, title: String) {
    let _ = window.set_title(&title);
    if !docs::is_front(&app, window.label()) {
        return;
    }
    let entries = entries.0.lock().unwrap();
    for (id, on) in enabled {
        if let Some(item) = entries.get(id.as_str()) {
            let _ = item.set_enabled(on);
        }
    }
    // Entries that are called something else in the window in front.
    for (id, text) in labels.unwrap_or_default() {
        if let Some(item) = entries.get(id.as_str()) {
            let _ = item.set_text(text);
        }
    }
}
