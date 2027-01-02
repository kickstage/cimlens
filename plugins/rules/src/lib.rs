//! Rule sets (SHACL) run through rudof.
//!
//! A rule set is a folder of Turtle files. Each file with targets is run on
//! its own, so a run has steps to report and can be stopped between them;
//! files without targets (prefix declarations, shapes shared by several
//! files) are read along with every one of them.
//!
//! The engine works on its own copy of the model, handed over as N-Triples.
//! Nothing here touches the store, so a run never blocks the views.
//!
//! One of the standard plugins of CIMlens: a part of it that is always
//! there, kept apart because of what the engine weighs. The rule sets
//! themselves are packages of the standards library, QoCDC and the network
//! code rules among them; which of them run is chosen in the Rules dialog.

use cimlens::plugin::{look, Check, Context, Finding, Host, Level, Plugin};
use cimlens::source::Values;
use cimlens::standards::Library;
use cimlens::view::RuleResult;
use rudof_rdf::rdf_core::query::QueryRDF;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::{RDFFormat, Rdf, SHACLPath};
use rudof_rdf::rdf_impl::ReaderMode;
use serde::Serialize;
use serde_json::Value;
use shacl::ir::IRSchema;
use shacl::rdf::ShaclParser;
use shacl::types::Severity;
use shacl::validator::processor::{GraphValidation, ShaclProcessor};
use shacl::validator::store::Graph;
use shacl::validator::{ShaclConfig, ShaclValidationMode, ValidationStep, ValidationWatch};
use sparql_service::RdfData;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const SH: &str = "http://www.w3.org/ns/shacl#";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

/// Rule validation as a plugin.
pub struct Rules;

impl Plugin for Rules {
    fn id(&self) -> &str {
        "rules"
    }

    fn title(&self) -> &str {
        "Rules"
    }

    fn register(&self, host: &mut Host) {
        host.check(Run);
    }

    /// `list`: the installed rule sets and their files, for the dialog that chooses what to run.
    fn call(&self, cx: &Context, method: &str, _: Value) -> Result<Value, String> {
        match method {
            "list" => serde_json::to_value(sets(cx)?.into_iter().map(|(set, _)| set).collect::<Vec<RuleSet>>()).map_err(|e| e.to_string()),
            _ => Err(format!("Rules has no method {method}")),
        }
    }
}

/// `rules/run`: the check that runs the chosen rule files.
pub const RUN: &str = "rules/run";
/// The value of the check that says which files to run: one `set id/file name` a line.
pub const FILES: &str = "files";

/// The standards library, as the application hands it to the plugins that are part of it.
pub type Shelf = Arc<Mutex<Library>>;

/// An installed rule set and its files, for choosing what to run.
#[derive(Serialize)]
pub struct RuleSet {
    pub id: String,
    pub title: String,
    /// Whether the rules are written for the namespace the loaded model uses.
    pub applies: bool,
    pub files: Vec<FileInfo>,
}

/// The installed rule sets, each with the text of its files.
fn sets(cx: &Context) -> Result<Vec<(RuleSet, Vec<RuleFile>)>, String> {
    let shelf = cx.native::<Shelf>().ok_or("This can only be done by a part of CIMlens itself")?;
    let installed = shelf.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).rule_sets();
    let read: Vec<(String, String, Vec<RuleFile>, Vec<FileInfo>)> = installed
        .into_iter()
        .map(|(manifest, files)| {
            let files: Vec<RuleFile> = files.into_iter().map(|(name, text)| RuleFile { name, text }).collect();
            let infos = files.iter().map(inspect).collect();
            (manifest.id, manifest.title, files, infos)
        })
        .collect();
    // The model is looked at once the files are read, and only for this.
    look(cx, |session| {
        read.into_iter()
            .map(|(id, title, files, infos)| {
                // A rule set is for the namespace most of its shapes target. The network code rules
                // also mention CGMES classes, but run on a plain CGMES model they only make noise.
                let mut counts: HashMap<&str, usize> = HashMap::new();
                for namespace in infos.iter().flat_map(|i| &i.target_namespaces) {
                    *counts.entry(namespace.as_str()).or_default() += 1;
                }
                let main = counts.into_iter().max_by_key(|&(namespace, n)| (n, namespace)).map(|(namespace, _)| namespace);
                let applies = match main {
                    Some(namespace) => session.uses_namespace(namespace),
                    None => files.iter().any(|f| f.text.contains(session.namespace().as_str())),
                };
                (RuleSet { id, title, applies, files: infos }, files)
            })
            .collect()
    })
}

/// The chosen rule files, run on the model. It works on a copy the engine is handed profile by
/// profile, so the model is not held while it runs and the window stays usable.
struct Run;

impl Check for Run {
    fn id(&self) -> &str {
        "run"
    }

    fn title(&self) -> &str {
        "Run Rules"
    }

    fn detached(&self) -> bool {
        true
    }

    fn run(&self, cx: &Context, values: &Values) -> Result<Vec<Finding>, String> {
        let chosen: Vec<&str> = values.get(FILES).map(|v| v.lines().map(str::trim).filter(|l| !l.is_empty()).collect()).unwrap_or_default();
        let sets = sets(cx)?;
        let is_chosen = |set: &RuleSet, info: &FileInfo| !info.shared && chosen.contains(&format!("{}/{}", set.id, info.name).as_str());
        let wanted: usize = sets.iter().map(|(set, _)| set.files.iter().filter(|i| is_chosen(set, i)).count()).sum();
        let mut found: Vec<Finding> = Vec::new();
        let mut files = 0;
        let mut skipped: Vec<String> = Vec::new();
        for (set, texts) in &sets {
            let pairs: Vec<(&RuleFile, &FileInfo)> = texts.iter().zip(&set.files).collect();
            let shared: Vec<(&RuleFile, &FileInfo)> = pairs.iter().copied().filter(|(_, i)| i.shared).collect();
            let chosen: Vec<(&RuleFile, &FileInfo)> = pairs.iter().copied().filter(|(_, i)| is_chosen(set, i)).collect();
            if chosen.is_empty() {
                continue;
            }
            let types: Vec<(String, String)> = set.files.iter().flat_map(|i| i.datatypes.iter().cloned()).collect();
            let (before, so_far) = (files, found.len());
            let part = run(
                &chosen,
                &shared,
                // The model is only held while it is copied out.
                &mut |scope| look(cx, |session| session.rule_data(scope, &types)).ok().flatten(),
                &|class| look(cx, |session| session.subclasses(class)).unwrap_or_default(),
                &mut |p| {
                    if p.stage != "done" {
                        let step = match (p.stage, p.rule.is_empty()) {
                            ("data", _) => "Handing the model to the rule engine…".to_string(),
                            (_, true) => p.file.clone(),
                            (_, false) => format!("{} · {}, {} of {} objects", p.file, p.rule, grouped(p.rule_done), grouped(p.rule_total)),
                        };
                        cx.step_found(p.done + before, wanted, &step, p.findings + so_far);
                    }
                },
                &|| cx.cancelled(),
            );
            files += chosen.len();
            for (file, why) in &part.failed {
                cx.note(&format!("{file} could not be run: {why}"));
            }
            for file in &part.truncated {
                cx.note(&format!("{file}: only the first {MAX_RESULTS} findings were kept"));
            }
            skipped.extend(part.skipped);
            found.extend(part.results.into_iter().map(finding));
            if part.cancelled {
                break;
            }
        }
        if !skipped.is_empty() {
            cx.note(&format!("Not run, the model has no file of their profile: {}", skipped.join(", ")));
        }
        Ok(found)
    }
}

/// A result of the engine as the finding of a check.
fn finding(r: RuleResult) -> Finding {
    Finding {
        rule: r.rule,
        title: r.title,
        doc: r.doc,
        level: match r.level {
            "error" => Level::Error,
            "warning" => Level::Warning,
            _ => Level::Info,
        },
        // An object goes by its identifier; whatever else a rule looked at (a class) keeps its IRI.
        object: (!r.focus.is_empty()).then(|| r.focus.strip_prefix("urn:uuid:").unwrap_or(&r.focus).to_string()),
        attribute: (!r.path.is_empty()).then_some(r.path),
        message: r.message,
        group: r.set,
        profile: if r.scope == 0 { String::new() } else { cimlens::schema::PROFILES.get(r.scope.trailing_zeros() as usize).copied().unwrap_or_default().to_string() },
    }
}

/// Findings kept per rule file. A file that reports more is usually one
/// cause repeated, and the list would be of no use anyway.
pub const MAX_RESULTS: usize = 20_000;

pub struct RuleFile {
    pub name: String,
    pub text: String,
}

/// What a constraint calls itself.
#[derive(Clone, Default, Debug)]
pub struct ShapeMeta {
    pub name: String,
    pub description: String,
}

/// What a rule file holds, as far as choosing and reporting need to know.
#[derive(Serialize, Clone, Debug, Default)]
pub struct FileInfo {
    pub name: String,
    /// The file name without what every file of the set repeats.
    pub title: String,
    /// Constraints in the file.
    pub rules: usize,
    /// How many of them are SPARQL queries: the slow kind.
    pub sparql: usize,
    /// No targets of its own: read along with every other file of the set.
    pub shared: bool,
    /// Profile whose files the rules look at; 0 for the whole model.
    pub scope: u16,
    pub groups: Vec<String>,
    /// Set when the file could not be read.
    pub error: String,
    #[serde(skip)]
    pub shapes: HashMap<String, ShapeMeta>,
    /// Attribute and the datatype a constraint expects of it. CIMXML values
    /// carry no type, so the model is handed over with these.
    #[serde(skip)]
    pub datatypes: Vec<(String, String)>,
    /// Namespace of every class a shape of the file targets, one entry per target.
    #[serde(skip)]
    pub target_namespaces: Vec<String>,
}

fn local(iri: &str) -> &str {
    iri.rsplit(['#', '/']).next().unwrap_or(iri)
}

/// Profile a rule file is written for, from its name. Rule files that look
/// across profiles, and those of other standards, see the whole model.
fn scope(name: &str) -> u16 {
    let n = name.to_ascii_lowercase();
    // The rules of a model authority set (MAS) compare what its profiles say about an object.
    if ["crossprofile", "allprofiles", "header", "common", "solvedmas"].iter().any(|k| n.contains(k)) {
        return 0;
    }
    let bit = |profile: &str| cimlens::schema::PROFILES.iter().position(|p| *p == profile).map_or(0, |i| 1u16 << i);
    for (key, profile) in [
        ("equipmentboundary", "EQBD"),
        ("topologyboundary", "TPBD"),
        ("steadystatehypothesis", "SSH"),
        ("statevariables", "SV"),
        ("diagramlayout", "DL"),
        ("geographicallocation", "GL"),
        ("dynamics", "DY"),
        ("topology", "TP"),
        // Operation and short circuit data are parts of the equipment profile here.
        ("equipment", "EQ"),
        ("operation", "EQ"),
        ("shortcircuit", "EQ"),
    ] {
        if n.contains(key) {
            // Equipment and topology refer to the boundary, which has files of its own.
            let boundary = match profile {
                "EQ" => bit("EQBD"),
                "TP" => bit("TPBD"),
                _ => 0,
            };
            return bit(profile) | boundary;
        }
    }
    0
}

fn title(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    let base = base.strip_suffix(".ttl").unwrap_or(base);
    let base = base.strip_suffix("-SHACL").unwrap_or(base);
    // "61970-600-2_Equipment-AP-Con-Simple" keeps its standard number at the end.
    let text = match base.split_once('_') {
        Some((number, rest)) if number.starts_with(|c: char| c.is_ascii_digit()) => format!("{} ({number})", rest),
        _ => base.to_string(),
    };
    text.replace("-AP-Con-", " ").replace("_AP-Con-", " ").replace(['-', '_'], " ")
}

/// Read a rule file far enough to list it.
pub fn inspect(file: &RuleFile) -> FileInfo {
    let mut info = FileInfo { name: file.name.clone(), title: title(&file.name), scope: scope(&file.name), shared: true, ..Default::default() };
    let mut groups: Vec<String> = Vec::new();
    // Per constraint: its single-attribute path and its datatype.
    let mut typed: HashMap<String, (String, String)> = HashMap::new();
    for triple in oxttl::TurtleParser::new().lenient().for_slice(file.text.as_bytes()) {
        let triple = match triple {
            Ok(t) => t,
            Err(e) => {
                info.error = e.to_string();
                break;
            }
        };
        let Some(key) = triple.predicate.as_str().strip_prefix(SH) else {
            if triple.predicate.as_str() == RDF_TYPE {
                match &triple.object {
                    oxrdf::Term::NamedNode(n) if n.as_str().strip_prefix(SH) == Some("PropertyShape") => info.rules += 1,
                    oxrdf::Term::NamedNode(n) if n.as_str().strip_prefix(SH) == Some("SPARQLConstraint") => info.sparql += 1,
                    _ => {}
                }
            }
            continue;
        };
        let subject = match &triple.subject {
            oxrdf::NamedOrBlankNode::NamedNode(n) => n.as_str(),
            _ => "",
        };
        let text = match &triple.object {
            oxrdf::Term::Literal(l) => l.value(),
            _ => "",
        };
        match key {
            "targetClass" | "targetNode" | "targetSubjectsOf" | "targetObjectsOf" | "target" => {
                info.shared = false;
                if let (true, oxrdf::Term::NamedNode(n)) = (key == "targetClass", &triple.object) {
                    if let Some(at) = n.as_str().rfind('#') {
                        info.target_namespaces.push(n.as_str()[..=at].to_string());
                    }
                }
            }
            "group" => {
                if let oxrdf::Term::NamedNode(n) = &triple.object {
                    groups.push(local(n.as_str()).to_string());
                }
            }
            "path" | "datatype" if !subject.is_empty() => {
                if let oxrdf::Term::NamedNode(n) = &triple.object {
                    let entry = typed.entry(subject.to_string()).or_default();
                    *(if key == "path" { &mut entry.0 } else { &mut entry.1 }) = n.as_str().to_string();
                }
            }
            "name" if !subject.is_empty() => info.shapes.entry(subject.to_string()).or_default().name = text.to_string(),
            "description" if !subject.is_empty() => info.shapes.entry(subject.to_string()).or_default().description = text.to_string(),
            _ => {}
        }
    }
    groups.sort();
    groups.dedup();
    info.groups = groups;
    info.datatypes = typed.into_values().filter(|(path, datatype)| !path.is_empty() && !datatype.is_empty()).collect();
    info.datatypes.sort();
    info.datatypes.dedup();
    info
}

/// A count with its thousands set apart, as the status bar writes them.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Where a run stands.
#[derive(Serialize, Clone, Debug, Default)]
pub struct Progress {
    /// Rule files finished and in all.
    pub done: usize,
    pub total: usize,
    /// "data" while the model is handed to the engine, "rules" while a file runs.
    pub stage: &'static str,
    /// Title of the rule file at work.
    pub file: String,
    pub findings: usize,
    /// The rule of that file with the most objects still to check, and how many of them are checked. Empty while no rule with many objects is at work.
    pub rule: String,
    pub rule_done: usize,
    pub rule_total: usize,
}

#[derive(Default)]
pub struct RunOut {
    pub results: Vec<RuleResult>,
    /// Rule files the engine could not run, with what it said.
    pub failed: Vec<(String, String)>,
    /// Rule files for a profile the model has no file of.
    pub skipped: Vec<String>,
    /// Rule files whose findings were cut off at `MAX_RESULTS`.
    pub truncated: Vec<String>,
    pub cancelled: bool,
}

fn read(text: &[u8], name: &str, format: &RDFFormat, into: &mut RdfData) -> Result<(), String> {
    into.merge_from_reader(&mut &text[..], name, format, None, &ReaderMode::Lax).map_err(|e| format!("{name}: {e}"))
}

fn term(object: &Object) -> String {
    match object {
        Object::Iri(iri) => iri.as_str().to_string(),
        Object::Literal(l) => l.lexical_form(),
        other => other.to_string(),
    }
}

/// The prefixes a Turtle file declares, each with its namespace.
fn prefixes_of(text: &str) -> Vec<(String, String)> {
    let mut prefixes = Vec::new();
    for line in text.lines() {
        let line = line.trim_start();
        let Some(rest) = line.strip_prefix("@prefix").or_else(|| line.get(..6).filter(|w| w.eq_ignore_ascii_case("prefix")).map(|_| &line[6..])) else {
            continue;
        };
        let Some((name, rest)) = rest.trim_start().split_once(':') else {
            continue;
        };
        let iri = rest.trim_start().strip_prefix('<').and_then(|r| r.split_once('>')).map(|(iri, _)| iri);
        let plain = |c: char| c.is_alphanumeric() || c == '_' || c == '-' || c == '.';
        if let Some(iri) = iri.filter(|i| !i.contains(['"', '\\', ' '])) {
            if name.chars().all(plain) {
                prefixes.push((name.to_string(), iri.to_string()));
            }
        }
    }
    prefixes
}

/// `text`, a rule file, with every `sh:class C` that has subclasses in the schema written as a
/// choice between `C` and each of them.
///
/// A rule that asks for an instance of `Switch` means a `Breaker` too, and the files of a model
/// do not say that one is the other. Saying it in the data instead would also make the rules
/// written for `RegulatingControl` apply to every `TapChangerControl`, which the published rule
/// files do not expect: they are written for data without inheritance.
fn with_subclasses<'a>(text: &'a str, subclasses: &dyn Fn(&str) -> Vec<String>) -> std::borrow::Cow<'a, str> {
    const KEY: &str = "sh:class";
    if !text.contains(KEY) {
        return text.into();
    }
    let prefixes = prefixes_of(text);
    let mut out = String::with_capacity(text.len() + 1024);
    for line in text.split_inclusive('\n') {
        let at = line.find(KEY).filter(|_| !line.trim_start().starts_with('#'));
        let found = at.and_then(|at| {
            let apart = line[..at].chars().next_back().is_none_or(char::is_whitespace);
            let rest = &line[at + KEY.len()..];
            let value = rest.trim_start();
            let end = value.find(|c: char| c.is_whitespace() || c == ';' || c == ',' || c == ']')?;
            let token = value[..end].trim_end_matches('.');
            let after = &value[token.len()..];
            let iri = match token.strip_prefix('<') {
                Some(full) => full.strip_suffix('>')?.to_string(),
                None => {
                    let (prefix, local) = token.split_once(':')?;
                    format!("{}{local}", prefixes.iter().find(|(name, _)| name == prefix)?.1)
                }
            };
            // Several classes at once are all asked for; that is left as it is written.
            (apart && rest.starts_with(char::is_whitespace) && !after.trim_start().starts_with(',')).then_some((at, token, iri, after))
        });
        match found.map(|(at, token, iri, after)| (at, token, after, subclasses(&iri))) {
            Some((at, token, after, subs)) if !subs.is_empty() && subs.iter().all(|s| !s.contains(['>', ' ', '"'])) => {
                out.push_str(&line[..at]);
                out.push_str(&format!("sh:or ( [ {KEY} {token} ]"));
                for sub in subs {
                    out.push_str(&format!(" [ {KEY} <{sub}> ]"));
                }
                out.push_str(" )");
                out.push_str(after);
            }
            _ => out.push_str(line),
        }
    }
    out.into()
}

/// Prefix declarations, as Turtle, for the queries that name a graph with `sh:prefixes` that declares none.
///
/// SHACL takes the prefixes of a query from the `sh:declare` of that graph. Some published rule
/// files leave them out and count on the prefixes of the Turtle file, which are declared here in their place.
fn missing_declarations<'a>(shapes: &RdfData, files: impl Iterator<Item = &'a RuleFile>) -> String {
    let mut probe = shapes.clone();
    if probe.check_store().is_err() {
        return String::new();
    }
    let query = "SELECT DISTINCT ?graph WHERE { ?query <http://www.w3.org/ns/shacl#prefixes> ?graph \
                 FILTER NOT EXISTS { ?graph <http://www.w3.org/ns/shacl#declare> ?declaration } }";
    let Ok(found) = probe.query_select(query) else {
        return String::new();
    };
    let graphs: Vec<String> = found
        .iter()
        .filter_map(|s| match RdfData::term_as_object(s.find_solution("graph")?) {
            Ok(Object::Iri(iri)) => Some(iri.as_str().to_string()),
            _ => None,
        })
        .collect();
    if graphs.is_empty() {
        return String::new();
    }
    let mut prefixes: Vec<(String, String)> = Vec::new();
    for file in files {
        for (name, iri) in prefixes_of(&file.text) {
            if !prefixes.iter().any(|(n, _)| *n == name) {
                prefixes.push((name, iri));
            }
        }
    }
    let mut turtle = String::new();
    for graph in graphs.iter().filter(|g| !g.contains(['>', ' ', '"'])) {
        for (name, iri) in &prefixes {
            turtle.push_str(&format!(
                "<{graph}> <http://www.w3.org/ns/shacl#declare> [ <http://www.w3.org/ns/shacl#prefix> \"{name}\" ; <http://www.w3.org/ns/shacl#namespace> \"{iri}\"^^<http://www.w3.org/2001/XMLSchema#anyURI> ] .\n"
            ));
        }
    }
    turtle
}

/// Run the rules of `parts`, a rule file and those read along with it, on the model.
fn check(validation: &mut GraphValidation, parts: &[RuleFile], watch: ValidationWatch) -> Result<Vec<shacl::validator::report::ValidationResult>, String> {
    let mut shapes = RdfData::new();
    for part in parts {
        read(part.text.as_bytes(), &part.name, &RDFFormat::Turtle, &mut shapes)?;
    }
    let declarations = missing_declarations(&shapes, parts.iter());
    if !declarations.is_empty() {
        read(declarations.as_bytes(), "prefixes", &RDFFormat::Turtle, &mut shapes)?;
    }
    let schema: IRSchema = ShaclParser::new(shapes).parse().map_err(|e| e.to_string())?.try_into().map_err(|e: shacl::error::IRError| e.to_string())?;
    let config = ShaclConfig::default().with_max_results(Some(MAX_RESULTS)).with_watch(watch);
    let report = validation.validate(&schema, &ShaclValidationMode::Native, &config).map_err(|e| e.to_string())?;
    Ok(report.results().clone())
}

/// Run `files` (with `shared` read along) on the model. `data` hands out the
/// model for a scope as N-Triples, or `None` when there is nothing of that
/// profile. `cancel` is looked at all the time: the file at work ends within
/// a few hundred objects, and what it found is not kept.
pub fn run(
    files: &[(&RuleFile, &FileInfo)],
    shared: &[(&RuleFile, &FileInfo)],
    data: &mut dyn FnMut(u16) -> Option<Vec<u8>>,
    subclasses: &dyn Fn(&str) -> Vec<String>,
    progress: &mut dyn FnMut(Progress),
    cancel: &dyn Fn() -> bool,
) -> RunOut {
    let mut out = RunOut::default();
    let total = files.len();
    let mut done = 0;
    let mut scopes: Vec<u16> = files.iter().map(|(_, info)| info.scope).collect();
    scopes.sort_unstable();
    scopes.dedup();
    // The engine keeps every thread it is given busy for as long as a rule takes. With threads of its own it
    // leaves those of the application free: a search splits its work over them and would wait for a rule to end.
    let engine_threads = rayon::ThreadPoolBuilder::new().thread_name(|i| format!("rules-{i}")).build().ok();
    let engine_threads = &engine_threads;
    // Profile by profile, so only one copy of the data is held at a time.
    for scope in scopes {
        let of_scope: Vec<&(&RuleFile, &FileInfo)> = files.iter().filter(|(_, info)| info.scope == scope).collect();
        if cancel() {
            out.cancelled = true;
            break;
        }
        progress(Progress { done, total, stage: "data", file: of_scope[0].1.title.clone(), findings: out.results.len(), ..Progress::default() });
        let loaded = data(scope).ok_or_else(String::new).and_then(|nt| {
            let mut rdf = RdfData::new();
            read(&nt, "model", &RDFFormat::NTriples, &mut rdf)?;
            Ok(rdf)
        });
        let mut validation: GraphValidation = match loaded {
            Ok(rdf) => Graph::from(rdf).into(),
            Err(e) => {
                for (_, info) in &of_scope {
                    if e.is_empty() {
                        out.skipped.push(info.title.clone());
                    } else {
                        out.failed.push((info.title.clone(), e.clone()));
                    }
                }
                done += of_scope.len();
                continue;
            }
        };
        for (file, info) in of_scope {
            if cancel() {
                out.cancelled = true;
                break;
            }
            let at = Progress { done, total, stage: "rules", file: info.title.clone(), findings: out.results.len(), ..Progress::default() };
            progress(at.clone());
            let (steps, heard) = mpsc::channel::<ValidationStep>();
            let watch = ValidationWatch::new().on_step(move |step| {
                let _ = steps.send(step.clone());
            });
            let parts: Vec<RuleFile> = shared.iter().map(|(f, _)| *f).chain([*file]).map(|f| RuleFile { name: f.name.clone(), text: with_subclasses(&f.text, subclasses).into_owned() }).collect();
            let parts = &parts;
            // The engine works on a thread of its own, so this one can pass on how far it is and whether to stop.
            let outcome = thread::scope(|scope| {
                let validation = &mut validation;
                let engine = watch.clone();
                let job = scope.spawn(move || match engine_threads {
                    Some(threads) => threads.install(|| check(validation, parts, engine)),
                    None => check(validation, parts, engine),
                });
                // Rules with many objects that are not finished: checked and in all.
                let mut at_work: HashMap<String, (usize, usize)> = HashMap::new();
                let mut told = Instant::now();
                while !job.is_finished() {
                    if let Ok(step) = heard.recv_timeout(Duration::from_millis(100)) {
                        let rule = term(&step.shape);
                        if step.done >= step.total {
                            at_work.remove(&rule);
                        } else {
                            at_work.insert(rule, (step.done, step.total));
                        }
                    }
                    if cancel() {
                        watch.cancel();
                    }
                    if told.elapsed() >= Duration::from_millis(250) {
                        told = Instant::now();
                        if let Some((rule, (rule_done, rule_total))) = at_work.iter().max_by_key(|(rule, (done, total))| (total - done, rule.as_str())) {
                            let name = info.shapes.get(rule).map(|m| m.name.as_str()).filter(|n| !n.is_empty()).unwrap_or(local(rule));
                            progress(Progress { rule: name.to_string(), rule_done: *rule_done, rule_total: *rule_total, ..at.clone() });
                        }
                    }
                }
                // The engine is somebody else's code running other people's rules: a panic ends this file only.
                job.join().unwrap_or_else(|_| Err("the rule engine gave up on this file".to_string()))
            });
            if outcome.is_err() && cancel() {
                out.cancelled = true;
                break;
            }
            match outcome {
                Ok(results) => {
                    if results.len() >= MAX_RESULTS {
                        out.truncated.push(info.title.clone());
                    }
                    for r in &results {
                        let shape = r.source().map(term).unwrap_or_default();
                        let meta = info.shapes.get(&shape).or_else(|| shared.iter().find_map(|(_, i)| i.shapes.get(&shape)));
                        let component = local(&term(r.constraint_component())).trim_end_matches("ConstraintComponent").to_string();
                        let name = match meta.map(|m| m.name.as_str()).filter(|n| !n.is_empty()) {
                            Some(name) => name.to_string(),
                            None if shape.starts_with("http") || shape.starts_with("urn") => local(&shape).to_string(),
                            None => format!("{component} constraint"),
                        };
                        let said = r.message().get(None).or_else(|| r.message().iter().next().map(|(_, m)| m)).cloned().unwrap_or_default();
                        let value = r
                            .value()
                            .map(|v| match v {
                                Object::Iri(iri) => local(iri.as_str()).to_string(),
                                other => term(other),
                            })
                            .filter(|v| !v.is_empty());
                        let message = match (said.is_empty(), value) {
                            (false, Some(v)) => format!("{said} Value: {v}"),
                            (false, None) => said,
                            (true, Some(v)) => format!("{component} not met by {v}"),
                            (true, None) => format!("{component} not met"),
                        };
                        out.results.push(RuleResult {
                            set: info.name.clone(),
                            rule: if shape.is_empty() { name.clone() } else { shape },
                            title: name,
                            doc: meta.map(|m| m.description.clone()).unwrap_or_default(),
                            level: match r.severity() {
                                Severity::Violation => "error",
                                Severity::Warning => "warning",
                                _ => "info",
                            },
                            focus: term(r.focus_node()),
                            path: match r.path() {
                                Some(SHACLPath::Predicate { pred }) => pred.as_str().to_string(),
                                _ => String::new(),
                            },
                            message,
                            scope: info.scope,
                        });
                    }
                }
                Err(e) => out.failed.push((info.title.clone(), e)),
            }
            done += 1;
        }
        if out.cancelled {
            break;
        }
    }
    progress(Progress { done, total, stage: "done", findings: out.results.len(), ..Progress::default() });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cimlens::plugin::{detached, Desk, Plugins, Report};
    use cimlens::standards::{Manifest, RULES};
    use cimlens::view::Session;
    use cimlens_cimxml::fixtures::{store, EQ};

    const SHAPES: &str = r#"@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix cim: <http://iec.ch/TC57/2013/CIM-schema-cim16#> .
@prefix ex: <http://example.org/shapes#> .

ex:Named a sh:NodeShape ;
    sh:targetClass cim:Breaker ;
    sh:property [ sh:path cim:IdentifiedObject.name ; sh:minCount 1 ; sh:name "A breaker has a name" ; sh:message "The breaker has no name." ] .
"#;

    /// Published rule files name a graph for the prefixes of their queries and declare none in it.
    #[test]
    fn a_query_gets_the_prefixes_of_its_file_where_the_file_declares_none() {
        let shapes = r#"@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix cim: <http://iec.ch/TC57/2013/CIM-schema-cim16#> .
@prefix ex: <http://example.org/shapes#> .

ex:Named a sh:NodeShape ;
    sh:targetClass cim:Breaker ;
    sh:sparql [ sh:prefixes cim: ; sh:message "The breaker has no name." ;
        sh:select "SELECT $this WHERE { FILTER NOT EXISTS { $this cim:IdentifiedObject.name ?name } }" ] .
"#;
        let file = RuleFile { name: "Equipment.ttl".into(), text: shapes.into() };
        let info = inspect(&file);
        let data = "<urn:uuid:b1> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://iec.ch/TC57/2013/CIM-schema-cim16#Breaker> .\n";
        let out = run(&[(&file, &info)], &[], &mut |_| Some(data.as_bytes().to_vec()), &|_| Vec::new(), &mut |_| {}, &|| false);
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        assert_eq!(out.results.iter().map(|r| r.focus.as_str()).collect::<Vec<_>>(), ["urn:uuid:b1"]);
    }

    /// A rule for the class of a value is one for its subclasses; a rule for the objects of a class is not.
    #[test]
    fn a_class_asked_of_a_value_takes_its_subclasses_and_a_target_does_not() {
        let shapes = r#"@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix cim: <http://example.org/cim#> .
@prefix ex: <http://example.org/shapes#> .

ex:State a sh:NodeShape ; sh:targetClass cim:SvSwitch ; sh:property ex:State-switch .
ex:State-switch a sh:PropertyShape ;
    sh:class        cim:Switch ;
    sh:path cim:SvSwitch.Switch .
ex:Switch a sh:NodeShape ; sh:targetClass cim:Switch ; sh:property [ sh:path cim:name ; sh:minCount 1 ] .
"#;
        let rewritten = with_subclasses(shapes, &|class| if class.ends_with("#Switch") { vec!["http://example.org/cim#Breaker".into()] } else { Vec::new() });
        assert!(rewritten.contains("sh:or ( [ sh:class cim:Switch ] [ sh:class <http://example.org/cim#Breaker> ] ) ;"), "{rewritten}");
        let file = RuleFile { name: "StateVariables.ttl".into(), text: shapes.into() };
        let info = inspect(&file);
        let cim = "http://example.org/cim#";
        let rdf = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
        let data = format!(
            "<urn:uuid:s1> <{rdf}> <{cim}SvSwitch> .\n<urn:uuid:s1> <{cim}SvSwitch.Switch> <urn:uuid:b1> .\n<urn:uuid:b1> <{rdf}> <{cim}Breaker> .\n\
             <urn:uuid:s2> <{rdf}> <{cim}SvSwitch> .\n<urn:uuid:s2> <{cim}SvSwitch.Switch> <urn:uuid:l1> .\n<urn:uuid:l1> <{rdf}> <{cim}Line> .\n"
        );
        let subclasses = |class: &str| if class.ends_with("#Switch") { vec![format!("{cim}Breaker")] } else { Vec::new() };
        let out = run(&[(&file, &info)], &[], &mut |_| Some(data.as_bytes().to_vec()), &subclasses, &mut |_| {}, &|| false);
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        // The breaker is a switch where one is asked for; it has no name, and the rule for switches does not ask it for one.
        assert_eq!(out.results.iter().map(|r| r.focus.as_str()).collect::<Vec<_>>(), ["urn:uuid:s2"]);
    }

    /// The run as the application starts it: without the model held, with steps, notes and a way to stop.
    #[test]
    fn the_chosen_files_run_as_a_check_that_does_not_hold_the_model() {
        let dir = std::env::temp_dir().join(format!("cimlens-rules-{}", cimlens::stamp::new_uuid()));
        let mut library = Library::open(Some(dir.clone()));
        let manifest = Manifest { id: "house".into(), title: "House rules".into(), kind: RULES.into(), ..Default::default() };
        library.install(manifest, vec![("Equipment.ttl".into(), SHAPES.as_bytes().to_vec())]).unwrap();
        let shelf: Shelf = Arc::new(Mutex::new(library));
        let desk: Desk = Mutex::new(Some(Session::new(store(&[("m_EQ.xml", EQ)]))));
        let plugins = Plugins::new(vec![Box::new(Rules)], Vec::new());
        assert!(plugins.detached(RUN));

        let quiet = |_: &str| {};
        let said = Mutex::new(Vec::new());
        let report = |r: Report| match r {
            Report::Step { done, of, .. } => said.lock().unwrap().push(format!("{done}/{of}")),
            Report::Note(line) => said.lock().unwrap().push(line.to_string()),
        };
        let cx = detached(&desk, &quiet).with_inner(&shelf).reporting(&report);

        let listed = plugins.call("rules", &cx, "list", Value::Null).unwrap();
        assert_eq!((listed[0]["id"].as_str(), listed[0]["applies"].as_bool(), listed[0]["files"][0]["name"].as_str()), (Some("house"), Some(true), Some("Equipment.ttl")));

        let values: Values = [(FILES.to_string(), "house/Equipment.ttl\nhouse/NotThere.ttl".to_string())].into();
        let found = plugins.check(RUN, &cx, &values).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        // The finding is the breaker's, under the rule file it came from and that file's profile.
        assert_eq!((found[0].focus.as_str(), found[0].level, found[0].scope), ("urn:uuid:b1", "error", 1));
        assert!(found[0].set.starts_with("rules/run/"), "{}", found[0].set);
        assert!(said.lock().unwrap().iter().any(|s| s == "0/1"), "{:?}", said.lock().unwrap());
        // The model was not held meanwhile, and takes the findings.
        assert_eq!(desk.lock().unwrap().as_mut().unwrap().set_findings(RUN, found).from_rules, 1);

        // Stopped before it began, it runs nothing and says so with nothing found.
        let stop = || true;
        let stopped = detached(&desk, &quiet).with_inner(&shelf).stoppable(&stop);
        assert!(plugins.check(RUN, &stopped, &values).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
