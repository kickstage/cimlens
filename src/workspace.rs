//! A workspace: what one is working on, kept in one file.
//!
//! The file names where the data comes from (files, or a data source with
//! what was entered for it, secrets left out), holds the changes made to that
//! data, the profiles written against the standard, and how the window was
//! left. The data itself is not in it and is never written by saving it: the
//! changes are kept as difference statements, per loaded file, and made again
//! when the workspace is opened.
//!
//! Nothing here knows about windows. `capture` turns the edits of a loaded
//! model into what the file keeps; `replay` makes them again on a model read
//! afresh, and says what no longer fits.

use crate::diff::{self, ImportReport, Stmt, Value};
use crate::names::{bare, file_name, local};
use crate::ops::{Delta, Key, Rec};
use crate::parse::{id_hash, Frag, Prop, EXT, REF, SYM_MASK};
use crate::project::Project;
use crate::source::{Registry, Values};
use crate::store::Store;
use crate::structure;
use crate::view::Session;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

pub const FORMAT: &str = "cimlens-workspace";
pub const VERSION: u32 = 1;
/// What workspace files end in, without the dot.
pub const EXTENSION: &str = "cimlens";

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
/// How many reasons a report lists; the rest is counted.
const SHOWN: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct WorkspaceFile {
    pub format: String,
    pub version: u32,
    /// The version of the app that wrote it.
    pub app: String,
    /// Where the data comes from. One at most for now.
    pub sources: Vec<SourceRef>,
    pub schema: SchemaRef,
    /// The profiles of one's own, whole.
    pub projects: Vec<Project>,
    pub active_project: Option<String>,
    /// The edits made to the data, per loaded file.
    pub changes: Vec<FileChanges>,
    /// The installed plugins that are switched on in this workspace. A file from before workspaces
    /// said so has none of this, and runs with every plugin that is installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<Vec<PluginUse>>,
    /// Whether AI clients (of the MCP server) may read and change the data of this workspace: what
    /// the user answered when a client first wanted to. Absent until they have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_clients: Option<bool>,
    pub ui: Ui,
}

/// A plugin a workspace runs with: which, and the version it had when the workspace was saved.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct PluginUse {
    pub id: String,
    pub version: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceRef {
    /// Files, archives and folders, as they were opened.
    Files { paths: Vec<PathRef> },
    /// A data source a plugin brought, with what was entered for it; secrets are never part of it.
    Plugin {
        /// The plugin the source is of: what to install or switch on when the source is not there.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        plugin: String,
        source: String,
        title: String,
        values: Values,
    },
}

/// A path as it was, and as it is from the folder of the workspace file: found again by either
/// when the two were moved together or the workspace alone.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct PathRef {
    /// From the folder of the workspace file, with `/` between the parts.
    pub rel: Option<String>,
    pub abs: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct SchemaRef {
    /// The schema chosen for the data instead of the one its namespace calls for.
    pub picked: Option<String>,
    /// The standard the studio shows while no data is loaded.
    pub base: Option<String>,
}

/// What changed in one loaded file: the statements to add and the ones they replace,
/// as a difference model has them.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct FileChanges {
    /// The file by its name, without folders.
    pub file: String,
    pub forward: Vec<Stmt>,
    pub reverse: Vec<Stmt>,
    /// Prefixes asked for for namespaces the file did not declare: namespace, prefix.
    pub prefixes: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Ui {
    /// "data" or "studio".
    pub mode: String,
    /// The list of the left pane.
    pub tab: String,
    /// The page each tab shows.
    pub tabs: Vec<TabRef>,
    pub front: usize,
}

/// A page by what it shows, in terms that hold when the data is read again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TabRef {
    Object { id: String },
    Def { iri: String },
    Studio,
    Table { class: String },
    Map,
    Diagram { id: String },
    Query,
}

impl WorkspaceFile {
    pub fn new(app: &str) -> WorkspaceFile {
        WorkspaceFile { format: FORMAT.into(), version: VERSION, app: app.into(), ..Default::default() }
    }

    /// Whether there is anything in it worth keeping.
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty() && self.projects.is_empty() && self.changes.is_empty()
    }
}

/// Read a workspace file. One written by a later version is refused: saving it again would drop what this one does not know.
pub fn parse(bytes: &[u8]) -> Result<WorkspaceFile, String> {
    let file: WorkspaceFile = serde_json::from_slice(bytes).map_err(|e| format!("This is not a workspace file: {e}"))?;
    if file.format != FORMAT {
        return Err("This is not a workspace file.".into());
    }
    if file.version > VERSION {
        return Err(format!("This workspace was written by a newer version of the app ({}). Update the app to open it.", if file.app.is_empty() { "unknown" } else { &file.app }));
    }
    Ok(file)
}

pub fn read(path: &Path) -> Result<WorkspaceFile, String> {
    parse(&std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?)
}

/// Write `bytes` beside `path` and move them into place, so that a crash leaves the old file whole.
pub fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let io = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let mut staging = path.as_os_str().to_owned();
    staging.push(".new");
    let staging = PathBuf::from(staging);
    std::fs::write(&staging, bytes).map_err(io)?;
    std::fs::rename(&staging, path).map_err(io)
}

pub fn write(path: &Path, file: &WorkspaceFile) -> Result<(), String> {
    write_whole(path, &serde_json::to_vec_pretty(file).map_err(|e| e.to_string())?)
}

/// `to` as seen from the folder `from`, where both are whole paths with a root in common.
fn relative(from: &Path, to: &Path) -> Option<String> {
    if !from.is_absolute() || !to.is_absolute() {
        return None;
    }
    let (a, b): (Vec<Component>, Vec<Component>) = (from.components().collect(), to.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    // Another drive, or nothing but the root in common: the way there is no shorter than the path itself.
    if same == 0 || !a[..same].iter().any(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let up = std::iter::repeat_n("..".to_string(), a.len() - same);
    let down = b[same..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned());
    let parts: Vec<String> = up.chain(down).collect();
    Some(if parts.is_empty() { ".".into() } else { parts.join("/") })
}

impl PathRef {
    /// `path` as a workspace file in the folder `beside` keeps it; without a folder, as it is.
    pub fn new(path: &Path, beside: Option<&Path>) -> PathRef {
        PathRef { rel: beside.and_then(|dir| relative(dir, path)), abs: path.to_string_lossy().into_owned() }
    }

    /// Where the path is now, for a workspace file in the folder `beside`: beside it where it is found there, else where it was.
    pub fn resolve(&self, beside: Option<&Path>) -> PathBuf {
        let near = beside.zip(self.rel.as_deref()).map(|(dir, rel)| rel.split('/').fold(dir.to_path_buf(), |at, part| if part == "." { at } else { at.join(part) }));
        match near {
            Some(p) if p.exists() => p,
            _ => PathBuf::from(&self.abs),
        }
    }
}

impl SourceRef {
    /// The same with nothing in it that must not be kept: what a hand-edited file may hold is not trusted.
    pub fn cleaned(self, registry: &Registry) -> SourceRef {
        match self {
            // A source that is not there now, its plugin switched off or gone, is kept as the file has it:
            // nothing is asked of it, and it is cleaned when it is there again.
            SourceRef::Plugin { plugin, source, title, values } if registry.get(&source).is_some() => {
                let values = registry.storable(&source, &values);
                SourceRef::Plugin { plugin: registry.owner(&source).map(String::from).filter(|o| !o.is_empty()).unwrap_or(plugin), source, title, values }
            }
            files => files,
        }
    }
}

/// The graph a file of this name was loaded as, where there is exactly one.
fn graph_of(st: &Store, file: &str) -> Option<usize> {
    let mut found = (0..st.graphs.len()).filter(|&g| file_name(&st.graphs[g].name) == file);
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// The edits made to a model, per file that has some: values, and objects, attributes and references added, removed and set.
pub fn capture(store: &Store) -> Vec<FileChanges> {
    let mut out = Vec::new();
    for doc in structure::difference_models(store, "", String::new) {
        let Ok(d) = diff::parse(&doc.text) else { continue };
        if d.forward.is_empty() && d.reverse.is_empty() {
            continue;
        }
        let mut prefixes: Vec<(String, String)> = match graph_of(store, &doc.source) {
            Some(g) => store.edits.structure.prefixes.iter().filter(|((graph, _), _)| *graph == g).map(|((_, space), prefix)| (space.clone(), prefix.clone())).collect(),
            None => Vec::new(),
        };
        prefixes.sort();
        out.push(FileChanges { file: doc.source, forward: d.forward, reverse: d.reverse, prefixes });
    }
    out
}

/// What making changes again came to.
#[derive(Default, Debug)]
pub struct Replayed {
    pub report: ImportReport,
    /// Changes that found nothing to be made on: their file is not loaded, or their object is gone.
    /// They are still part of the workspace, to be kept with it until they are let go.
    pub orphans: Vec<FileChanges>,
}

fn written(v: &Value) -> &str {
    match v {
        Value::Literal(v) | Value::Resource(v) => v,
    }
}

/// Whether a resource is one of the model's objects, by how it is written, and not a value of an enumeration.
fn internal(v: &str) -> bool {
    v.starts_with('#') || v.starts_with("urn:uuid:")
}

/// The value of a property in the terms a statement gives one.
fn now(st: &Store, pi: usize) -> String {
    let p = &st.props[pi];
    if p.pred & REF == 0 {
        st.value(pi).into_owned()
    } else {
        String::from_utf8_lossy(st.text(pi)).into_owned()
    }
}

fn holds(st: &Store, pi: usize, v: &Value) -> bool {
    let p = &st.props[pi];
    match v {
        Value::Literal(v) => p.pred & REF == 0 && st.value(pi) == v.as_str(),
        Value::Resource(v) if p.pred & (REF | EXT) == REF => internal(v) && st.text(pi) == bare(v).as_bytes(),
        Value::Resource(v) => p.pred & REF != 0 && st.text(pi) == v.as_bytes(),
    }
}

/// A property that says `stmt`, with its text kept in the store.
fn prop_for(st: &mut Store, stmt: &Stmt) -> Prop {
    let (flags, text) = match &stmt.value {
        Value::Literal(v) => (0, v.as_bytes().to_vec()),
        Value::Resource(v) if internal(v) => (REF, bare(v).as_bytes().to_vec()),
        Value::Resource(v) => (REF | EXT, v.as_bytes().to_vec()),
    };
    let (off, len) = st.append(&text);
    Prop { pred: st.sym(&stmt.pred) | flags, len, off }
}

/// What is to be done to one fragment that stays.
#[derive(Default)]
struct Reshape {
    /// Properties that go, by index.
    gone: Vec<usize>,
    /// Statements that come.
    come: Vec<Stmt>,
    /// References pointed elsewhere: the property and the identifier it names from now on.
    moved: Vec<(usize, String)>,
}

/// Make `changes` again on a model read afresh, as steps that can be taken back like any other:
/// one for the values, one for everything else. What the model has already is passed over; what
/// no longer fits is reported, and what finds no object to be made on comes back as orphans.
pub fn replay(mut s: Session, changes: &[FileChanges]) -> (Session, Replayed) {
    let mut out = Replayed::default();
    let skip = |report: &mut ImportReport, why: String| {
        report.skipped_total += 1;
        if report.skipped.len() < SHOWN {
            report.skipped.push(why);
        }
    };
    let mut values: Vec<(u32, String)> = Vec::new();
    let mut remove: Vec<Key> = Vec::new();
    let mut added: Vec<(usize, String, String, Vec<Stmt>)> = Vec::new();
    let mut reshape: HashMap<u32, Reshape> = HashMap::new();
    let mut hints = Vec::new();
    // What goes into the structural step, to come back as orphans should the step not fit.
    let mut structural: Vec<FileChanges> = Vec::new();

    for c in changes {
        let st = &s.store;
        out.report.statements += c.forward.len() + c.reverse.iter().filter(|r| !c.forward.iter().any(|f| f.subject == r.subject && f.pred == r.pred)).count();
        let Some(graph) = graph_of(st, &c.file) else {
            skip(&mut out.report, format!("{}: the file is not among the loaded ones", c.file));
            out.orphans.push(c.clone());
            continue;
        };
        let mut orphan = FileChanges { file: c.file.clone(), prefixes: c.prefixes.clone(), ..Default::default() };
        let mut held = FileChanges { file: c.file.clone(), prefixes: c.prefixes.clone(), ..Default::default() };
        let mut subjects: Vec<&str> = Vec::new();
        let mut seen = HashSet::new();
        for stmt in c.reverse.iter().chain(&c.forward) {
            if seen.insert(stmt.subject.as_str()) {
                subjects.push(&stmt.subject);
            }
        }
        for subject in subjects {
            let forward: Vec<&Stmt> = c.forward.iter().filter(|x| x.subject == subject).collect();
            let reverse: Vec<&Stmt> = c.reverse.iter().filter(|x| x.subject == subject).collect();
            let frags: Vec<u32> = st.lookup(subject.as_bytes()).map(|res| st.fragments(res).iter().copied().filter(|&fi| st.frags[fi as usize].graph as usize == graph).collect()).unwrap_or_default();
            let hold = |into: &mut FileChanges| {
                into.forward.extend(forward.iter().map(|x| (*x).clone()));
                into.reverse.extend(reverse.iter().map(|x| (*x).clone()));
            };

            // An object that comes: its class and everything the file says about it.
            if let Some(class) = forward.iter().find(|x| x.pred == RDF_TYPE) {
                if !frags.is_empty() {
                    out.report.unchanged += forward.len();
                    continue;
                }
                let props = forward.iter().filter(|x| x.pred != RDF_TYPE).map(|x| (*x).clone()).collect();
                added.push((graph, subject.to_string(), written(&class.value).to_string(), props));
                hold(&mut held);
                continue;
            }
            // An object that goes.
            if reverse.iter().any(|x| x.pred == RDF_TYPE) {
                if frags.is_empty() {
                    out.report.unchanged += 1;
                } else {
                    remove.extend(frags.iter().map(|&fi| st.frags[fi as usize].id_off));
                    hold(&mut held);
                }
                continue;
            }
            // An object that stays, with other statements.
            if frags.is_empty() {
                skip(&mut out.report, format!("{subject}: the object is not in {} any more", c.file));
                hold(&mut orphan);
                continue;
            }
            let own: Vec<usize> = frags.iter().flat_map(|&fi| st.frag_props(fi)).collect();
            let mut taken: HashSet<usize> = HashSet::new();
            let mut preds: Vec<&str> = Vec::new();
            for stmt in reverse.iter().chain(&forward) {
                if !preds.contains(&stmt.pred.as_str()) {
                    preds.push(&stmt.pred);
                }
            }
            let mut touched = false;
            for pred in preds {
                let was: Vec<&&Stmt> = reverse.iter().filter(|x| x.pred == pred).collect();
                let is: Vec<&&Stmt> = forward.iter().filter(|x| x.pred == pred).collect();
                let attribute = local(pred);
                for i in 0..was.len().max(is.len()) {
                    let (old, new) = (was.get(i), is.get(i));
                    // The property the statement is about: the one with the value it replaces, else any of the attribute.
                    let of_pred = |taken: &HashSet<usize>| own.iter().copied().filter(|pi| !taken.contains(pi) && st.syms[(st.props[*pi].pred & SYM_MASK) as usize] == pred).collect::<Vec<usize>>();
                    let candidates = of_pred(&taken);
                    match (old, new) {
                        (_, Some(new)) => {
                            if let Some(&pi) = candidates.iter().find(|&&pi| holds(st, pi, &new.value)) {
                                taken.insert(pi);
                                out.report.unchanged += 1;
                                continue;
                            }
                            let at = old.and_then(|old| candidates.iter().copied().find(|&pi| holds(st, pi, &old.value))).or(old.and(candidates.first().copied()));
                            let Some(pi) = at else {
                                // Not set here: it is given. Where it was to replace something, that is gone already.
                                reshape.entry(st.frag_of(own[0])).or_default().come.push((**new).clone());
                                touched = true;
                                continue;
                            };
                            taken.insert(pi);
                            let p = &st.props[pi];
                            if let Some(old) = old.filter(|old| !holds(st, pi, &old.value)) {
                                out.report.conflicts.push(format!("{subject} {attribute}: the workspace replaces \"{}\", the file now has \"{}\"", written(&old.value), now(st, pi)));
                            }
                            match &new.value {
                                Value::Literal(v) if p.pred & REF == 0 => {
                                    if st.editable(pi) {
                                        values.push((pi as u32, v.clone()));
                                    } else {
                                        skip(&mut out.report, format!("{subject} {attribute}: an empty element cannot be given a value yet"));
                                        orphan.forward.push((**new).clone());
                                        orphan.reverse.extend(old.map(|o| (**o).clone()));
                                    }
                                }
                                Value::Resource(v) if p.pred & (REF | EXT) == (REF | EXT) && !internal(v) => values.push((pi as u32, v.clone())),
                                Value::Resource(v) if p.pred & (REF | EXT) == REF && internal(v) => {
                                    reshape.entry(st.frag_of(pi)).or_default().moved.push((pi, bare(v).to_string()));
                                    touched = true;
                                }
                                _ => {
                                    // A text where the file has a reference, or the other way round: the old one goes, the new one comes.
                                    let r = reshape.entry(st.frag_of(pi)).or_default();
                                    r.gone.push(pi);
                                    r.come.push((**new).clone());
                                    touched = true;
                                }
                            }
                        }
                        (Some(old), None) => {
                            let at = candidates.iter().copied().find(|&pi| holds(st, pi, &old.value)).or(candidates.first().copied());
                            match at {
                                Some(pi) => {
                                    taken.insert(pi);
                                    reshape.entry(st.frag_of(pi)).or_default().gone.push(pi);
                                    touched = true;
                                }
                                None => out.report.unchanged += 1,
                            }
                        }
                        (None, None) => {}
                    }
                }
            }
            if touched {
                hold(&mut held);
            }
        }
        hints.extend(c.prefixes.iter().map(|(space, prefix)| ((graph, space.clone()), prefix.clone())));
        if !orphan.forward.is_empty() || !orphan.reverse.is_empty() {
            out.orphans.push(orphan);
        }
        if !held.forward.is_empty() || !held.reverse.is_empty() {
            structural.push(held);
        }
    }

    // Values first: the numbers their properties go by hold until the tables are rewritten.
    let wanted = values.len();
    match s.store.set(values) {
        Ok(n) => {
            out.report.applied += n;
            out.report.unchanged += wanted - n;
        }
        Err(e) => skip(&mut out.report, e),
    }

    // Then what the model is made of, as one change.
    let st = &mut s.store;
    let gone: HashSet<Key> = remove.iter().copied().collect();
    let mut delta = Delta { remove, ..Default::default() };
    let mut count = delta.remove.len();
    for (fi, r) in reshape {
        let f = st.frags[fi as usize];
        if gone.contains(&f.id_off) {
            continue;
        }
        let stay: Vec<usize> = st.frag_props(fi).filter(|pi| !r.gone.contains(pi)).collect();
        if !r.gone.is_empty() || !r.come.is_empty() {
            let mut props: Vec<Prop> = stay.iter().map(|&pi| st.props[pi]).collect();
            for stmt in &r.come {
                props.push(prop_for(st, stmt));
            }
            delta.props.push((f.id_off, props));
        }
        for (pi, id) in &r.moved {
            if let Some(place) = stay.iter().position(|x| x == pi) {
                delta.values.push((f.id_off, place as u32, Some(id.clone())));
            }
        }
        count += r.gone.len() + r.come.len() + r.moved.len();
    }
    for (graph, id, class, props) in added {
        // After the last of its graph that stays.
        let after = st.graph_frags(graph).rev().map(|fi| st.frags[fi].id_off).find(|key| !gone.contains(key));
        let (id_off, id_len) = st.append(id.as_bytes());
        let frag = Frag { id_off, id_len, id_hash: id_hash(id.as_bytes()), class: st.sym(&class), prop_start: 0, prop_len: 0, graph: graph as u32 };
        let props: Vec<Prop> = props.iter().map(|stmt| prop_for(st, stmt)).collect();
        count += 1 + props.len();
        delta.add.push(Rec { frag, props, values: Vec::new(), after });
    }
    if delta.is_empty() {
        s.edited();
        return (s, out);
    }
    match structure::hinted(s, delta, None, None, hints) {
        Ok(s) => {
            out.report.applied += count;
            (s, out)
        }
        Err((mut s, e)) => {
            skip(&mut out.report, format!("Objects, attributes and references could not be put back: {e}"));
            out.orphans.extend(structural);
            s.edited();
            (s, out)
        }
    }
}

/// The changes of a workspace as they are to be kept: what the model holds, and with it what
/// found no place in it, file by file.
pub fn merged(mut made: Vec<FileChanges>, orphans: &[FileChanges]) -> Vec<FileChanges> {
    for o in orphans {
        match made.iter_mut().find(|c| c.file == o.file) {
            Some(c) => {
                c.forward.extend(o.forward.iter().cloned());
                c.reverse.extend(o.reverse.iter().cloned());
                for p in &o.prefixes {
                    if !c.prefixes.contains(p) {
                        c.prefixes.push(p.clone());
                    }
                }
            }
            None => made.push(o.clone()),
        }
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{prop, store};
    use crate::source::{DataSource, Loaded, Param};

    const HEAD: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
"##;
    const EQ: &str = r##"  <cim:Substation rdf:ID="_s1"><cim:IdentifiedObject.name>North</cim:IdentifiedObject.name></cim:Substation>
  <cim:Substation rdf:ID="_s2"><cim:IdentifiedObject.name>South</cim:IdentifiedObject.name></cim:Substation>
  <cim:VoltageLevel rdf:ID="_v1">
    <cim:IdentifiedObject.name>380</cim:IdentifiedObject.name>
    <cim:VoltageLevel.Substation rdf:resource="#_s1"/>
  </cim:VoltageLevel>
  <cim:Breaker rdf:ID="_b1">
    <cim:IdentifiedObject.mRID>b1</cim:IdentifiedObject.mRID>
    <cim:IdentifiedObject.name>Q0</cim:IdentifiedObject.name>
    <cim:Switch.kind rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#Kind.open"/>
    <cim:Equipment.EquipmentContainer rdf:resource="#_v1"/>
  </cim:Breaker>
  <cim:Terminal rdf:ID="_t1">
    <cim:IdentifiedObject.name>T1</cim:IdentifiedObject.name>
    <cim:Terminal.ConductingEquipment rdf:resource="#_b1"/>
  </cim:Terminal>
  <cim:RegulatingControl rdf:ID="_rc">
    <cim:IdentifiedObject.name>RC</cim:IdentifiedObject.name>
    <cim:RegulatingControl.Terminal rdf:resource="#_t1"/>
  </cim:RegulatingControl>
"##;
    const SSH: &str = "  <cim:Breaker rdf:about=\"#_b1\"><cim:Switch.open>false</cim:Switch.open></cim:Breaker>\n";
    const CIM: &str = "http://iec.ch/TC57/2013/CIM-schema-cim16#";

    fn docs() -> (String, String) {
        (format!("{HEAD}{EQ}</rdf:RDF>\n"), format!("{HEAD}{SSH}</rdf:RDF>\n"))
    }

    fn session_of(eq: &str, ssh: &str) -> Session {
        Session::new(store(&[("in/m_EQ.xml", eq), ("in/m_SSH.xml", ssh)]))
    }

    fn session() -> Session {
        let (eq, ssh) = docs();
        session_of(&eq, &ssh)
    }

    fn ok<T>(r: Result<T, (Session, String)>) -> T {
        r.map_err(|(_, e)| e).unwrap()
    }

    fn text(st: &Store, file: usize) -> String {
        String::from_utf8_lossy(&crate::codec::render(st, file)).into_owned()
    }

    /// What every object says, file by file, whatever order the objects stand in.
    fn said(st: &Store) -> Vec<String> {
        let mut all = Vec::new();
        for (fi, f) in st.frags.iter().enumerate() {
            let id = String::from_utf8_lossy(st.bytes(f.id_off, f.id_len)).into_owned();
            let mut props: Vec<String> = st.frag_props(fi as u32).map(|pi| format!("{}={}", local(&st.syms[(st.props[pi].pred & SYM_MASK) as usize]), now(st, pi))).collect();
            props.sort();
            all.push(format!("{} {} {} [{}]", f.graph, id, local(&st.syms[f.class as usize]), props.join(", ")));
        }
        all.sort();
        all
    }

    /// Keep the edits of `edited` as a workspace would, read them back, and make them again on the files as they were.
    fn round_trip(edited: &Session) -> (Session, Replayed) {
        let file = WorkspaceFile { changes: capture(&edited.store), ..WorkspaceFile::new("test") };
        let back = parse(&serde_json::to_vec_pretty(&file).unwrap()).unwrap();
        assert_eq!(back, file);
        replay(session(), &back.changes)
    }

    fn clean(r: &Replayed) {
        assert!(r.orphans.is_empty() && r.report.skipped_total == 0 && r.report.conflicts.is_empty(), "{:?}", r.report);
    }

    #[test]
    fn a_workspace_file_reads_back_and_a_newer_one_is_refused() {
        let mut file = WorkspaceFile::new("0.0.1");
        assert!(file.is_empty());
        file.sources.push(SourceRef::Files { paths: vec![PathRef { rel: Some("data/m.zip".into()), abs: "/x/data/m.zip".into() }] });
        file.schema.picked = Some("cgmes-3.0".into());
        file.projects.push(Project::new("ours", "Ours", "http://example.org/ours#", "ours").unwrap());
        file.active_project = Some("ours".into());
        file.changes.push(FileChanges {
            file: "m_EQ.xml".into(),
            forward: vec![Stmt { subject: "a".into(), pred: format!("{CIM}X.y"), value: Value::Literal("1".into()) }],
            reverse: Vec::new(),
            prefixes: vec![("http://example.org/ours#".into(), "ours".into())],
        });
        file.ui = Ui { mode: "studio".into(), tab: "classes".into(), tabs: vec![TabRef::Object { id: "a".into() }, TabRef::Studio, TabRef::Table { class: "Breaker".into() }], front: 1 };
        let bytes = serde_json::to_vec_pretty(&file).unwrap();
        assert_eq!(parse(&bytes).unwrap(), file);
        assert!(!file.is_empty());

        // What a later version adds is not known here; fields this version adds later are not missed in an old file.
        assert_eq!(parse(br#"{"format":"cimlens-workspace","version":1}"#).unwrap().sources, []);
        assert!(parse(br#"{"format":"cimlens-workspace","version":2,"app":"9.0"}"#).unwrap_err().contains("newer version of the app (9.0)"));
        assert!(parse(br#"{"format":"something-else","version":1}"#).is_err());
        assert!(parse(b"<rdf:RDF/>").is_err());

        let dir = std::env::temp_dir().join(format!("cimlens-workspace-{}", crate::stamp::new_uuid()));
        let path = dir.join("deep").join("w.cimlens");
        write(&path, &file).unwrap();
        write(&path, &file).unwrap();
        assert_eq!(read(&path).unwrap(), file);
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "nothing is left beside it");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn paths_are_found_beside_the_workspace_or_where_they_were() {
        let root = std::env::temp_dir().join(format!("cimlens-paths-{}", crate::stamp::new_uuid())).canonicalize().unwrap_or_else(|_| std::env::temp_dir());
        let root = if root.ends_with(std::env::temp_dir().file_name().unwrap_or_default()) { root.join(format!("cimlens-paths-{}", crate::stamp::new_uuid())) } else { root };
        let (one, two) = (root.join("one"), root.join("two"));
        std::fs::create_dir_all(one.join("data")).unwrap();
        std::fs::write(one.join("data").join("m.xml"), "x").unwrap();
        let kept = PathRef::new(&one.join("data").join("m.xml"), Some(&one));
        assert_eq!(kept.rel.as_deref(), Some("data/m.xml"));
        assert_eq!(PathRef::new(&root.join("else").join("m.xml"), Some(&one)).rel.as_deref(), Some("../else/m.xml"));
        assert_eq!(PathRef::new(&one.join("data"), None).rel, None, "a workspace that has no place yet keeps paths as they are");
        assert_eq!(kept.resolve(Some(&one)), one.join("data").join("m.xml"));

        // The folder moves as a whole: the data is found beside the workspace again.
        std::fs::rename(&one, &two).unwrap();
        assert_eq!(kept.resolve(Some(&two)), two.join("data").join("m.xml"));
        // The workspace alone moves: the data is where it was.
        std::fs::create_dir_all(root.join("three")).unwrap();
        std::fs::rename(&two, &one).unwrap();
        assert_eq!(kept.resolve(Some(&root.join("three"))), one.join("data").join("m.xml"));
        assert_eq!(kept.resolve(None), one.join("data").join("m.xml"));
        let _ = std::fs::remove_dir_all(root);
    }

    struct Fake;

    impl DataSource for Fake {
        fn id(&self) -> &str {
            "fake"
        }
        fn title(&self) -> &str {
            "Fake"
        }
        fn params(&self) -> Vec<Param> {
            vec![Param::text("host", "Host", "localhost"), Param::secret("password", "Password")]
        }
        fn load(&self, _: &Values, _: &dyn Fn(&str)) -> Result<Loaded, String> {
            Err("not asked".into())
        }
    }

    #[test]
    fn a_secret_in_a_workspace_file_is_not_taken_in() {
        let registry = Registry::new(vec![Box::new(Fake)]);
        let values: Values = [("host".to_string(), "db".to_string()), ("password".to_string(), "x".to_string())].into();
        let SourceRef::Plugin { values, .. } = (SourceRef::Plugin { plugin: String::new(), source: "fake".into(), title: "db".into(), values }).cleaned(&registry) else { unreachable!() };
        assert_eq!(values.into_iter().collect::<Vec<_>>(), [("host".to_string(), "db".to_string())]);
        // A source that is not there, its plugin switched off or gone, stays as the file has it: the workspace still says where its data was.
        let SourceRef::Plugin { plugin, values, .. } =
            (SourceRef::Plugin { plugin: "p".into(), source: "other".into(), title: String::new(), values: [("a".to_string(), "b".to_string())].into() }).cleaned(&registry)
        else {
            unreachable!()
        };
        assert_eq!((plugin.as_str(), values.len()), ("p", 1));
    }

    #[test]
    fn values_are_made_again_and_count_as_saved() {
        let mut s = session();
        let kind = format!("{CIM}Kind.closed");
        s.store.set(vec![(prop(&s.store, "v1", ".name"), "400 < 380".to_string()), (prop(&s.store, "b1", ".kind"), kind.clone())]).unwrap();
        let open = s
            .store
            .fragments(s.store.lookup(b"b1").unwrap())
            .iter()
            .flat_map(|&fi| s.store.frag_props(fi))
            .find(|&pi| s.store.syms[(s.store.props[pi].pred & SYM_MASK) as usize].ends_with("Switch.open"))
            .unwrap();
        s.store.set(vec![(open as u32, "true".to_string())]).unwrap();
        let kept = capture(&s.store);
        assert_eq!(kept.iter().map(|c| (c.file.as_str(), c.forward.len(), c.reverse.len())).collect::<Vec<_>>(), [("m_EQ.xml", 2, 2), ("m_SSH.xml", 1, 1)]);

        let (again, r) = round_trip(&s);
        clean(&r);
        assert_eq!((r.report.statements, r.report.applied, r.report.unchanged), (3, 3, 0));
        assert_eq!((text(&again.store, 0), text(&again.store, 1)), (text(&s.store, 0), text(&s.store, 1)));
        assert_eq!(again.store.edit_state().changes, 3);
        // Made again on the model that has them, nothing is left to do, and nothing counts as changed.
        let before = again.store.edits.revision();
        let (again, r) = replay(again, &kept);
        assert_eq!((r.report.applied, r.report.unchanged, again.store.edits.revision()), (0, 3, before));
        // The revision tells a model that is as it was saved from one that changed since, whichever way.
        let mut again = again;
        again.store.undo();
        assert_ne!(again.store.edits.revision(), before);
    }

    #[test]
    fn objects_deleted_with_what_belongs_to_them_are_gone_again() {
        let s = session();
        let b1 = s.store.lookup(b"b1").unwrap();
        let (s, _) = ok(structure::delete(s, b1, true));
        let (again, r) = round_trip(&s);
        clean(&r);
        assert_eq!((text(&again.store, 0), text(&again.store, 1)), (text(&s.store, 0), text(&s.store, 1)));
        assert_eq!((again.store.dangling(), again.store.edit_state().changes), (0, s.store.edit_state().changes));
        // It is a step like any other: taken back, the files are what they were.
        let (again, _) = ok(structure::travel(again, true));
        let (eq, ssh) = docs();
        assert_eq!((text(&again.store, 0), text(&again.store, 1)), (eq, ssh));
    }

    #[test]
    fn copies_references_and_new_attributes_are_made_again() {
        let mut s = session();
        s.store.set(vec![(prop(&s.store, "t1", ".name"), "T9".to_string())]).unwrap();
        let v1 = s.store.lookup(b"v1").unwrap();
        let (s, _) = ok(structure::copy(s, v1, true, "380 copy"));
        let (at, s2) = (prop(&s.store, "v1", "VoltageLevel.Substation"), s.store.lookup(b"s2").unwrap());
        let (s, _) = ok(structure::set_reference(s, at, s2));
        let b1 = s.store.lookup(b"b1").unwrap();
        let (s, _) = ok(structure::add_attribute(s, b1, "http://example.org/ext#Breaker.note", "a < b", None, "ext"));
        let (s1, to) = (s.store.lookup(b"s1").unwrap(), s.store.lookup(b"v1-copy").unwrap());
        let (s, _) = ok(structure::add_attribute(s, s1, "http://example.org/ext#Substation.Twin", "", Some(to), "ext"));

        let kept = capture(&s.store);
        assert_eq!(kept[0].prefixes, [("http://example.org/ext#".to_string(), "ext".to_string())]);
        let (again, r) = round_trip(&s);
        clean(&r);
        assert_eq!(said(&again.store), said(&s.store));
        assert_eq!((again.store.dangling(), again.store.edit_state().changes), (0, s.store.edit_state().changes));
        // The namespace the files did not know is declared under the prefix that was asked for.
        let now = text(&again.store, 0);
        assert!(now.contains("xmlns:ext=\"http://example.org/ext#\"") && now.contains("<ext:Breaker.note>a &lt; b</ext:Breaker.note>"), "{now}");
        assert!(now.contains("<cim:VoltageLevel.Substation rdf:resource=\"#_s2\"/>") && now.contains("<ext:Substation.Twin rdf:resource=\"#_v1-copy\"/>"), "{now}");
        // Written and read, it is the model the edits were made on.
        let read = store(&[("m_EQ.xml", &now), ("m_SSH.xml", &text(&again.store, 1))]);
        assert_eq!(read.dangling(), 0);
        // What was kept of the model made again is what was kept of the first.
        let mut second = capture(&again.store);
        let mut first = kept;
        for c in first.iter_mut().chain(second.iter_mut()) {
            c.forward.sort_by_key(|x| format!("{x:?}"));
            c.reverse.sort_by_key(|x| format!("{x:?}"));
        }
        assert_eq!(second, first);
    }

    #[test]
    fn what_changed_under_the_workspace_is_said_and_what_lost_its_object_is_kept() {
        let mut s = session();
        s.store.set(vec![(prop(&s.store, "v1", ".name"), "400".to_string()), (prop(&s.store, "rc", ".name"), "RC2".to_string())]).unwrap();
        let t1 = s.store.lookup(b"t1").unwrap();
        let (s, _) = ok(structure::add_attribute(s, t1, &format!("{CIM}Terminal.sequenceNumber"), "1", None, ""));
        let kept = capture(&s.store);

        // Meanwhile the files changed: the level has another name, the control and the terminal are gone.
        let (eq, ssh) = docs();
        let eq = eq.replace(">380<", ">220<");
        let cut = |doc: &str, from: &str, to: &str| format!("{}{}", &doc[..doc.find(from).unwrap()], &doc[doc.find(to).unwrap() + to.len()..]);
        let eq = cut(&cut(&eq, "  <cim:RegulatingControl", "</cim:RegulatingControl>\n"), "  <cim:Terminal", "</cim:Terminal>\n");
        let (again, r) = replay(session_of(&eq, &ssh), &kept);
        assert_eq!(r.report.conflicts, ["v1 IdentifiedObject.name: the workspace replaces \"380\", the file now has \"220\""]);
        assert_eq!(again.store.literal(again.store.lookup(b"v1").unwrap(), ".name").as_deref(), Some("400"));
        assert_eq!((r.report.applied, r.report.skipped_total), (1, 2), "{:?}", r.report);
        let lost = |o: &[FileChanges]| o.iter().flat_map(|c| c.forward.iter().map(|x| format!("{} {}", x.subject, local(&x.pred)))).collect::<Vec<_>>();
        assert_eq!(lost(&r.orphans), ["rc IdentifiedObject.name", "t1 Terminal.sequenceNumber"]);

        // Saved again, the workspace still holds them; with the objects back, they are made.
        let saved = merged(capture(&again.store), &r.orphans);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].forward.len(), 3);
        let (back, r) = replay(session(), &saved);
        assert!(r.orphans.is_empty(), "{:?}", r.report);
        assert_eq!(said(&back.store), said(&s.store));

        // A file that is not loaded at all keeps everything that was changed in it.
        let (_, r) = replay(Session::new(store(&[("other_EQ.xml", &docs().0)])), &kept);
        assert_eq!((r.orphans, r.report.applied), (kept, 0));
    }

    #[test]
    fn a_schema_can_be_looked_at_without_a_model() {
        let (store, _) = Store::build_from(Vec::new()).unwrap();
        let library = crate::standards::Library::open(None);
        let mut s = Session::with_schema(store, library.schema_of("cgmes-3.0", &[]));
        assert!(!s.has_model());
        assert_eq!((s.summary().resources, s.summary().schema.as_deref()), (0, Some("CGMES 3.0")));
        assert!(s.schema_filter("ACLineSegment", u16::MAX) > 0);
        assert_eq!(s.define("http://iec.ch/TC57/CIM100#ACLineSegment").unwrap().name, "ACLineSegment");
        assert!(s.rows(crate::view::ViewId::Schema, 0, 5).total > 0);
        assert_eq!(s.validate().errors, 0);
        assert!(capture(&s.store).is_empty());
        assert!(session().has_model());
    }
}
