//! Objects copied and deleted and references set: the model is read again each time.

use crate::docs::Doc;
use crate::App;
use cimlens::edit::EditState;
use cimlens::structure::{self, Candidate, DeletePlan, StructureOut};
use cimlens::view::Session;
use serde::Serialize;
use std::sync::atomic::Ordering;

/// The model after a change to its objects: every number an object went by before is void.
#[derive(Serialize)]
pub struct Restructured {
    pub state: EditState,
    /// The object to show.
    pub res: Option<u32>,
}

/// Put the model through `change`. Whatever was built on the old numbering goes: the comparison on show, and the table, which is tied to the generation.
pub fn restructure(app: &App, change: impl FnOnce(Session) -> Result<(Session, Option<u32>), (Session, String)>) -> Result<Restructured, String> {
    let mut guard = app.session.lock().unwrap();
    let session = guard.take().ok_or("No model loaded")?;
    match change(session) {
        Ok((session, res)) => {
            let state = session.store.edit_state();
            *guard = Some(session);
            app.generation.fetch_add(1, Ordering::SeqCst);
            *app.compared.lock().unwrap() = None;
            Ok(Restructured { state, res })
        }
        Err((session, e)) => {
            *guard = Some(session);
            Err(e)
        }
    }
}

#[tauri::command(async)]
pub fn object_delete_plan(app: Doc, res: u32) -> Option<DeletePlan> {
    app.session.lock().unwrap().as_ref().map(|s| structure::delete_plan(s, res))
}

#[tauri::command(async)]
pub fn object_delete(app: Doc, res: u32, cascade: bool) -> Result<Restructured, String> {
    restructure(&app, |s| structure::delete(s, res, cascade))
}

/// Copy an object, with `deep` together with what belongs to it; the copy is called `name`.
#[tauri::command(async)]
pub fn object_copy(app: Doc, res: u32, deep: bool, name: &str) -> Result<Restructured, String> {
    restructure(&app, |s| structure::copy(s, res, deep, name))
}

#[tauri::command(async)]
pub fn reference_candidates(app: Doc, prop: u32, query: &str) -> Vec<Candidate> {
    app.session.lock().unwrap().as_ref().map(|s| structure::candidates(s, prop, query, 60)).unwrap_or_default()
}

#[tauri::command(async)]
pub fn reference_set(app: Doc, prop: u32, target: u32) -> Result<Restructured, String> {
    restructure(&app, |s| structure::set_reference(s, prop, target))
}

/// Give an object an attribute it does not set: `value` for a literal or an enumeration value, `target` for a reference.
#[tauri::command(async)]
pub fn attribute_add(app: Doc, res: u32, iri: &str, value: &str, target: Option<u32>) -> Result<Restructured, String> {
    // A namespace the file does not declare yet goes by the prefix its project gave it.
    let prefix = app.workspace.lock().unwrap().projects.list().iter().find(|p| iri.starts_with(p.namespace.as_str())).map_or(String::new(), |p| p.prefix.clone());
    restructure(&app, |s| structure::add_attribute(s, res, iri, value, target, &prefix))
}

/// Objects an association that is not set yet may point at.
#[tauri::command(async)]
pub fn attribute_candidates(app: Doc, iri: &str, query: &str) -> Vec<Candidate> {
    app.session.lock().unwrap().as_ref().map(|s| structure::candidates_for(s, iri, query, 60)).unwrap_or_default()
}

#[tauri::command(async)]
pub fn structure_changes(app: Doc) -> StructureOut {
    app.session.lock().unwrap().as_mut().map(structure::changes).unwrap_or_default()
}
