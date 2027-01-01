//! One workspace per window. Every window has its own `App`: the model it
//! shows, its edits, its workspace and its rule run. Commands reach it through
//! `Doc`, which looks up the window the call came from. The standards library
//! is shared.
//!
//! This is also where windows are asked before they go. Closing a window asks
//! when its workspace holds something that is not saved. Quitting asks only
//! for workspaces that have a file: one that was never saved is kept as a
//! draft and comes back with the next start.

use crate::workspace::{self, Workspace};
use crate::App;
use cimlens::standards::Library;
use cimlens::store::Store;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::ipc::{CommandArg, CommandItem, InvokeError};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow, WebviewWindowBuilder};

/// The open windows and what each of them shows.
pub struct Docs {
    pub library: Arc<Mutex<Library>>,
    open: Mutex<HashMap<String, Arc<App>>>,
    /// The window that had the focus last: menu entries and files from outside go to it.
    front: Mutex<String>,
    count: AtomicU64,
    /// The app is on its way out: the windows that go now are the ones to come back.
    quitting: AtomicBool,
}

impl Docs {
    /// The first window, which opens the paths given on the command line.
    pub fn new(initial: Vec<String>) -> Docs {
        let docs = Docs { library: Arc::new(Mutex::new(Library::open(None))), open: Mutex::default(), front: Mutex::new("main".into()), count: AtomicU64::new(0), quitting: AtomicBool::new(false) };
        docs.add("main", initial);
        docs
    }

    fn add(&self, label: &str, initial: Vec<String>) {
        let app = App {
            session: Mutex::new(None),
            library: self.library.clone(),
            initial: Mutex::new(initial),
            workspace: Mutex::new(Workspace::default()),
            generation: AtomicU64::new(0),
            running: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            shown: Default::default(),
            asked: Default::default(),
            compared: Mutex::new(None),
            leaving: AtomicBool::new(false),
        };
        self.open.lock().unwrap().insert(label.to_string(), Arc::new(app));
    }

    pub fn of(&self, label: &str) -> Option<Arc<App>> {
        self.open.lock().unwrap().get(label).cloned()
    }

    pub fn all(&self) -> Vec<(String, Arc<App>)> {
        self.open.lock().unwrap().iter().map(|(label, doc)| (label.clone(), doc.clone())).collect()
    }

    pub fn quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }
}

impl App {
    /// Whether closing the window now would lose something: its workspace holds what is not saved.
    pub fn unsaved(&self) -> bool {
        !self.leaving.load(Ordering::SeqCst) && self.dirty()
    }
}

/// The model of the window a command was called from.
pub(crate) struct Doc(Arc<App>);

impl Doc {
    /// The model of a window that is not the one asking: for what works on windows from outside.
    pub(crate) fn of(app: Arc<App>) -> Doc {
        Doc(app)
    }
}

impl std::ops::Deref for Doc {
    type Target = App;
    fn deref(&self) -> &App {
        &self.0
    }
}

impl<'de, R: Runtime> CommandArg<'de, R> for Doc {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let webview = command.message.webview();
        let found = webview.state::<Docs>().of(webview.label());
        found.map(Doc).ok_or_else(|| InvokeError::from("This window has no model"))
    }
}

/// The window menu entries and files from outside are meant for.
pub fn front(app: &AppHandle) -> Option<WebviewWindow> {
    let label = app.state::<Docs>().front.lock().unwrap().clone();
    app.get_webview_window(&label).or_else(|| app.webview_windows().into_values().find(|w| w.label() != crate::help::LABEL))
}

pub fn is_front(app: &AppHandle, label: &str) -> bool {
    front(app).is_some_and(|w| w.label() == label)
}

pub fn focused(app: &AppHandle, label: &str) {
    *app.state::<Docs>().front.lock().unwrap() = label.to_string();
}

/// A window is gone: so is its model. Its draft goes too, unless the app ends with it:
/// then the workspace comes back with the next start.
pub fn closed(app: &AppHandle, label: &str) {
    let docs = app.state::<Docs>();
    let Some(doc) = docs.open.lock().unwrap().remove(label) else { return };
    let last = docs.open.lock().unwrap().is_empty();
    if docs.quitting() {
        return;
    }
    if last {
        workspace::keep_draft(&doc, app);
        // Written with the window still counted: it is what was open.
        docs.open.lock().unwrap().insert(label.to_string(), doc);
        workspace::write_windows(app);
        docs.open.lock().unwrap().remove(label);
    } else {
        doc.drop_unsaved(app);
        workspace::write_windows(app);
    }
}

/// Whether the window has to stay open for now, to ask about what would be lost.
pub fn closing(app: &AppHandle, label: &str) -> bool {
    let stay = app.state::<Docs>().of(label).is_some_and(|doc| doc.unsaved());
    if stay {
        let _ = app.emit_to(label, "menu", "close");
    }
    stay
}

/// Open another window, a little off `beside`, that starts by opening `initial`.
pub fn new_window(app: &AppHandle, beside: Option<&WebviewWindow>, initial: Vec<String>) -> Result<(), String> {
    let docs = app.state::<Docs>();
    let label = format!("doc-{}", docs.count.fetch_add(1, Ordering::SeqCst) + 1);
    let mut config = app.config().app.windows.first().cloned().ok_or("No window is configured")?;
    config.label = label.clone();
    docs.add(&label, initial);
    let built = WebviewWindowBuilder::from_config(app, &config).and_then(|b| b.build());
    let window = built.map_err(|e| {
        docs.open.lock().unwrap().remove(&label);
        e.to_string()
    })?;
    if let Some(beside) = beside {
        if let (Ok(at), Ok(size), Ok(scale)) = (beside.outer_position(), beside.inner_size(), beside.scale_factor()) {
            let step = (28.0 * scale) as i32;
            let _ = window.set_size(size);
            let _ = window.set_position(tauri::PhysicalPosition::new(at.x + step, at.y + step));
        }
    }
    // A new window opens in front; the focus event that says so may not come while the app is in the background.
    focused(app, &label);
    Ok(())
}

/// Quit, unless a workspace with a file holds something that is not saved: then its window asks first.
/// `fresh` starts the round; each window that agrees calls `quit` and the next one is asked.
/// Workspaces that were never saved are not asked about: they are kept as drafts.
pub fn ask_quit(app: &AppHandle, fresh: bool) {
    let docs = app.state::<Docs>();
    let front = docs.front.lock().unwrap().clone();
    let open = docs.all();
    if fresh {
        open.iter().for_each(|(_, doc)| doc.leaving.store(false, Ordering::SeqCst));
        // Before anything is asked: whatever comes of the asking, nothing is lost.
        open.iter().for_each(|(_, doc)| workspace::keep_draft(doc, app));
        workspace::write_windows(app);
    }
    docs.quitting.store(true, Ordering::SeqCst);
    let mut waiting: Vec<&String> = open.iter().filter(|(_, doc)| doc.titled() && doc.unsaved()).map(|(label, _)| label).collect();
    waiting.sort_by_key(|label| **label != front);
    match waiting.first() {
        Some(label) => {
            if let Some(window) = app.get_webview_window(label) {
                let _ = window.set_focus();
            }
            let _ = app.emit_to(label.as_str(), "menu", "quit");
        }
        None => {
            open.iter().for_each(|(_, doc)| workspace::keep_draft(doc, app));
            workspace::write_windows(app);
            crate::update::leave(app);
        }
    }
}

/// This window agreed to quitting, with its workspace saved or (`discard`) without what is not; the others are asked in turn.
#[tauri::command]
pub fn quit(app: Doc, handle: AppHandle, discard: bool) {
    if discard {
        app.drop_unsaved(&handle);
    }
    app.leaving.store(true, Ordering::SeqCst);
    ask_quit(&handle, false);
}

/// Quitting was called off in some window: every window is asked again next time.
#[tauri::command]
pub fn stay(app: AppHandle, docs: tauri::State<Docs>) {
    crate::update::stay(&app);
    docs.quitting.store(false, Ordering::SeqCst);
    for (_, doc) in docs.all() {
        doc.leaving.store(false, Ordering::SeqCst);
        doc.keep_unsaved();
    }
}

/// Close this window after it has settled what becomes of its workspace: saved, or (`discard`) let go.
#[tauri::command]
pub fn close_window(app: Doc, handle: AppHandle, window: WebviewWindow, discard: bool) {
    if discard {
        app.drop_unsaved(&handle);
    }
    app.leaving.store(true, Ordering::SeqCst);
    let _ = window.close();
}

/// Write the model as it stands: every loaded file, with the edited values in place and all
/// else byte for byte. A model of one file becomes the file `target` unless `folder` is set;
/// otherwise `target` becomes a folder with the files in it. A loaded file is never written over.
fn write_model(store: &Store, target: &Path, folder: bool) -> Result<PathBuf, String> {
    let names: Vec<&str> = store.graphs.iter().map(|s| cimlens::names::file_name(&s.name)).collect();
    if let Some(name) = names.iter().enumerate().find_map(|(i, n)| names[..i].contains(n).then_some(n)) {
        return Err(format!("Two of the loaded files are called {name}, so they cannot go into one folder."));
    }
    let io = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
    let mut target = target.to_path_buf();
    let targets: Vec<PathBuf> = if names.len() == 1 && !folder {
        if target.extension().is_none() {
            target.set_extension(Path::new(names[0]).extension().unwrap_or("xml".as_ref()));
        }
        vec![target.clone()]
    } else {
        std::fs::create_dir_all(&target).map_err(|e| io(&target, e))?;
        names.iter().map(|n| target.join(n)).collect()
    };
    let loaded: Vec<PathBuf> = store.graphs.iter().filter_map(|s| PathBuf::from(s.name.split('!').next().unwrap_or(&s.name)).canonicalize().ok()).collect();
    if let Some(hit) = targets.iter().find(|t| t.canonicalize().is_ok_and(|c| loaded.contains(&c))) {
        return Err(format!("{} is one of the loaded files. Choose another name or folder so that it is not written over.", hit.display()));
    }
    for (graph, (source, path)) in store.graphs.iter().zip(&targets).enumerate() {
        // A file goes out as it is unless something in it changed; a graph that was never a file is written afresh.
        let made = cimlens::codec::changed(store, graph).then(|| cimlens::codec::render(store, graph));
        std::fs::write(path, made.as_deref().unwrap_or(&source.data)).map_err(|e| io(path, e))?;
    }
    Ok(target)
}

/// Write the model as it stands to `target`, as files of their own. The workspace stays with the files it has.
#[tauri::command(async)]
pub fn save_model(app: Doc, target: String) -> Result<String, String> {
    let guard = app.session.lock().unwrap();
    let session = guard.as_ref().filter(|s| s.has_model()).ok_or("No model loaded")?;
    Ok(write_model(&session.store, Path::new(&target), false)?.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cimlens::input::{Buf, Source};

    #[test]
    fn a_model_is_written_with_its_edits_and_never_over_itself() {
        let dir = std::env::temp_dir().join(format!("cimlens-write-{}", cimlens::stamp::new_uuid()));
        std::fs::create_dir_all(dir.join("in")).unwrap();
        let doc = |body: &str| format!(r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">{body}</rdf:RDF>"##);
        let eq = doc(r##"<cim:Substation rdf:ID="_s"><cim:IdentifiedObject.name>Alpha</cim:IdentifiedObject.name></cim:Substation>"##);
        let ssh = doc(r##"<cim:Breaker rdf:about="#_b"><cim:Switch.open>false</cim:Switch.open></cim:Breaker>"##);
        let sources = [("m_EQ.xml", &eq), ("m_SSH.xml", &ssh)].map(|(name, text)| {
            let path = dir.join("in").join(name);
            std::fs::write(&path, text).unwrap();
            Source { name: path.display().to_string(), data: Buf::Owned(text.clone().into_bytes()) }
        });
        let (mut store, _) = cimlens::input::build(sources.into()).unwrap();
        let name = (0..store.props.len()).find(|&p| store.value(p) == "Alpha").unwrap();
        store.set(vec![(name as u32, "Beta".into())]).unwrap();

        let out = write_model(&store, &dir.join("out"), false).unwrap();
        assert_eq!(std::fs::read_to_string(out.join("m_EQ.xml")).unwrap(), eq.replace("Alpha", "Beta"));
        assert_eq!(std::fs::read_to_string(out.join("m_SSH.xml")).unwrap(), ssh, "an unchanged file is copied as it is");
        assert!(write_model(&store, &dir.join("in"), false).unwrap_err().contains("one of the loaded files"));
        assert_eq!(std::fs::read_to_string(dir.join("in").join("m_EQ.xml")).unwrap(), eq);
        let _ = std::fs::remove_dir_all(dir);
    }
}
