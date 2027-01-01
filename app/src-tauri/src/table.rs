//! The table of a class that the window has on show: built once, then read in pages, sorted and exported.

use crate::docs::Doc;
use crate::{with_session, App};
use cimlens::table::{RowOut, Table, TableOut};
use std::sync::atomic::Ordering;
use std::sync::Mutex;

/// The table on show and the model it was built for.
#[derive(Default)]
pub struct Shown(Mutex<Option<(u64, Table)>>);

/// Run `f` on the table, if it still belongs to the loaded model.
fn with_table<T>(app: &App, shown: &Shown, f: impl FnOnce(&mut Table, &cimlens::view::Session) -> Result<T, String>) -> Result<T, String> {
    let generation = app.generation.load(Ordering::SeqCst);
    with_session(app, |s| match shown.0.lock().unwrap().as_mut() {
        Some((made, table)) if *made == generation => f(table, s),
        _ => Err("No table on show".into()),
    })
}

#[tauri::command(async)]
pub fn table_open(app: Doc, class: &str) -> Option<TableOut> {
    let generation = app.generation.load(Ordering::SeqCst);
    let session = app.session.lock().unwrap();
    let s = session.as_ref()?;
    let table = Table::build(s, class)?;
    let info = table.info(s);
    *app.shown.0.lock().unwrap() = Some((generation, table));
    Some(info)
}

#[tauri::command]
pub fn table_rows(app: Doc, offset: usize, limit: usize) -> Vec<RowOut> {
    with_table(&app, &app.shown, |t, s| Ok(t.rows(s, offset, limit))).unwrap_or_default()
}

#[tauri::command(async)]
pub fn table_sort(app: Doc, column: usize, descending: bool) -> Result<(), String> {
    with_table(&app, &app.shown, |t, s| {
        t.sort(s, column, descending);
        Ok(())
    })
}

/// An object as its files write it, one element per file.
#[tauri::command]
pub fn object_xml(app: Doc, res: u32) -> Vec<cimlens::xml::XmlOut> {
    app.session.lock().unwrap().as_ref().map(|s| cimlens::xml::object_xml(&s.store, res)).unwrap_or_default()
}

/// Write the whole model as tables, a class each: CSV files in a folder at `path`, or an Excel workbook there.
#[tauri::command(async)]
pub fn model_export(app: Doc, path: &str, format: &str) -> Result<cimlens::table::ExportOut, String> {
    let session = app.session.lock().unwrap();
    let s = session.as_ref().ok_or("No model loaded")?;
    let target = std::path::Path::new(path);
    match format {
        "xlsx" => cimlens::table::xlsx(s, target),
        _ => cimlens::table::csv_folder(s, target).map_err(|e| format!("{path}: {e}")),
    }
}

/// Write the table to a CSV file; returns the number of rows written.
#[tauri::command(async)]
pub fn table_export(app: Doc, path: &str) -> Result<usize, String> {
    with_table(&app, &app.shown, |t, s| {
        let file = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
        t.csv(s, std::io::BufWriter::new(file)).map_err(|e| format!("{path}: {e}"))
    })
}
