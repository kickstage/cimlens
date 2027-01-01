//! The MCP server's tools as the application runs them: on the window in front.
//!
//! What needs nothing but the model is the plugin's own (`cimlens_mcp::tools`). Here is what works on
//! a window as a whole, and goes the way the window's own commands go: values and objects changed,
//! the studio, rule runs, and what plugins brought. A change is made in the window, which is told
//! so (`mcp-changed`) and shows it; the user undoes it there like one of their own.
//!
//! Whether clients may work with the data is the user's to say, workspace by workspace. The first
//! time a client wants to, the window asks (`mcp-ask`) and the call waits for the answer, which is
//! kept with the workspace.

use crate::docs::{self, Doc, Docs};
use crate::plugins::Shared;
use crate::{structure, studio, App};
use cimlens::plugin::{self, context, detached, Report};
use cimlens::project::Op;
use cimlens::source::Values;
use cimlens_mcp::tools::{brief, flag, id_of, lean, need, res_of, strings, text, told};
use cimlens_mcp::{input, Mcp, Status, Tool, Tools};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

/// The windows of the application, once it has started.
#[derive(Default)]
pub struct Windows(OnceLock<AppHandle>);

impl Windows {
    pub fn started(&self, app: &AppHandle) {
        let _ = self.0.set(app.clone());
    }

    /// The window in front and what it has.
    fn front(&self) -> Result<(AppHandle, String, Arc<App>), String> {
        let handle = self.0.get().ok_or("CIMlens is still starting")?;
        let label = docs::front(handle).ok_or("CIMlens has no window open")?.label().to_string();
        let app = handle.state::<Docs>().of(&label).ok_or("CIMlens has no window open")?;
        Ok((handle.clone(), label, app))
    }
}

const CHANGE: &str = "One change to the project the studio works on, as an object with `op` and what the op takes. \
put_class: {op, class: {iri, name, doc, kind: CLASS|ABSTRACT|ENUMERATION, parent (IRI of the class it inherits from), package, profile (EQ, SSH, ... or one of the project's own), values: [{name, doc}] for an enumeration}, was (IRI of the class it replaces, to change one)}. \
put_attr: {op, attr: {iri, class (IRI of the class it is defined on, of the standard or the project), name (without the class), doc, datatype (IRI of a datatype or enumeration; of the class pointed at for an association), assoc (true for an association), mult (0..1, 1..1, 0..n, 1..n), profile}, was}. \
drop: {op, iri} takes out a class with its attributes, or an attribute. \
override: {op, iri, mult} sets the multiplicity of an attribute of the standard; without mult it is the standard's again. \
rename: {op, title, namespace, prefix}. put_profile: {op, profile: {name, uri, keyword, doc}, was}. drop_profile: {op, name}. \
New IRIs are the project's namespace followed by the name: Class for a class, Class.attribute for an attribute. describe_schema gives the IRIs of what the standard has.";

fn list() -> Vec<Tool> {
    let folder = ("folder", "string", "The folder to write into, as a full path");
    vec![
        Tool::writes(
            "set_attribute",
            "Set an attribute",
            "Give an attribute of an object a value: change one it has, or set one the standard has for its class and the files do not. A literal or an enumeration value goes in `value` (an enumeration value by its name or IRI), a reference in `target` as the mRID of the object to point at. What the attribute's type cannot take is refused. The change shows in the open window and can be undone there or with undo.",
            input(&[("id", "string", "The object's mRID"), ("attribute", "string", "The attribute, by name (ACLineSegment.r) or IRI"), ("value", "string", "The new value of a literal or enumeration"), ("target", "string", "For a reference: the mRID of the object it points at")], &["id", "attribute"]),
        ),
        Tool::writes(
            "copy_object",
            "Copy an object",
            "Make a new object like an existing one, with a new mRID and the same attributes; with_contents copies what belongs to it too (the equipment of a bay, the terminals of equipment). Returns the copy.",
            input(&[("id", "string", "The mRID of the object to copy"), ("name", "string", "What the copy is called; the name of the original with \"copy\" unless said"), ("with_contents", "boolean", "Copy what belongs to it as well")], &["id"]),
        ),
        Tool::writes(
            "delete_object",
            "Delete an object",
            "Take an object out of the model, with the references to it; with_contents takes what belongs to it as well. Says what went. Can be undone.",
            input(&[("id", "string", "The object's mRID"), ("with_contents", "boolean", "Delete what belongs to it as well")], &["id"]),
        ),
        Tool::writes("undo", "Undo a change", "Take back the last change to the model, whoever made it.", input(&[], &[])),
        Tool::writes("redo", "Redo a change", "Make the change again that was taken back last.", input(&[], &[])),
        Tool::writes(
            "export_changes",
            "Export the changes",
            "Write what was changed in the model into a folder: as difference models (IEC 61970-552), or as the changed files in full. A loaded file is never written over.",
            input(&[folder, ("full_files", "boolean", "Write the changed files in full instead of difference models")], &["folder"]),
        ),
        Tool::reads(
            "studio_state",
            "Studio: projects and definitions",
            "The studio is where the user writes profiles of their own beside the standard: classes, attributes, enumerations, profiles and stricter multiplicities, kept in projects of the workspace. This gives the projects, everything the one being worked on defines, the standards a project can be written against, and what the project comes to on the loaded model: findings about its definitions, and what the model uses that no schema defines.",
            input(&[], &[]),
        ).apart(),
        Tool::writes(
            "studio_create_project",
            "Studio: start a project",
            "Start a project for definitions of the user's own and make it the one worked on.",
            input(&[("title", "string", "What it is called"), ("namespace", "string", "Where its definitions go, ending in #: http://example.com/cim-extension#"), ("prefix", "string", "The prefix files write that namespace with: ext"), ("base", "string", "The standard it is written against, by an id studio_state lists; the one in use unless said")], &["title", "namespace", "prefix"]),
        ).apart(),
        Tool::writes("studio_select_project", "Studio: choose the project to work on", "Make another project the one studio_change works on.", input(&[("id", "string", "The project's id")], &["id"])).apart(),
        Tool::writes("studio_enable_project", "Studio: switch a project on or off", "Whether a project is part of the schema the model is read against.", input(&[("id", "string", "The project's id"), ("enabled", "boolean", "On or off")], &["id", "enabled"])).apart(),
        Tool::writes("studio_change", "Studio: change the project", CHANGE, json!({ "type": "object", "properties": { "change": { "type": "object", "description": "The change: `op` and what it takes", "properties": { "op": { "type": "string", "enum": ["put_class", "put_attr", "drop", "override", "rename", "put_profile", "drop_profile"] } }, "required": ["op"] } }, "required": ["change"] })).apart(),
        Tool::writes(
            "studio_define_missing",
            "Studio: define what the model uses",
            "Add definitions to the project for classes and attributes the loaded model uses and the schema lacks, taken from how the model uses them.",
            input(&[("iris", "strings", "Only these classes and attributes, by IRI; all that are missing unless said")], &[]),
        ),
        Tool::writes("studio_undo", "Studio: undo", "Take back the last change to the project being worked on.", input(&[], &[])).apart(),
        Tool::writes("studio_redo", "Studio: redo", "Make the change to the project again that was taken back last.", input(&[], &[])).apart(),
        Tool::writes("studio_export", "Studio: export the project", "Write the project being worked on into a folder: RDFS per profile, its constraints as SHACL, and the project file.", input(&[folder], &["folder"])).apart(),
        Tool::reads(
            "show_query",
            "Show a query to the user",
            "Put a SPARQL query into the Query page of the window in front, for the user to look at and run. Use it to answer a question about the data where you cannot read the data yourself, or to give the user a query to keep. The model's prefixes (cim:, md:, rdf:, xsd:) need no PREFIX lines; objects are <urn:uuid:mRID>; every file is a named graph. You are told whether the query is well-formed, and nothing of what it finds.",
            input(&[("sparql", "string", "The query"), ("about", "string", "A line for the user on what the query answers")], &["sparql"]),
        )
        .apart(),
        Tool::reads("list_rule_sets", "List rule sets", "The rule sets that are installed (SHACL, such as ENTSO-E's QoCDC rules), each with its files and whether it is written for the model's CIM version. More are downloaded in CIMlens under Settings → Standards.", input(&[], &[])).apart(),
        Tool::reads(
            "run_rules",
            "Run rule sets",
            "Run rule files on the model. Their findings join the problems (list_problems) in place of those of the run before. Can take minutes on a large model; only one run at a time.",
            input(&[("files", "strings", "The files to run, each as `set id/file name` as list_rule_sets gives them; every file of the sets that apply unless said")], &[]),
        ),
        Tool::reads("list_plugin_actions", "List what plugins brought", "The exports, checks and commands the installed plugins add to CIMlens, each with its key and the values it takes.", input(&[], &[])),
        Tool::writes(
            "run_plugin_action",
            "Run something a plugin brought",
            "Run an export, a check or a command of a plugin by its key. A command may change the model; an export writes its files into `folder`; a check's findings join the problems.",
            json!({ "type": "object", "properties": {
                "key": { "type": "string", "description": "The key list_plugin_actions gives" },
                "values": { "type": "object", "description": "The values it takes, by the ids of its parameters", "additionalProperties": { "type": "string" } },
                "object": { "type": "string", "description": "The mRID of the object it is about, where it needs one" },
                "folder": { "type": "string", "description": "For an export: the folder to write into, as a full path" },
            }, "required": ["key"] }),
        ),
    ]
}

/// The folder a client wants files written into: a full path, made if it is not there yet.
fn folder(args: &Value) -> Result<&str, String> {
    let folder = need(args, "folder")?;
    if !std::path::Path::new(folder).is_absolute() {
        return Err(format!("{folder} is not a full path: say where the folder is from the root."));
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("{folder}: {e}"))?;
    Ok(folder)
}

/// Tell the window that something of it changed behind its back, so that it shows what is there now:
/// "values" of the model, the "model" as a whole (objects came or went and are numbered anew), the
/// "studio", or the "problems".
fn changed(handle: &AppHandle, label: &str, what: &str, object: Option<String>) {
    let _ = handle.emit_to(label, "mcp-changed", json!({ "what": what, "object": object }));
}

/// What an attribute a client names is on an object.
enum Place {
    /// One it has: its place in the store, its kind, and whether it can be set.
    Has { prop: u32, kind: &'static str, editable: bool, choices: Vec<(String, String)> },
    /// One it could have.
    Lacks { iri: String, choices: Vec<(String, String)> },
}

/// An enumeration value as an edit takes it: its IRI, whether the client gave the name or the IRI.
fn chosen(choices: &[(String, String)], value: &str) -> String {
    choices.iter().find(|(name, iri)| name == value || iri == value || name.rsplit('.').next() == Some(value)).map_or(value.to_string(), |(_, iri)| iri.clone())
}

/// The windows that are asking their user whether clients may work with the data.
static ASKING: Mutex<Option<HashSet<String>>> = Mutex::new(None);
/// Told when a user has answered; the calls that wait look again.
static ANSWERED: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());
/// How long a call waits for the user's answer before it tells its client that there is none yet.
const PATIENCE: Duration = Duration::from_secs(90);

impl Tools for Windows {
    fn list(&self) -> Vec<Tool> {
        let mut all = cimlens_mcp::tools::list();
        all.extend(list());
        all
    }

    fn shared(&self, ask: bool) -> Option<bool> {
        let Ok((handle, label, app)) = self.front() else { return Some(false) };
        // Without a model there is nothing to keep, and nothing to ask about.
        if !app.session.lock().unwrap().as_ref().is_some_and(|s| s.has_model()) {
            return Some(true);
        }
        let said = app.workspace.lock().unwrap().shared;
        if said.is_some() || !ask {
            return said;
        }
        // The window asks; it is brought to the user's notice where it is not the one they look at.
        ASKING.lock().unwrap().get_or_insert_with(HashSet::new).insert(label.clone());
        let _ = handle.emit_to(&label, "mcp-ask", ());
        if let Some(window) = handle.get_webview_window(&label) {
            let _ = window.request_user_attention(Some(tauri::UserAttentionType::Informational));
        }
        let until = Instant::now() + PATIENCE;
        let mut waiting = ANSWERED.0.lock().unwrap();
        loop {
            if let Some(said) = app.workspace.lock().unwrap().shared {
                return Some(said);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                // The question stays in the window: answered later, it holds for the next call.
                return None;
            }
            waiting = ANSWERED.1.wait_timeout(waiting, left).unwrap().0;
        }
    }

    fn call(&self, name: &str, args: &Value, shared: bool) -> Result<Value, String> {
        let (handle, label, app) = self.front()?;
        {
            let mut guard = app.session.lock().unwrap();
            match guard.as_mut() {
                Some(session) => {
                    if let Some(answer) = cimlens_mcp::tools::call(session, name, args, shared) {
                        // Without a model only the schema is there to read.
                        return if session.has_model() || matches!(name, "model_summary" | "describe_schema" | "search_schema") {
                            answer
                        } else {
                            Err("The window in front has no model open.".into())
                        };
                    }
                }
                None if cimlens_mcp::tools::list().iter().any(|t| t.name == name) => {
                    return if name == "model_summary" {
                        Ok(json!({ "model": false, "note": "The window in front has no model open." }))
                    } else {
                        Err("The window in front has no model open.".into())
                    };
                }
                None => {}
            }
        }
        let doc = || Doc::of(app.clone());
        let model = |f: &dyn Fn(&cimlens::view::Session) -> Result<Value, String>| -> Result<Value, String> {
            f(app.session.lock().unwrap().as_ref().filter(|s| s.has_model()).ok_or("The window in front has no model open.")?)
        };
        match name {
            "set_attribute" => {
                let (id, attribute, value, target) = (need(args, "id")?, need(args, "attribute")?, text(args, "value"), text(args, "target"));
                let (res, place, target) = {
                    let guard = app.session.lock().unwrap();
                    let s = guard.as_ref().filter(|s| s.has_model()).ok_or("The window in front has no model open.")?;
                    let res = res_of(s, id)?;
                    let o = s.object(res).ok_or("The object is gone")?;
                    let named = |name: &str, iri: &str| name == attribute || iri == attribute || name.rsplit('.').next() == Some(attribute);
                    let has =
                        o.fragments.iter().flat_map(|f| &f.props).find(|p| named(&p.name, &p.iri)).map(|p| Place::Has { prop: p.prop, kind: p.kind, editable: p.editable, choices: p.choices.clone() });
                    let lacks = || o.missing.iter().chain(&o.implied_mrid).find(|m| named(&m.name, &m.iri)).map(|m| Place::Lacks { iri: m.iri.clone(), choices: m.choices.clone() });
                    // One the schema does not have for the class can still be set, by its IRI.
                    let foreign = || attribute.contains("://").then(|| Place::Lacks { iri: attribute.to_string(), choices: Vec::new() });
                    let place = has.or_else(lacks).or_else(foreign).ok_or_else(|| {
                        format!("{} has no attribute {attribute}, and the schema has none of that name for a {}. get_object lists what it has and what is not set.", o.label, o.class)
                    })?;
                    (res, place, target.map(|t| res_of(s, t)).transpose()?)
                };
                // A value set leaves the objects as they are numbered; anything else has the model read again.
                let mut what = "model";
                match place {
                    Place::Has { kind: "ref" | "dangling", prop, .. } => {
                        let target = target.ok_or("This attribute refers to an object: give `target`, the mRID of the object to point at.")?;
                        structure::reference_set(doc(), prop, target)?;
                    }
                    Place::Has { editable: false, .. } => return Err("This attribute cannot be changed.".into()),
                    Place::Has { prop, choices, .. } => {
                        crate::edit_set(doc(), prop, chosen(&choices, value.ok_or("Give `value`: what the attribute is to hold.")?))?;
                        what = "values";
                    }
                    Place::Lacks { iri, choices } => {
                        if value.is_none() && target.is_none() {
                            return Err("Give `value`, or for a reference `target`.".into());
                        }
                        structure::attribute_add(doc(), res, &iri, &value.map(|v| chosen(&choices, v)).unwrap_or_default(), target)?;
                    }
                }
                changed(&handle, &label, what, Some(id.to_string()));
                model(&|s| Ok(json!({ "object": brief(s, res_of(s, id)?), "attribute": attribute, "changes": s.store.edit_state() })))
            }
            "copy_object" => {
                let (id, deep) = (need(args, "id")?, flag(args, "with_contents").unwrap_or(false));
                let (res, name) = model(&|s| res_of(s, id).map(|res| json!([res, text(args, "name").map_or_else(|| format!("{} copy", s.label(res)), str::to_string)])))
                    .map(|v| (v[0].as_u64().unwrap_or(0) as u32, v[1].as_str().unwrap_or("").to_string()))?;
                let made = structure::object_copy(doc(), res, deep, &name)?;
                let copy = model(&|s| Ok(made.res.map_or(Value::Null, |res| brief(s, res))))?;
                changed(&handle, &label, "model", copy["id"].as_str().map(str::to_string));
                Ok(json!({ "copy": copy }))
            }
            "delete_object" => {
                let (id, cascade) = (need(args, "id")?, flag(args, "with_contents").unwrap_or(false));
                let (res, plan) = {
                    let guard = app.session.lock().unwrap();
                    let s = guard.as_ref().filter(|s| s.has_model()).ok_or("The window in front has no model open.")?;
                    let res = res_of(s, id)?;
                    (res, cimlens::structure::delete_plan(s, res))
                };
                structure::object_delete(doc(), res, cascade)?;
                changed(&handle, &label, "model", None);
                Ok(lean(json!({
                    "deleted": plan.label,
                    "class": plan.class,
                    "with_it": if cascade { plan.owned.iter().map(|(class, n)| json!({ "class": class, "objects": n })).collect() } else { Vec::<Value>::new() },
                    "left_in_the_model": if cascade { 0 } else { plan.owned_total },
                    "references_taken_out": if cascade { plan.references_cascade } else { plan.references },
                })))
            }
            "undo" | "redo" => {
                let moved = crate::edit_step(doc(), name == "undo")?;
                let touched = model(&|s| Ok(moved.res.map_or(Value::Null, |res| brief(s, res))))?;
                changed(&handle, &label, if moved.rebuilt { "model" } else { "values" }, touched["id"].as_str().map(str::to_string));
                Ok(lean(json!({ "changes": moved.state, "object": touched })))
            }
            "export_changes" => {
                let written = crate::export_changes(doc(), handle.state::<Shared>(), folder(args)?, flag(args, "full_files").unwrap_or(false))?;
                Ok(json!({ "written": written }))
            }
            "studio_state" => {
                let mut out = told(studio::studio_state(doc()))?;
                out["bases"] = told(studio::studio_bases(doc()))?;
                // What the project comes to on the model names what the model uses: that is of its data.
                if shared {
                    out["on_the_model"] = told(studio::studio_effect(doc()))?;
                }
                Ok(out)
            }
            "studio_create_project" | "studio_select_project" | "studio_enable_project" | "studio_change" | "studio_define_missing" | "studio_undo" | "studio_redo" => {
                let out = match name {
                    "studio_create_project" => studio::studio_create(doc(), need(args, "title")?, need(args, "namespace")?, need(args, "prefix")?, text(args, "base").map(str::to_string))?,
                    "studio_select_project" => studio::studio_select(doc(), need(args, "id")?.to_string()),
                    "studio_enable_project" => studio::studio_enable(doc(), need(args, "id")?, flag(args, "enabled").ok_or("enabled is needed")?)?,
                    "studio_change" => {
                        let op: Op = serde_json::from_value(args.get("change").cloned().ok_or("change is needed")?).map_err(|e| format!("The change cannot be read: {e}"))?;
                        studio::studio_apply(doc(), op)?
                    }
                    "studio_define_missing" => studio::studio_infer(doc(), strings(args, "iris"))?,
                    _ => studio::studio_step(doc(), name == "studio_undo")?,
                };
                changed(&handle, &label, "studio", None);
                told(out)
            }
            "show_query" => {
                let sparql = need(args, "sparql")?;
                // Only how the query is written is judged, and only that goes back: nothing is run.
                let fault = model(&|s| Ok(cimlens_query::check(&s.store, sparql).map_or(Value::Null, |f| json!({ "message": f.message, "line": f.line, "column": f.column }))))?;
                if !fault.is_null() {
                    return Ok(json!({ "shown": false, "not_well_formed": fault }));
                }
                let _ = handle.emit_to(&label, "mcp-query", json!({ "sparql": sparql, "about": text(args, "about") }));
                Ok(json!({ "shown": true, "note": "The query is in the window's Query page. The user decides whether to run it, and what it finds stays with them." }))
            }
            "studio_export" => Ok(json!({ "written": studio::studio_export(doc(), folder(args)?)? })),
            "list_rule_sets" => {
                let plugins = handle.state::<Shared>();
                let cx = detached(&app.session, &|_| {}).with_inner(&app.library);
                let sets = plugins.read().call("rules", &cx, "list", Value::Null);
                sets.map(lean)
            }
            "run_rules" => {
                let mut files = strings(args, "files");
                if files.is_empty() {
                    let plugins = handle.state::<Shared>();
                    let cx = detached(&app.session, &|_| {}).with_inner(&app.library);
                    let sets = plugins.read().call("rules", &cx, "list", Value::Null)?;
                    for set in sets.as_array().into_iter().flatten().filter(|set| set["applies"] == true) {
                        files.extend(set["files"].as_array().into_iter().flatten().filter_map(|f| Some(format!("{}/{}", set["id"].as_str()?, f["name"].as_str()?))));
                    }
                    if files.is_empty() {
                        return Err("No installed rule set is written for this model's CIM version. Rule sets are downloaded in CIMlens under Settings → Standards.".into());
                    }
                }
                let ran = files.len();
                let mut out = check(&handle, &app, cimlens_rules::RUN, Values::from([(cimlens_rules::FILES.to_string(), files.join("\n"))]))?;
                out["files_run"] = json!(ran);
                changed(&handle, &label, "problems", None);
                Ok(out)
            }
            "list_plugin_actions" => {
                let plugins = handle.state::<Shared>();
                let plugins = plugins.read();
                told(plugins.entries().into_iter().filter(|e| app.allowed(&plugins, &e.key).is_ok()).collect::<Vec<_>>())
            }
            "run_plugin_action" => {
                let key = need(args, "key")?;
                app.allowed(&handle.state::<Shared>().read(), key)?;
                let values: Values = args
                    .get("values")
                    .and_then(Value::as_object)
                    .map(|map| map.iter().map(|(k, v)| (k.clone(), v.as_str().map_or_else(|| v.to_string(), str::to_string))).collect())
                    .unwrap_or_default();
                let kind = handle
                    .state::<Shared>()
                    .read()
                    .entries()
                    .into_iter()
                    .find(|e| e.key == key)
                    .map(|e| e.kind)
                    .ok_or_else(|| format!("No plugin brought {key}. list_plugin_actions gives the keys."))?;
                let selected = text(args, "object").map(|id| model(&|s| res_of(s, id).map(|res| json!(id_of(s, res))))).transpose()?.and_then(|v| v.as_str().map(str::to_string));
                match kind {
                    "check" => {
                        let out = check(&handle, &app, key, values)?;
                        changed(&handle, &label, "problems", None);
                        Ok(out)
                    }
                    "exporter" => {
                        let folder = folder(args)?;
                        let guard = app.session.lock().unwrap();
                        let s = guard.as_ref().filter(|s| s.has_model()).ok_or("The window in front has no model open.")?;
                        let plugins = handle.state::<Shared>();
                        let files = plugins.read().export(key, &context(s, selected, &|_| {}).with_inner(&app.library), &values)?;
                        if files.is_empty() {
                            return Err("There is nothing to export".into());
                        }
                        Ok(json!({ "written": crate::write_files(s, folder, files)? }))
                    }
                    _ => {
                        let outcome = {
                            let guard = app.session.lock().unwrap();
                            let s = guard.as_ref().filter(|s| s.has_model()).ok_or("The window in front has no model open.")?;
                            let plugins = handle.state::<Shared>();
                            let outcome = plugins.read().command(key, &context(s, selected, &|_| {}).with_inner(&app.library), &values)?;
                            outcome
                        };
                        let mut guard = app.session.lock().unwrap();
                        let s = guard.as_mut().ok_or("The window in front has no model open.")?;
                        let done = plugin::settle(s, outcome)?;
                        let shown = done.reveal.map(|res| brief(s, res));
                        drop(guard);
                        changed(&handle, &label, "model", None);
                        Ok(lean(json!({ "message": done.message, "table": done.table.map(|t| json!({ "columns": t.columns, "rows": t.rows })), "object": shown, "changes": done.changes.is_some() })))
                    }
                }
            }
            _ => Err(format!("There is no tool {name}")),
        }
    }
}

/// Run the check `key` for the window; its findings join the problems in place of those it had before.
/// One at a time in a window, as when the window itself asks.
fn check(handle: &AppHandle, app: &App, key: &str, values: Values) -> Result<Value, String> {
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
    let clock = std::time::Instant::now();
    let generation = app.generation.load(Ordering::SeqCst);
    let notes = Mutex::new(Vec::new());
    let report = |said: Report| {
        if let Report::Note(line) = said {
            notes.lock().unwrap().push(line.to_string());
        }
    };
    let cancelled = || app.cancel.load(Ordering::SeqCst);
    let plugins = handle.state::<Shared>();
    let plugins = plugins.read();
    let results = if plugins.detached(key) {
        plugins.check(key, &detached(&app.session, &|_| {}).with_inner(&app.library).stoppable(&cancelled).reporting(&report), &values)?
    } else {
        let guard = app.session.lock().unwrap();
        let s = guard.as_ref().filter(|s| s.has_model()).ok_or("The window in front has no model open.")?;
        plugins.check(key, &context(s, None, &|_| {}).with_inner(&app.library).stoppable(&cancelled).reporting(&report), &values)?
    };
    let findings = results.len();
    let mut guard = app.session.lock().unwrap();
    if app.generation.load(Ordering::SeqCst) != generation {
        return Err("The model changed while the check ran; the findings were dropped.".into());
    }
    let validation = guard.as_mut().ok_or("The window in front has no model open.")?.set_findings(key, results);
    Ok(lean(json!({
        "findings": findings,
        "errors": validation.errors,
        "warnings": validation.warnings,
        "notes": notes.into_inner().unwrap(),
        "stopped": app.cancel.load(Ordering::SeqCst),
        "seconds": clock.elapsed().as_secs_f64(),
    })))
}

/// The server as the settings show it.
#[tauri::command]
pub fn mcp_status(server: State<Mcp>) -> Status {
    server.status()
}

/// Switch the server on or off, or move it to another port.
#[tauri::command(async)]
pub fn mcp_set(server: State<Mcp>, enabled: Option<bool>, port: Option<u16>) -> Result<Status, String> {
    server.set(enabled, port)
}

/// A new token; clients with the old one are no longer let in.
#[tauri::command(async)]
pub fn mcp_renew(server: State<Mcp>) -> Status {
    server.renew()
}

/// Whether AI clients may work with the data of a window's model.
#[derive(serde::Serialize)]
pub struct Sharing {
    /// The server runs: a client with the token is let in.
    running: bool,
    /// What the user said for this workspace; none while they have not been asked.
    shared: Option<bool>,
    /// A client waits for the user's answer.
    asking: bool,
}

fn sharing_of(window: &tauri::WebviewWindow, app: &App, server: &Mcp) -> Sharing {
    let shared = app.workspace.lock().unwrap().shared;
    let asking = shared.is_none() && ASKING.lock().unwrap().as_ref().is_some_and(|set| set.contains(window.label()));
    Sharing { running: server.running(), shared, asking }
}

#[tauri::command]
pub fn mcp_sharing(app: Doc, window: tauri::WebviewWindow, server: State<Mcp>) -> Sharing {
    sharing_of(&window, &app, &server)
}

/// What the user says about AI clients and the data of this window's workspace: they may work with
/// it, they may not, or (none) it is open again and the next client that wants to has them asked.
/// It is kept with the workspace.
#[tauri::command]
pub fn mcp_share(app: Doc, window: tauri::WebviewWindow, server: State<Mcp>, allow: Option<bool>) -> Sharing {
    {
        let mut ws = app.workspace.lock().unwrap();
        if ws.shared != allow {
            ws.shared = allow;
            ws.touch();
        }
    }
    if let Some(asking) = ASKING.lock().unwrap().as_mut() {
        asking.remove(window.label());
    }
    // Whoever waits for the answer looks again.
    drop(ANSWERED.0.lock().unwrap());
    ANSWERED.1.notify_all();
    sharing_of(&window, &app, &server)
}
