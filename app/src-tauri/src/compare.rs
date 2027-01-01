//! A second model loaded beside the window's own, to tell the two apart.

use crate::docs::Doc;
use cimlens::compare::{CompareOut, Comparison, DiffRows};
use cimlens::input;
use cimlens::names::file_name;
use std::path::PathBuf;

/// Load the model at `paths` and compare the window's model with it.
#[tauri::command(async)]
pub fn compare_open(app: Doc, paths: Vec<String>) -> Result<CompareOut, String> {
    let files: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let sources = input::load(&files).map_err(|e| e.to_string())?;
    if sources.is_empty() {
        return Err("No .xml or .zip files found".into());
    }
    let (other, _) = cimlens::input::build(sources)?;
    let name = match paths.as_slice() {
        [one] => file_name(one).to_string(),
        [first, rest @ ..] => format!("{} and {} more", file_name(first), rest.len()),
        [] => String::new(),
    };
    let session = app.session.lock().unwrap();
    let s = session.as_ref().ok_or("No model loaded")?;
    let comparison = Comparison::new(&s.store, other, name);
    let out = comparison.summary(&s.store);
    *app.compared.lock().unwrap() = Some(comparison);
    Ok(out)
}

#[tauri::command]
pub fn compare_rows(app: Doc, kind: &str, class: Option<&str>, offset: usize, limit: usize) -> Option<DiffRows> {
    let session = app.session.lock().unwrap();
    let compared = app.compared.lock().unwrap();
    Some(compared.as_ref()?.rows(&session.as_ref()?.store, kind, class, offset, limit))
}

/// Write the comparison as a difference model that turns the window's model into the other.
#[tauri::command(async)]
pub fn compare_export(app: Doc, path: &str) -> Result<(), String> {
    let session = app.session.lock().unwrap();
    let compared = app.compared.lock().unwrap();
    let (s, c) = session.as_ref().zip(compared.as_ref()).ok_or("Nothing is being compared")?;
    let file = c.difference(&s.store, &cimlens::stamp::now_utc(), &cimlens::stamp::new_uuid());
    std::fs::write(path, file.text).map_err(|e| format!("{path}: {e}"))
}

/// The comparison is over: the other model is let go.
#[tauri::command]
pub fn compare_close(app: Doc) {
    *app.compared.lock().unwrap() = None;
}
