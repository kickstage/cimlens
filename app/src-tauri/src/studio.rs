//! The studio: the user's own profiles, written beside the standards and
//! read against the loaded model as they change.
//!
//! Projects belong to the workspace of the window, and are saved with it.
//! After every change the window's model is read against the new schema; its
//! lists of objects stay as they are. Without a model the studio shows the
//! standard the workspace is opened with.

use crate::docs::Doc;
use crate::{workspace, App};
use cimlens::project::{self, Op, Project, Steps, Undefined};
use cimlens::schema::{self, ClassKind};
use cimlens::view::{AboutOut, Summary};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

#[derive(Serialize)]
pub struct ProjectInfo {
    id: String,
    title: String,
    enabled: bool,
    definitions: usize,
}

fn info(p: &Project) -> ProjectInfo {
    ProjectInfo { id: p.id.clone(), title: p.title.clone(), enabled: p.enabled, definitions: p.classes.len() + p.attributes.len() + p.overrides.len() }
}

#[derive(Serialize)]
pub struct StudioOut {
    projects: Vec<ProjectInfo>,
    /// The project this window works on.
    active: Option<Project>,
    steps: Steps,
    /// The model in numbers, when it was read against a changed schema. Without a model, the schema alone.
    summary: Option<Summary>,
    /// Definitions a call added.
    added: usize,
    /// Definitions of the active project the schema in use has no place for.
    misplaced: Vec<String>,
}

fn active(app: &App) -> Option<String> {
    app.workspace.lock().unwrap().active()
}

fn state(app: &App, summary: Option<Summary>, added: usize) -> StudioOut {
    let guard = app.session.lock().unwrap();
    let ws = app.workspace.lock().unwrap();
    let id = ws.active();
    let project = id.as_deref().and_then(|id| ws.projects.get(id));
    let misplaced = match (project, guard.as_ref().and_then(|s| s.schema.as_ref())) {
        (Some(p), Some(schema)) => p.misplaced(schema),
        _ => Vec::new(),
    };
    StudioOut {
        projects: ws.projects.list().iter().map(info).collect(),
        active: project.cloned(),
        steps: id.as_deref().map_or(Steps::default(), |id| ws.projects.steps(id)),
        summary,
        added,
        misplaced,
    }
}

/// Read the window's model against the standards and projects as they are now.
fn rebuild(app: &App) -> Option<Summary> {
    let mut guard = app.session.lock().unwrap();
    let session = guard.as_mut()?;
    let schema = workspace::schema_now(app, &session.store, &app.workspace.lock().unwrap());
    session.set_schema(schema);
    // What was built for the old schema (a table, a rule run) no longer fits.
    app.generation.fetch_add(1, Ordering::SeqCst);
    Some(session.summary())
}

/// The projects changed: the workspace has something to save, and the schema follows.
fn changed(app: &App, added: usize) -> StudioOut {
    app.workspace.lock().unwrap().touch();
    let summary = rebuild(app);
    state(app, summary, added)
}

#[tauri::command(async)]
pub fn studio_state(app: Doc) -> StudioOut {
    state(&app, None, 0)
}

#[derive(Serialize)]
pub struct Base {
    id: String,
    title: String,
}

/// The standards a project can be written against, and the studio opened with.
#[tauri::command(async)]
pub fn studio_bases(app: Doc) -> Vec<Base> {
    app.library.lock().unwrap().schemas().into_iter().map(|(id, title, _)| Base { id, title }).collect()
}

/// Start a project. It is written against `base`; left out, against the standard the window shows.
#[tauri::command(async)]
pub fn studio_create(app: Doc, title: &str, namespace: &str, prefix: &str, base: Option<String>) -> Result<StudioOut, String> {
    let shown = {
        let guard = app.session.lock().unwrap();
        let ws = app.workspace.lock().unwrap();
        match guard.as_ref().filter(|s| s.has_model()) {
            // With a model: the schema chosen for it, else the first one its namespace calls for.
            Some(s) => ws.picked.clone().or_else(|| {
                let schemas = app.library.lock().unwrap().schemas();
                schemas.into_iter().find(|(_, _, ns)| !ns.is_empty() && s.store.syms.iter().any(|sym| sym.starts_with(ns.as_str()))).map(|(id, ..)| id)
            }),
            None => ws.base.clone(),
        }
    };
    let base = base.or(shown.clone());
    {
        let mut ws = app.workspace.lock().unwrap();
        let id = ws.projects.create(title, namespace, prefix, base.as_deref().unwrap_or_default())?;
        ws.active = Some(id);
    }
    // Without a model the studio shows the standard the project is written against.
    let bare = app.session.lock().unwrap().as_ref().is_none_or(|s| !s.has_model());
    if let Some(base) = base.filter(|b| bare && shown.as_ref() != Some(b)) {
        workspace::bare(&app, &base)?;
    }
    Ok(changed(&app, 0))
}

#[tauri::command(async)]
pub fn studio_select(app: Doc, id: String) -> StudioOut {
    // Without a model the studio shows the standard the project is written against.
    let base = {
        let mut ws = app.workspace.lock().unwrap();
        let base = ws.projects.get(&id).and_then(|p| app.library.lock().unwrap().base_of(p)).filter(|b| ws.base.as_ref() != Some(b));
        ws.active = Some(id);
        base
    };
    let bare = app.session.lock().unwrap().as_ref().is_some_and(|s| !s.has_model());
    let summary = base.filter(|_| bare).and_then(|b| workspace::bare(&app, &b).ok());
    state(&app, summary, 0)
}

#[tauri::command(async)]
pub fn studio_enable(app: Doc, id: &str, enabled: bool) -> Result<StudioOut, String> {
    app.workspace.lock().unwrap().projects.enable(id, enabled)?;
    Ok(changed(&app, 0))
}

#[tauri::command(async)]
pub fn studio_remove(app: Doc, id: &str) -> Result<StudioOut, String> {
    app.workspace.lock().unwrap().projects.remove(id)?;
    Ok(changed(&app, 0))
}

/// One change to the project the window works on.
#[tauri::command(async)]
pub fn studio_apply(app: Doc, op: Op) -> Result<StudioOut, String> {
    let id = active(&app).ok_or("There is no project yet.")?;
    if !app.workspace.lock().unwrap().projects.edit(&id, |p| p.apply(op))? {
        return Ok(state(&app, None, 0));
    }
    Ok(changed(&app, 0))
}

#[tauri::command(async)]
pub fn studio_step(app: Doc, back: bool) -> Result<StudioOut, String> {
    let id = active(&app).ok_or("There is no project yet.")?;
    if !app.workspace.lock().unwrap().projects.step(&id, back)? {
        return Ok(state(&app, None, 0));
    }
    Ok(changed(&app, 0))
}

/// A project the app kept itself, before projects belonged to workspaces.
#[derive(Serialize)]
pub struct Kept {
    id: String,
    title: String,
    definitions: usize,
    /// It builds on a standard the loaded model uses.
    fits: bool,
}

/// The projects the app kept before workspaces, as far as this workspace has none of that id.
#[tauri::command(async)]
pub fn studio_library(app: Doc) -> Vec<Kept> {
    let guard = app.session.lock().unwrap();
    let ws = app.workspace.lock().unwrap();
    let library = app.library.lock().unwrap();
    let model = guard.as_ref().filter(|s| s.has_model());
    library
        .legacy_projects()
        .iter()
        .filter(|p| ws.projects.get(&p.id).is_none())
        .map(|p| Kept { id: p.id.clone(), title: p.title.clone(), definitions: info(p).definitions, fits: model.is_some_and(|s| library.goes_with(p, &s.store.syms)) })
        .collect()
}

/// Take copies of such projects into the workspace. The ones the app kept stay as they are.
#[tauri::command(async)]
pub fn studio_adopt(app: Doc, ids: Vec<String>) -> Result<StudioOut, String> {
    let kept = app.library.lock().unwrap().legacy_projects();
    let mut base = None;
    {
        let mut ws = app.workspace.lock().unwrap();
        for mut project in kept.into_iter().filter(|p| ids.contains(&p.id)) {
            if let Some(known) = app.library.lock().unwrap().base_of(&project) {
                project.base = known;
            }
            base = base.or(Some(project.base.clone()).filter(|b| !b.is_empty()));
            let id = ws.projects.adopt(project)?;
            ws.active = Some(id);
        }
    }
    show_base(&app, base);
    Ok(changed(&app, 0))
}

/// Without a model and without a standard on show, show the one a project that came in is written against.
fn show_base(app: &App, base: Option<String>) {
    let free = app.session.lock().unwrap().is_none();
    if let Some(base) = base.filter(|_| free) {
        let _ = workspace::bare(app, &base);
    }
}

/// Define what the loaded model uses and the schema lacks, from how the model uses it.
/// `iris` narrows it to some classes and attributes; empty takes all.
#[tauri::command(async)]
pub fn studio_infer(app: Doc, iris: Vec<String>) -> Result<StudioOut, String> {
    let id = active(&app).ok_or("There is no project yet.")?;
    let mut added = 0;
    {
        let mut guard = app.session.lock().unwrap();
        let session = guard.as_mut().filter(|s| s.has_model()).ok_or("Open a model first: this defines what a model uses and the schema lacks.")?;
        session.validate();
        let (Some(schema), Some(problems)) = (session.schema.as_ref(), session.problems()) else {
            return Err("The model is read without a schema, so nothing can be told to be missing from it.".into());
        };
        app.workspace.lock().unwrap().projects.edit(&id, |p| {
            added = project::infer(p, &session.store, schema, problems, &iris)?;
            Ok(())
        })?;
    }
    Ok(changed(&app, added))
}

#[derive(Serialize)]
pub struct EffectOut {
    /// Findings about what the project defines or makes stricter.
    findings: Vec<AboutOut>,
    /// What the model uses that no schema of the stack defines.
    undefined: Vec<Undefined>,
    micros: u128,
}

/// What the project comes to on the loaded model.
#[tauri::command(async)]
pub fn studio_effect(app: Doc) -> Option<EffectOut> {
    let clock = std::time::Instant::now();
    let iris = active(&app).and_then(|id| app.workspace.lock().unwrap().projects.get(&id).map(|p| p.iris())).unwrap_or_default();
    let mut guard = app.session.lock().unwrap();
    let session = guard.as_mut().filter(|s| s.has_model())?;
    let findings = session.findings_about(&iris);
    let undefined = if session.schema.is_some() { project::undefined(&session.store, session.problems()?) } else { Vec::new() };
    Some(EffectOut { findings, undefined, micros: clock.elapsed().as_micros() })
}

#[derive(Serialize)]
pub struct Choice {
    iri: String,
    name: String,
    /// "primitive", "datatype", "enumeration", "class" or "abstract class".
    kind: &'static str,
    unit: String,
}

#[derive(Serialize, Default)]
pub struct Choices {
    /// What an attribute can be typed by.
    types: Vec<Choice>,
    /// What a class can inherit from and an association can point to.
    classes: Vec<Choice>,
    profiles: Vec<String>,
}

/// What the forms of the studio offer to choose from: the classes and datatypes of the schema in use.
#[tauri::command(async)]
pub fn studio_choices(app: Doc) -> Choices {
    // The standard's profiles, then those of the project that is worked on.
    let id = active(&app);
    let own: Vec<String> = id.and_then(|id| app.workspace.lock().unwrap().projects.get(&id).map(|p| p.profiles.iter().map(|x| x.name.clone()).collect())).unwrap_or_default();
    let profiles: Vec<String> = schema::PROFILES.iter().map(|p| p.to_string()).chain(own).collect();
    let guard = app.session.lock().unwrap();
    let Some(sc) = guard.as_ref().and_then(|s| s.schema.as_ref()) else { return Choices { profiles, ..Default::default() } };
    let choice = |c: &schema::SClass| Choice { iri: c.iri.clone(), name: c.name.clone(), kind: c.kind.label(), unit: c.unit.clone() };
    let mut types: Vec<Choice> = sc.classes.iter().filter(|c| matches!(c.kind, ClassKind::Primitive | ClassKind::Datatype | ClassKind::Enum)).map(choice).collect();
    let mut classes: Vec<Choice> = sc.classes.iter().filter(|c| matches!(c.kind, ClassKind::Concrete | ClassKind::Abstract)).map(choice).collect();
    // Primitives first: they are what most attributes are.
    types.sort_by_key(|c| (c.kind != "primitive", c.name.to_lowercase()));
    classes.sort_by_key(|c| c.name.to_lowercase());
    Choices { types, classes, profiles }
}

/// What one definition of the project comes to in the exported files: RDFS and SHACL.
#[tauri::command(async)]
pub fn studio_preview(app: Doc, iri: &str) -> Option<(String, String)> {
    let id = active(&app)?;
    let guard = app.session.lock().unwrap();
    let ws = app.workspace.lock().unwrap();
    ws.projects.get(&id)?.preview(iri, guard.as_ref().and_then(|s| s.schema.as_ref()))
}

/// Write the project into `dir`: RDFS per profile, the constraints as SHACL and the project file.
#[tauri::command(async)]
pub fn studio_export(app: Doc, dir: &str) -> Result<Vec<String>, String> {
    let id = active(&app).ok_or("There is no project yet.")?;
    let guard = app.session.lock().unwrap();
    let ws = app.workspace.lock().unwrap();
    let project = ws.projects.get(&id).ok_or("There is no project yet.")?;
    let files = project.export(guard.as_ref().and_then(|s| s.schema.as_ref()));
    std::fs::create_dir_all(dir).map_err(|e| format!("{dir}: {e}"))?;
    let mut written = Vec::new();
    for (name, text) in files {
        let target = PathBuf::from(dir).join(&name);
        std::fs::write(&target, text).map_err(|e| format!("{}: {e}", target.display()))?;
        written.push(target.display().to_string());
    }
    Ok(written)
}

/// Take in a project file an export wrote.
#[tauri::command(async)]
pub fn studio_import(app: Doc, path: &str) -> Result<StudioOut, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let base = {
        let mut ws = app.workspace.lock().unwrap();
        let id = ws.projects.import(&bytes)?;
        ws.active = Some(id.clone());
        let known = ws.projects.get(&id).and_then(|p| app.library.lock().unwrap().base_of(p));
        if let Some(known) = &known {
            ws.projects.set_base(&id, known);
        }
        known
    };
    show_base(&app, base);
    Ok(changed(&app, 0))
}
