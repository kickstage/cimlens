//! What others add to CIMlens.
//!
//! A plugin is a crate that implements `Plugin`. When the application starts
//! it is asked once what it brings (`register`): places models come from
//! (`DataSource`), formats a model goes out as (`Exporter`), checks whose
//! findings join the problems list (`Check`) and things to do with a model
//! that get an entry in the menu (`Command`). Each says what it needs to be
//! told first as `Param`s; the application asks for them in a form and hands
//! over what was entered.
//!
//! What a plugin is and what passes between it and the application is
//! defined in `cimlens-plugin`, the crate plugins are written against, and
//! seen again here. This module is the application's side: the plugins it
//! runs with and what each brought (`Plugins`), the loaded model as a plugin
//! reads it (`Model` for a session), and what becomes of a command's outcome.

use crate::build::Input;
use crate::diff::{self, ImportReport};
use crate::names::bare;
use crate::parse::{EXT, NONE, REF, SYM_MASK};
use crate::source::{complete, Registry, Values};
use crate::store::Store;
use crate::view::{RuleResult, Session};
use serde::Serialize;
use serde_json::Value;

pub use cimlens_plugin::{
    Attribute, Check, Command, Context, DataSource, Exporter, File, Finding, Format, Has, Host, Level, Loaded, Menu, Model, Needs, Object, Outcome, Param, Part, Plugin, Reference, Report, Row, Table,
};

const NAME: &str = "IdentifiedObject.name";

/// What a plugin is given for a model loaded here. Plugins read it as a `Model`; the ones that are part
/// of CIMlens can ask for the session behind it (`session`).
pub fn context<'a>(session: &'a Session, selected: Option<String>, progress: &'a dyn Fn(&str)) -> Context<'a> {
    Context::new(session, selected, progress).with_inner(session).with_inner(&session.store)
}

/// The model of a window as the application holds it: behind a lock, and gone while none is loaded.
pub type Desk = std::sync::Mutex<Option<Session>>;

/// What a check that runs without the model held is given to work with: the place the model is kept,
/// to look at when it needs to, and whatever else the application hands over.
pub fn detached<'a>(desk: &'a Desk, progress: &'a dyn Fn(&str)) -> Context<'a> {
    Context::new(&Away, None, progress).with_inner(desk)
}

/// Look at the model for as long as `see` takes. With the model held that is the model at hand; a check
/// that runs without (`Check::detached`) takes hold of it for the look, and the window waits that long.
pub fn look<T>(cx: &Context, see: impl FnOnce(&Session) -> T) -> Result<T, String> {
    if let Some(session) = cx.native::<Session>() {
        return Ok(see(session));
    }
    let desk = cx.native::<Desk>().ok_or_else(|| "This can only be done by a part of CIMlens itself".to_string())?;
    let guard = desk.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.as_ref().map(see).ok_or_else(|| "No model loaded".to_string())
}

/// The model of a check that runs without one held: nothing, whatever is asked.
struct Away;

impl Model for Away {
    fn count(&self) -> usize {
        0
    }
    fn classes(&self) -> Vec<(String, usize)> {
        Vec::new()
    }
    fn files(&self) -> Vec<String> {
        Vec::new()
    }
    fn objects(&self, _: Option<&str>, _: usize, _: usize) -> Vec<Object> {
        Vec::new()
    }
    fn object(&self, _: &str) -> Option<Object> {
        None
    }
    fn attributes(&self, _: &str) -> Vec<Attribute> {
        Vec::new()
    }
    fn incoming(&self, _: &str) -> Vec<Reference> {
        Vec::new()
    }
    fn literal(&self, _: &str, _: &str) -> Option<String> {
        None
    }
    fn iri(&self, _: &str) -> Option<String> {
        None
    }
    fn scan(&self, _: Option<&str>, _: &[&str]) -> Vec<Row> {
        Vec::new()
    }
    fn search(&self, _: &str, _: usize) -> Vec<Object> {
        Vec::new()
    }
}

/// The session behind a context. Only plugins that are compiled in have one: they are part of CIMlens
/// and may use all of it; a plugin that is loaded while the application runs reads the model alone.
pub fn session<'a>(cx: &Context<'a>) -> Result<&'a Session, String> {
    cx.native::<Session>().ok_or_else(|| "This can only be done by a part of CIMlens itself".to_string())
}

fn id_of(st: &Store, res: u32) -> String {
    String::from_utf8_lossy(st.id(res)).into_owned()
}

fn object_of(st: &Store, res: u32) -> Object {
    Object { id: id_of(st, res), class: st.syms[st.class(res) as usize].clone(), name: st.literal(res, NAME).map(|n| n.into_owned()) }
}

/// The objects of the class whose IRI ends in `class`, or all of them.
fn of_class<'a>(st: &'a Store, class: Option<&'a str>) -> impl Iterator<Item = u32> + 'a {
    let ends = |iri: &str, suffix: &str| iri.strip_suffix(suffix).is_some_and(|rest| rest.is_empty() || rest.ends_with(['#', '/']));
    let wanted: Option<Vec<bool>> = class.map(|c| st.syms.iter().map(|iri| ends(iri, c)).collect());
    (0..st.resource_count() as u32).filter(move |&r| wanted.as_ref().is_none_or(|w| w[st.class(r) as usize]))
}

fn has(st: &Store, prop: usize) -> Has {
    let pred = st.props[prop].pred;
    if pred & REF == 0 {
        Has::Literal(st.value(prop).into_owned())
    } else if pred & EXT != 0 {
        Has::Resource(String::from_utf8_lossy(st.text(prop)).into_owned())
    } else {
        match st.targets[prop] {
            NONE => Has::Reference(bare(&String::from_utf8_lossy(st.text(prop))).to_string()),
            target => Has::Reference(id_of(st, target)),
        }
    }
}

impl Model for Session {
    fn count(&self) -> usize {
        self.store.resource_count()
    }

    fn classes(&self) -> Vec<(String, usize)> {
        let st = &self.store;
        st.class_histogram().into_iter().enumerate().filter(|(_, n)| *n > 0).map(|(sym, n)| (st.syms[sym].clone(), n as usize)).collect()
    }

    fn files(&self) -> Vec<String> {
        self.store.graphs.iter().map(|g| g.name.clone()).collect()
    }

    fn objects(&self, class: Option<&str>, offset: usize, limit: usize) -> Vec<Object> {
        let st = &self.store;
        of_class(st, class).skip(offset).take(limit).map(|r| object_of(st, r)).collect()
    }

    fn object(&self, id: &str) -> Option<Object> {
        let st = &self.store;
        st.lookup(id.as_bytes()).map(|r| object_of(st, r))
    }

    fn attributes(&self, id: &str) -> Vec<Attribute> {
        let st = &self.store;
        let Some(res) = st.lookup(id.as_bytes()) else { return Vec::new() };
        st.fragments(res)
            .iter()
            .flat_map(|&f| st.frag_props(f).map(move |p| (f, p)))
            .map(|(f, p)| Attribute { pred: st.syms[(st.props[p].pred & SYM_MASK) as usize].clone(), value: has(st, p), file: st.graph_name(st.frags[f as usize].graph as usize).to_string() })
            .collect()
    }

    fn incoming(&self, id: &str) -> Vec<Reference> {
        let st = &self.store;
        let Some(res) = st.lookup(id.as_bytes()) else { return Vec::new() };
        st.incoming(res).iter().map(|i| Reference { from: id_of(st, st.frag_res[i.frag as usize]), pred: st.syms[(i.pred & SYM_MASK) as usize].clone() }).collect()
    }

    fn literal(&self, id: &str, suffix: &str) -> Option<String> {
        let st = &self.store;
        st.literal(st.lookup(id.as_bytes())?, suffix).map(|v| v.into_owned())
    }

    fn iri(&self, suffix: &str) -> Option<String> {
        self.store.syms.iter().find(|s| s.ends_with(suffix)).cloned()
    }

    fn scan(&self, class: Option<&str>, attributes: &[&str]) -> Vec<Row> {
        let st = &self.store;
        // Which of the attributes asked for a symbol is, told once for all objects.
        let which: Vec<Option<usize>> = st.syms.iter().map(|iri| attributes.iter().position(|a| iri.ends_with(a))).collect();
        of_class(st, class)
            .map(|res| {
                let mut values = vec![None; attributes.len()];
                for &f in st.fragments(res) {
                    for p in st.frag_props(f) {
                        if let Some(at) = which[(st.props[p].pred & SYM_MASK) as usize].filter(|&at| values[at].is_none()) {
                            values[at] = Some(has(st, p).text().to_string());
                        }
                    }
                }
                Row { id: id_of(st, res), class: st.syms[st.class(res) as usize].clone(), values }
            })
            .collect()
    }

    fn search(&self, query: &str, limit: usize) -> Vec<Object> {
        let st = &self.store;
        st.search(query, limit).1.into_iter().map(|r| object_of(st, r)).collect()
    }
}

/// One thing a plugin brought, as the user interface lists it.
#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    /// "exporter", "check" or "command".
    pub kind: &'static str,
    /// The plugin's id and the entry's own, as `plugin/id`: what it is run by.
    pub key: String,
    pub title: String,
    pub params: Vec<Param>,
    pub menu: Menu,
    pub needs: Needs,
    /// Brought by a part of CIMlens itself, which has a place for it already.
    pub standard: bool,
}

/// A plugin as the user interface knows it.
#[derive(Serialize, Clone, Debug)]
pub struct PluginOut {
    pub id: String,
    pub title: String,
    /// Part of CIMlens itself: always there.
    pub standard: bool,
    /// What it brought, each as its kind and title.
    pub brings: Vec<(&'static str, String)>,
}

/// A table as the user interface shows it.
#[derive(Serialize, Debug, Default)]
pub struct TableOut {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Per row the object it is about, as the store numbers it; none where the model has no such object.
    pub res: Vec<Option<u32>>,
}

/// What running a command did, once its changes are made.
#[derive(Serialize, Debug, Default)]
pub struct Done {
    pub message: Option<String>,
    pub table: Option<TableOut>,
    /// The object to show, as the store numbers it.
    pub reveal: Option<u32>,
    /// What became of the changes, when the command made some.
    pub changes: Option<ImportReport>,
}

struct Slot<T: ?Sized> {
    key: String,
    /// The plugin that brought it.
    plugin: String,
    standard: bool,
    item: Box<T>,
}

struct Held {
    plugin: Box<dyn Plugin>,
    standard: bool,
    brings: Vec<(&'static str, String)>,
}

/// The plugins an application runs with, and what each brought. Standard plugins are parts of CIMlens
/// that come as plugins: they are there from the start and stay. The others come and go while it runs.
#[derive(Default)]
pub struct Plugins {
    plugins: Vec<Held>,
    sources: Registry,
    formats: Vec<Slot<dyn Format>>,
    exporters: Vec<Slot<dyn Exporter>>,
    checks: Vec<Slot<dyn Check>>,
    commands: Vec<Slot<dyn Command>>,
}

impl Plugins {
    /// Take the plugins an application is started with. `standard` are parts of CIMlens that
    /// come as plugins; they are run like the others but have their places in the menu already.
    pub fn new(standard: Vec<Box<dyn Plugin>>, plugins: Vec<Box<dyn Plugin>>) -> Plugins {
        let mut out = Plugins::default();
        for plugin in standard {
            out.add(plugin, true).expect("the parts of CIMlens go together");
        }
        for plugin in plugins {
            let title = plugin.title().to_string();
            if let Err(e) = out.add(plugin, false) {
                eprintln!("{title} is left out: {e}");
            }
        }
        out
    }

    /// Take on a plugin and what it brings. One whose id, or whose data source's id, is taken is refused.
    pub fn add(&mut self, plugin: Box<dyn Plugin>, standard: bool) -> Result<(), String> {
        let id = plugin.id().to_string();
        if let Some(held) = self.plugins.iter().find(|h| h.plugin.id() == id) {
            return Err(format!("There is a plugin \"{id}\" already ({})", held.plugin.title()));
        }
        let mut host = Host::default();
        guarded(plugin.title(), || {
            plugin.register(&mut host);
            Ok(())
        })?;
        let mut seen: Vec<&str> = Vec::new();
        for source in &host.sources {
            if self.sources.get(source.id()).is_some() || seen.contains(&source.id()) {
                return Err(format!("Its data source \"{}\" has the id of one that is there already", source.id()));
            }
            seen.push(source.id());
        }
        let key = |own: &str| format!("{id}/{own}");
        let mut brings: Vec<(&'static str, String)> = Vec::new();
        for item in host.sources {
            brings.push(("source", item.title().into()));
            self.sources.add(&id, item);
        }
        for item in host.formats {
            brings.push(("format", item.title().into()));
            self.formats.push(Slot { key: key(item.id()), plugin: id.clone(), standard, item });
        }
        for item in host.exporters {
            brings.push(("exporter", item.title().into()));
            self.exporters.push(Slot { key: key(item.id()), plugin: id.clone(), standard, item });
        }
        for item in host.checks {
            brings.push(("check", item.title().into()));
            self.checks.push(Slot { key: key(item.id()), plugin: id.clone(), standard, item });
        }
        for item in host.commands {
            brings.push(("command", item.title().into()));
            self.commands.push(Slot { key: key(item.id()), plugin: id.clone(), standard, item });
        }
        brings.extend(host.pages.iter().map(|(_, title)| ("page", title.clone())));
        self.plugins.push(Held { plugin, standard, brings });
        Ok(())
    }

    /// Let go of the plugin `id` and all it brought. Standard plugins stay. Whether there was one to let go of.
    pub fn remove(&mut self, id: &str) -> bool {
        let Some(at) = self.plugins.iter().position(|h| h.plugin.id() == id && !h.standard) else { return false };
        self.plugins.remove(at);
        self.sources.remove(id);
        self.formats.retain(|s| s.plugin != id);
        self.exporters.retain(|s| s.plugin != id);
        self.checks.retain(|s| s.plugin != id);
        self.commands.retain(|s| s.plugin != id);
        true
    }

    /// Whether the plugin `id` is among them.
    pub fn has(&self, id: &str) -> bool {
        self.plugins.iter().any(|h| h.plugin.id() == id)
    }

    /// Whether the plugin `id` is a part of CIMlens itself.
    pub fn standard(&self, id: &str) -> bool {
        self.plugins.iter().any(|h| h.standard && h.plugin.id() == id)
    }

    /// The plugins that are not part of CIMlens, by id.
    pub fn added(&self) -> Vec<String> {
        self.plugins.iter().filter(|h| !h.standard).map(|h| h.plugin.id().to_string()).collect()
    }

    /// The data sources of all plugins. They go by their own ids: models opened from one are remembered by it.
    pub fn sources(&self) -> &Registry {
        &self.sources
    }

    /// The format that reads files ending in `extension`, if a plugin brought one.
    pub fn format_for(&self, extension: &str) -> Option<&dyn Format> {
        let wanted = extension.to_ascii_lowercase();
        self.formats.iter().map(|s| s.item.as_ref()).find(|f| f.extensions().contains(&wanted))
    }

    /// What files may end in for a format to read them, without the dot.
    pub fn extensions(&self) -> Vec<String> {
        self.extensions_of(&|_| true)
    }

    /// The same, for the formats of the plugins `runs` says yes to.
    pub fn extensions_of(&self, runs: &dyn Fn(&str) -> bool) -> Vec<String> {
        self.formats.iter().filter(|s| runs(&s.plugin)).flat_map(|s| s.item.extensions()).collect()
    }

    /// Read what is at `paths` as what a model is built from. Every file goes to the format that claims what
    /// it ends in; a folder goes to the first format, which is CIMXML's. A file no format claims is left out.
    pub fn open(&self, paths: &[std::path::PathBuf], progress: &dyn Fn(&str)) -> Result<Vec<Input>, String> {
        self.open_with(paths, &|_| true, progress)
    }

    /// The same, with the formats of the plugins `runs` says yes to: the others' files are left out.
    pub fn open_with(&self, paths: &[std::path::PathBuf], runs: &dyn Fn(&str) -> bool, progress: &dyn Fn(&str)) -> Result<Vec<Input>, String> {
        if let Some(missing) = paths.iter().find(|p| !p.exists()) {
            return Err(format!("{} is not there", missing.display()));
        }
        let ending = |p: &std::path::Path| p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
        let mut inputs: Vec<Input> = Vec::new();
        for (at, slot) in self.formats.iter().enumerate().filter(|(_, slot)| runs(&slot.plugin)) {
            let (format, claimed) = (slot.item.as_ref(), slot.item.extensions());
            // An ending two formats claim goes to the one that came first.
            let first = |e: &String| self.formats[..at].iter().all(|earlier| !earlier.item.extensions().contains(e));
            let own: Vec<&std::path::PathBuf> = paths.iter().filter(|p| if p.is_dir() { at == 0 } else { ending(p).is_some_and(|e| claimed.contains(&e) && first(&e)) }).collect();
            if own.is_empty() {
                continue;
            }
            let names: Vec<String> = own.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let straight = guarded(format.title(), || Ok(format.open(&names, &mut inputs, progress)))?;
            match straight {
                Some(done) => done?,
                None => {
                    let files = own
                        .iter()
                        .filter(|p| p.is_file())
                        .map(|p| Ok(File { name: crate::names::file_name(&p.to_string_lossy()).to_string(), data: std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))? }))
                        .collect::<Result<Vec<File>, String>>()?;
                    inputs.extend(guarded(format.title(), || format.read(files, progress))?.into_iter().map(crate::input::part));
                }
            }
        }
        Ok(inputs)
    }

    /// Read `files`, which end in `extension`, with the format that claims them.
    pub fn read(&self, extension: &str, files: Vec<File>, progress: &dyn Fn(&str)) -> Result<Vec<Part>, String> {
        let format = self.format_for(extension).ok_or_else(|| format!("Nothing reads .{extension} files"))?;
        guarded(format.title(), || format.read(files, progress))
    }

    pub fn list(&self) -> Vec<PluginOut> {
        self.plugins.iter().map(|h| PluginOut { id: h.plugin.id().into(), title: h.plugin.title().into(), standard: h.standard, brings: h.brings.clone() }).collect()
    }

    /// Everything the plugins brought besides data sources, in the order it was registered.
    pub fn entries(&self) -> Vec<Entry> {
        let exporters = self.exporters.iter().map(|s| Entry {
            kind: "exporter",
            key: s.key.clone(),
            title: s.item.title().into(),
            params: s.item.params(),
            menu: Menu::File,
            needs: Needs::Model,
            standard: s.standard,
        });
        let checks = self.checks.iter().map(|s| Entry {
            kind: "check",
            key: s.key.clone(),
            title: s.item.title().into(),
            params: s.item.params(),
            menu: Menu::Model,
            needs: Needs::Model,
            standard: s.standard,
        });
        let commands = self.commands.iter().map(|s| Entry {
            kind: "command",
            key: s.key.clone(),
            title: s.item.title().into(),
            params: s.item.params(),
            menu: s.item.menu(),
            needs: s.item.needs(),
            standard: s.standard,
        });
        exporters.chain(checks).chain(commands).collect()
    }

    /// The files the exporter `key` makes of the model.
    pub fn export(&self, key: &str, cx: &Context, values: &Values) -> Result<Vec<File>, String> {
        let exporter = &find(&self.exporters, key)?.item;
        complete(&exporter.params(), values)?;
        let files = guarded(exporter.title(), || exporter.export(cx, values))?;
        // A name is a name: nothing an exporter says may lead out of the folder the user chose.
        match files.iter().find(|f| f.name.is_empty() || f.name.contains(['/', '\\']) || f.name == "." || f.name == "..") {
            Some(bad) => Err(format!("{} gave a file the name \"{}\", which is not one", exporter.title(), bad.name)),
            None => Ok(files),
        }
    }

    /// What the check `key` finds, in the form the session takes findings in.
    pub fn check(&self, key: &str, cx: &Context, values: &Values) -> Result<Vec<RuleResult>, String> {
        let check = &find(&self.checks, key)?.item;
        complete(&check.params(), values)?;
        let findings = guarded(check.title(), || check.run(cx, values))?;
        Ok(findings
            .into_iter()
            .map(|f| RuleResult {
                set: if f.group.is_empty() { key.to_string() } else { format!("{key}/{}", f.group) },
                rule: f.rule,
                title: f.title,
                doc: f.doc,
                level: f.level.name(),
                // An object is named by its identifier; anything else a finding is about, by its IRI.
                focus: f.object.map(|id| if id.contains("://") || id.starts_with("urn:") { id } else { format!("urn:uuid:{id}") }).unwrap_or_default(),
                path: f.attribute.unwrap_or_default(),
                message: f.message,
                scope: crate::schema::PROFILES.iter().position(|p| *p == f.profile).map_or(0, |at| 1u16 << at),
            })
            .collect())
    }

    /// Run the command `key`. The model is only read; what the command wants changed comes back with the rest.
    pub fn command(&self, key: &str, cx: &Context, values: &Values) -> Result<Outcome, String> {
        let command = &find(&self.commands, key)?.item;
        complete(&command.params(), values)?;
        if command.needs() == Needs::Object && cx.selected.as_deref().and_then(|id| cx.model.object(id)).is_none() {
            return Err(format!("{} needs an object to work on", command.title()));
        }
        guarded(command.title(), || command.run(cx, values))
    }

    /// Put a question of a plugin's own user interface to the plugin `id`.
    /// Whether the check `key` runs without the model held.
    pub fn detached(&self, key: &str) -> bool {
        find(&self.checks, key).is_ok_and(|slot| slot.item.detached())
    }

    pub fn call(&self, id: &str, cx: &Context, method: &str, payload: Value) -> Result<Value, String> {
        let plugin = &self.plugins.iter().find(|h| h.plugin.id() == id).ok_or_else(|| format!("There is no plugin \"{id}\": it is not installed or is switched off"))?.plugin;
        guarded(plugin.title(), || plugin.call(cx, method, payload))
    }
}

fn find<'a, T: ?Sized>(slots: &'a [Slot<T>], key: &str) -> Result<&'a Slot<T>, String> {
    slots.iter().find(|s| s.key == key).ok_or_else(|| format!("There is nothing called \"{key}\": the plugin that brings it is not installed or is switched off"))
}

/// Run a plugin's code so that a panic in it fails what was asked for and nothing else.
fn guarded<T>(title: &str, run: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| Err(format!("{title} failed unexpectedly")))
}

/// Take over what a command came to: make its changes to the model and find the object to show.
pub fn settle(session: &mut Session, outcome: Outcome) -> Result<Done, String> {
    let changes = match &outcome.changes {
        Some(difference) => {
            let report = diff::apply(&mut session.store, difference)?;
            session.edited();
            Some(report)
        }
        None => None,
    };
    let st = &session.store;
    let find = |id: &Option<String>| id.as_deref().and_then(|id| st.lookup(id.as_bytes()));
    let table = outcome.table.map(|t| TableOut { res: (0..t.rows.len()).map(|i| find(t.objects.get(i).unwrap_or(&None))).collect(), columns: t.columns, rows: t.rows });
    Ok(Done { message: outcome.message, table, reveal: find(&outcome.reveal), changes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{Difference, Stmt, Value as Said};
    use crate::fixtures::{prop, store, EQ};
    use crate::source::Loaded;

    const NAME: &str = "http://iec.ch/TC57/2013/CIM-schema-cim16#IdentifiedObject.name";

    struct Files;
    impl DataSource for Files {
        fn id(&self) -> &str {
            "files"
        }
        fn title(&self) -> &str {
            "Files"
        }
        fn params(&self) -> Vec<Param> {
            vec![Param::file("path", "File", &["csv"])]
        }
        fn load(&self, _: &Values, _: &dyn Fn(&str)) -> Result<Loaded, String> {
            Err("not in this test".into())
        }
    }

    struct Names;
    impl Exporter for Names {
        fn id(&self) -> &str {
            "names"
        }
        fn title(&self) -> &str {
            "Names as Text"
        }
        fn params(&self) -> Vec<Param> {
            vec![Param::text("file", "File name", "names.txt")]
        }
        fn export(&self, cx: &Context, values: &Values) -> Result<Vec<File>, String> {
            let names: Vec<String> = cx.model.scan(None, &["IdentifiedObject.name"]).into_iter().filter_map(|r| r.values.into_iter().next().flatten()).collect();
            Ok(vec![File::text(&values["file"], names.join("\n"))])
        }
    }

    struct Shouting;
    impl Check for Shouting {
        fn id(&self) -> &str {
            "shouting"
        }
        fn title(&self) -> &str {
            "Names in Capitals"
        }
        fn run(&self, cx: &Context, _: &Values) -> Result<Vec<Finding>, String> {
            Ok(cx
                .model
                .scan(None, &["IdentifiedObject.name"])
                .into_iter()
                .filter(|r| r.values[0].as_deref().is_some_and(|n| n.chars().any(char::is_uppercase)))
                .map(|r| Finding {
                    rule: "capitals".into(),
                    title: "Name has capitals".into(),
                    level: Level::Warning,
                    object: Some(r.id),
                    attribute: Some(NAME.into()),
                    message: "Names are written small here".into(),
                    ..Default::default()
                })
                .collect())
        }
    }

    struct Rename;
    impl Command for Rename {
        fn id(&self) -> &str {
            "rename"
        }
        fn title(&self) -> &str {
            "Rename…"
        }
        fn menu(&self) -> Menu {
            Menu::Object
        }
        fn needs(&self) -> Needs {
            Needs::Object
        }
        fn params(&self) -> Vec<Param> {
            vec![Param::text("name", "New name", "")]
        }
        fn run(&self, cx: &Context, values: &Values) -> Result<Outcome, String> {
            let subject = cx.selected.clone().ok_or("no object")?;
            if values["name"] == "panic" {
                panic!("as asked");
            }
            let changes = Difference { forward: vec![Stmt { subject: subject.clone(), pred: NAME.into(), value: Said::Literal(values["name"].clone()) }], reverse: Vec::new() };
            Ok(Outcome { message: Some("Renamed".into()), reveal: Some(subject), changes: Some(changes), ..Default::default() })
        }
    }

    struct Demo;
    impl Plugin for Demo {
        fn id(&self) -> &str {
            "demo"
        }
        fn title(&self) -> &str {
            "Demo"
        }
        fn register(&self, host: &mut Host) {
            host.source(Files);
            host.exporter(Names);
            host.check(Shouting);
            host.command(Rename);
        }
        fn call(&self, cx: &Context, method: &str, payload: Value) -> Result<Value, String> {
            match method {
                "count" => Ok(serde_json::json!({ "objects": cx.model.count(), "echo": payload })),
                other => Err(format!("no {other}")),
            }
        }
    }

    fn values(pairs: &[(&str, &str)]) -> Values {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn what_a_plugin_brings_is_listed_and_run() {
        let plugins = Plugins::new(Vec::new(), vec![Box::new(Demo)]);
        assert_eq!(plugins.sources().list()[0].id, "files");
        let entries = plugins.entries();
        let listed: Vec<_> = entries.iter().map(|e| (e.kind, e.key.as_str(), e.menu, e.needs, e.standard)).collect();
        assert_eq!(
            listed,
            [("exporter", "demo/names", Menu::File, Needs::Model, false), ("check", "demo/shouting", Menu::Model, Needs::Model, false), ("command", "demo/rename", Menu::Object, Needs::Object, false)]
        );

        let mut session = Session::new(store(&[("m_EQ.xml", EQ)]));
        let quiet = |_: &str| {};
        let cx = context(&session, Some("l1".into()), &quiet);

        // An exporter answers with files; what it requires must be entered, and a name stays a name.
        assert_eq!(plugins.export("demo/names", &cx, &values(&[("file", "n.txt")])).unwrap(), [File::text("n.txt", "A & B")]);
        assert_eq!(plugins.export("demo/names", &cx, &Values::new()).unwrap_err(), "File name is missing");
        assert!(plugins.export("demo/names", &cx, &values(&[("file", "../n.txt")])).is_err());
        assert!(plugins.export("demo/none", &cx, &Values::new()).is_err());

        // A check's findings are about objects of the model.
        let found = plugins.check("demo/shouting", &cx, &Values::new()).unwrap();
        assert_eq!((found.len(), found[0].focus.as_str(), found[0].level, found[0].set.as_str()), (1, "urn:uuid:l1", "warning", "demo/shouting"));

        // A plugin's own interface asks what it likes.
        assert_eq!(plugins.call("demo", &cx, "count", Value::from(7)).unwrap()["echo"], 7);
        assert!(plugins.call("demo", &cx, "other", Value::Null).is_err());

        // A command reads the model and says what to change; a panic in it is its own failure.
        assert_eq!(plugins.command("demo/rename", &cx, &values(&[("name", "panic")])).unwrap_err(), "Rename… failed unexpectedly");
        assert!(plugins.command("demo/rename", &context(&session, None, &quiet), &values(&[("name", "x")])).is_err());
        let outcome = plugins.command("demo/rename", &cx, &values(&[("name", "line one")])).unwrap();

        // The findings join the problems list, and the changes are made as a step that can be taken back.
        assert_eq!(session.set_rule_results(&found).from_rules, 1);
        let done = settle(&mut session, outcome).unwrap();
        let st = &session.store;
        assert_eq!((done.message.as_deref(), done.reveal, done.changes.unwrap().applied), (Some("Renamed"), st.lookup(b"l1"), 1));
        assert_eq!(st.value(prop(st, "l1", ".name") as usize), "line one");
        session.store.undo();
        assert_eq!(session.store.edit_state().changes, 0);
    }

    #[test]
    fn parts_of_cimlens_that_come_as_plugins_are_marked() {
        let plugins = Plugins::new(vec![Box::new(Demo)], Vec::new());
        assert!(plugins.entries().iter().all(|e| e.standard));
        assert_eq!(plugins.list()[0].title, "Demo");
    }

    /// A format of lines `id name`, read the way a plugin that is not part of CIMlens reads: from the files' bytes.
    struct Lines;

    impl Plugin for Lines {
        fn id(&self) -> &str {
            "lines"
        }
        fn title(&self) -> &str {
            "Lines"
        }
        fn register(&self, host: &mut Host) {
            host.format(Lines);
        }
    }

    impl Format for Lines {
        fn id(&self) -> &str {
            "lines"
        }
        fn title(&self) -> &str {
            "Lines"
        }
        fn extensions(&self) -> Vec<String> {
            vec!["lines".into()]
        }
        fn read(&self, files: Vec<File>, _: &dyn Fn(&str)) -> Result<Vec<Part>, String> {
            Ok(files
                .into_iter()
                .map(|file| {
                    let mut b = crate::build::GraphBuilder::new(&file.name);
                    let (class, name) = (b.sym("http://iec.ch/TC57/2013/CIM-schema-cim16#Substation"), b.sym("http://iec.ch/TC57/2013/CIM-schema-cim16#IdentifiedObject.name"));
                    for line in String::from_utf8_lossy(&file.data).lines() {
                        let (id, called) = line.split_once(' ').unwrap_or((line, ""));
                        b.object(class, id);
                        b.literal(name, called);
                    }
                    Part::Built(b.finish())
                })
                .collect())
        }
    }

    #[test]
    fn files_go_to_the_format_that_claims_them() {
        let plugins = Plugins::new(vec![Box::new(cimlens_cimxml::Cimxml)], vec![Box::new(Lines)]);
        assert_eq!(plugins.extensions(), ["xml", "rdf", "zip", "lines"]);
        let dir = std::env::temp_dir().join(format!("cimlens-open-{}", crate::stamp::new_uuid()));
        std::fs::create_dir_all(dir.join("delivery")).unwrap();
        std::fs::write(dir.join("delivery/m_EQ.xml"), crate::fixtures::EQ).unwrap();
        std::fs::write(dir.join("more.lines"), "s9 South\n").unwrap();
        std::fs::write(dir.join("notes.txt"), "nothing reads this").unwrap();
        // A folder is CIMXML's to walk; the other files go by what they end in, and one nobody claims is left out.
        let inputs = plugins.open(&[dir.join("delivery"), dir.join("more.lines"), dir.join("notes.txt")], &|_| {}).unwrap();
        let (store, _) = Store::build_from(inputs).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(store.graphs.iter().map(|g| (crate::names::file_name(&g.name), g.is_text())).collect::<Vec<_>>(), [("m_EQ.xml", true), ("more.lines", false)]);
        assert_eq!(store.literal(store.lookup(b"s9").unwrap(), "#IdentifiedObject.name").as_deref(), Some("South"));
        assert_eq!(store.literal(store.lookup(b"l1").unwrap(), "#IdentifiedObject.name").as_deref(), Some("A & B"));
        assert!(plugins.open(&[dir.join("gone.xml")], &|_| {}).is_err());
    }

    #[test]
    fn plugins_come_and_go() {
        let mut plugins = Plugins::new(Vec::new(), Vec::new());
        assert!(plugins.entries().is_empty() && !plugins.has("demo"));
        plugins.add(Box::new(Demo), false).unwrap();
        assert_eq!(plugins.list()[0].brings.iter().map(|b| b.0).collect::<Vec<_>>(), ["source", "exporter", "check", "command"]);
        assert_eq!((plugins.entries().len(), plugins.sources().owner("files")), (3, Some("demo")));
        // The same one twice is one too many.
        assert!(plugins.add(Box::new(Demo), false).unwrap_err().contains("already"));
        assert!(plugins.remove("demo") && !plugins.remove("demo"));
        assert!(plugins.entries().is_empty() && plugins.sources().list().is_empty() && plugins.list().is_empty());
        // What is part of CIMlens stays.
        plugins.add(Box::new(Demo), true).unwrap();
        assert!(!plugins.remove("demo") && plugins.has("demo"));
    }
    #[test]
    fn a_plugin_reads_the_model_in_identifiers_and_text() {
        let session = Session::new(store(&[("m_EQ.xml", EQ)]));
        let m: &dyn Model = &session;
        assert_eq!(m.count(), session.store.resource_count());
        assert_eq!(m.files(), ["m_EQ.xml"]);
        let line = m.object("l1").unwrap();
        assert_eq!((line.id.as_str(), crate::names::local(&line.class), line.name.as_deref()), ("l1", "ACLineSegment", Some("A & B")));
        assert!(m.object("none").is_none() && m.attributes("none").is_empty());

        // What the files say about an object, each value as what it is; and who refers to it.
        let said = m.attributes("l1");
        assert!(said.iter().any(|a| a.pred == NAME && a.value == Has::Literal("A & B".into()) && a.file == "m_EQ.xml"));
        for a in said.iter().filter(|a| matches!(a.value, Has::Reference(_))) {
            let Has::Reference(to) = &a.value else { unreachable!() };
            assert!(m.object(to).is_none() || m.incoming(to).iter().any(|r| r.from == "l1" && r.pred == a.pred));
        }

        // Classes and attributes are asked for by how their IRI ends, whole names only.
        assert_eq!(m.iri("IdentifiedObject.name").as_deref(), Some(NAME));
        assert_eq!(m.literal("l1", "IdentifiedObject.name").as_deref(), Some("A & B"));
        let lines = m.objects(Some("ACLineSegment"), 0, 10);
        assert_eq!(lines.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["l1"]);
        assert!(m.objects(Some("LineSegment"), 0, 10).is_empty());
        assert_eq!(m.classes().iter().map(|c| c.1).sum::<usize>(), m.count());

        // One pass gives the values asked for, in the order asked.
        let rows = m.scan(Some("ACLineSegment"), &["IdentifiedObject.name", "No.such"]);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id.as_str(), rows[0].values.as_slice()), ("l1", [Some("A & B".to_string()), None].as_slice()));
        assert_eq!(m.scan(None, &[]).len(), m.count());
        assert_eq!(m.search("l1", 5).iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["l1"]);
    }
}
