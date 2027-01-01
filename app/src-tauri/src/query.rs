//! SPARQL on the window's model: the last answer is kept and read in pages, like a table.

use crate::docs::Doc;
use cimlens::view::Session;
use cimlens_query::{self as sparql, Answer, Cell, Fault, Vocabulary};
use serde::Serialize;
use spareval::CancellationToken;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// Rows kept of an answer. More than anyone reads; a query that gives more says so.
const MAX_ROWS: usize = 1_000_000;

/// The answer on show with the model it was given for, and the way to stop the query at work.
#[derive(Default)]
pub struct Asked {
    answer: Mutex<Option<(u64, Answer)>>,
    cancel: Mutex<CancellationToken>,
    /// The query the answer is to; written into an exported workbook.
    text: Mutex<String>,
}

#[derive(Serialize)]
pub struct AnswerOut {
    columns: Vec<String>,
    total: usize,
    /// The query gave more rows than are kept.
    more: bool,
    micros: u64,
}

#[derive(Serialize)]
pub struct CellOut {
    text: String,
    /// The object the value is, to open it.
    target: Option<u32>,
    /// "object", "iri", "value" or "" for nothing.
    kind: &'static str,
}

fn cell(s: &Session, cell: &Cell) -> CellOut {
    match cell {
        Cell::Empty => CellOut { text: String::new(), target: None, kind: "" },
        Cell::Res(res) if (*res as usize) < s.store.resource_count() => CellOut { text: s.label(*res), target: Some(*res), kind: "object" },
        Cell::Res(_) => CellOut { text: String::new(), target: None, kind: "" },
        Cell::Iri(iri) => CellOut { text: iri.clone(), target: None, kind: "iri" },
        Cell::Lit(text) => CellOut { text: text.clone(), target: None, kind: "value" },
    }
}

/// What a query on this model can name: prefixes, classes and their properties.
#[tauri::command(async)]
pub fn sparql_vocabulary(app: Doc) -> Option<Vocabulary> {
    app.session.lock().unwrap().as_ref().map(|s| sparql::vocabulary(&s.store, s.schema.as_ref()))
}

/// What is wrong with the query as written, if anything.
#[tauri::command(async)]
pub fn sparql_check(app: Doc, text: &str) -> Option<Fault> {
    app.session.lock().unwrap().as_ref().and_then(|s| sparql::check(&s.store, text))
}

#[tauri::command(async)]
pub fn sparql_run(app: Doc, text: &str) -> Result<AnswerOut, String> {
    let token = CancellationToken::new();
    *app.asked.cancel.lock().unwrap() = token.clone();
    let generation = app.generation.load(Ordering::SeqCst);
    let session = app.session.lock().unwrap();
    let s = session.as_ref().ok_or("No model loaded")?;
    // A fault in the engine must end the query, not the app.
    let answer =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sparql::run(&s.store, s.schema.as_ref(), text, MAX_ROWS, &token))).map_err(|_| "The query could not be run".to_string())??;
    let out = AnswerOut { columns: answer.columns.clone(), total: answer.rows.len(), more: answer.more, micros: answer.micros };
    *app.asked.text.lock().unwrap() = text.to_string();
    *app.asked.answer.lock().unwrap() = Some((generation, answer));
    Ok(out)
}

/// Ask the query at work to stop. It ends with the error "Stopped".
#[tauri::command]
pub fn sparql_stop(app: Doc) {
    app.asked.cancel.lock().unwrap().cancel();
}

#[tauri::command]
pub fn sparql_rows(app: Doc, offset: usize, limit: usize) -> Vec<Vec<CellOut>> {
    let generation = app.generation.load(Ordering::SeqCst);
    let session = app.session.lock().unwrap();
    let Some(s) = session.as_ref() else { return Vec::new() };
    match app.asked.answer.lock().unwrap().as_ref() {
        Some((made, answer)) if *made == generation => {
            let end = answer.rows.len().min(offset.saturating_add(limit.min(2000)));
            answer.rows[offset.min(end)..end].iter().map(|row| row.iter().map(|c| cell(s, c)).collect()).collect()
        }
        _ => Vec::new(),
    }
}

fn quote(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// Write the answer to a file: CSV, or an Excel workbook where the path ends in `.xlsx`.
/// Objects are written by name, with their mRID in a column of its own after it.
#[tauri::command(async)]
pub fn sparql_export(app: Doc, path: &str) -> Result<usize, String> {
    let generation = app.generation.load(Ordering::SeqCst);
    let session = app.session.lock().unwrap();
    let s = session.as_ref().ok_or("No model loaded")?;
    let asked = app.asked.answer.lock().unwrap();
    let answer = asked.as_ref().filter(|(made, _)| *made == generation).map(|(_, a)| a).ok_or("No answer on show")?;
    // A column that holds objects gets their mRIDs beside the names: the name is for reading, the mRID for other tools.
    let objects: Vec<bool> = (0..answer.columns.len()).map(|c| answer.rows.iter().any(|r| matches!(r[c], Cell::Res(_)))).collect();
    let mut head = Vec::new();
    let mut numeric = Vec::new();
    for (c, (name, &object)) in answer.columns.iter().zip(&objects).enumerate() {
        head.push(name.clone());
        numeric.push(!object && answer.rows.iter().all(|r| matches!(&r[c], Cell::Empty) || matches!(&r[c], Cell::Lit(t) if t.trim().parse::<f64>().is_ok())));
        if object {
            head.push(format!("{name} mRID"));
            numeric.push(false);
        }
    }
    let mut lines = answer.rows.iter().map(|row| {
        let mut line = Vec::with_capacity(head.len());
        for (value, &object) in row.iter().zip(&objects) {
            line.push(cell(s, value).text);
            if object {
                line.push(match value {
                    Cell::Res(res) if (*res as usize) < s.store.resource_count() => String::from_utf8_lossy(s.store.id(*res)).into_owned(),
                    _ => String::new(),
                });
            }
        }
        line
    });
    if path.to_ascii_lowercase().ends_with(".xlsx") {
        let (rows, cut) = cimlens::table::grid_xlsx(std::path::Path::new(path), &head, &numeric, &mut lines, &app.asked.text.lock().unwrap())?;
        return if cut { Err(format!("Only the first {rows} rows fit on a sheet; they were written to {path}. Export as CSV for all of them.")) } else { Ok(rows) };
    }
    let failed = |e: std::io::Error| format!("{path}: {e}");
    let mut w = std::io::BufWriter::new(std::fs::File::create(path).map_err(failed)?);
    // The byte order mark is what makes Excel read the file as UTF-8.
    writeln!(w, "\u{feff}{}", head.iter().map(|h| quote(h)).collect::<Vec<_>>().join(",")).map_err(failed)?;
    for line in lines {
        writeln!(w, "{}", line.iter().map(|c| quote(c)).collect::<Vec<_>>().join(",")).map_err(failed)?;
    }
    w.flush().map_err(failed)?;
    Ok(answer.rows.len())
}

/// How a query names an object.
#[tauri::command]
pub fn object_iri(app: Doc, res: u32) -> Option<String> {
    let session = app.session.lock().unwrap();
    let s = session.as_ref()?;
    ((res as usize) < s.store.resource_count()).then(|| format!("urn:uuid:{}", String::from_utf8_lossy(s.store.id(res))))
}

/// A query kept under a name, for any model.
#[derive(Serialize)]
pub struct Kept {
    name: String,
    text: String,
}

/// Kept queries are files in a folder of the application's data, so that they can be passed on as they are.
fn folder(handle: &AppHandle) -> Result<PathBuf, String> {
    handle.path().app_data_dir().map(|d| d.join("queries")).map_err(|e| e.to_string())
}

fn file_of(handle: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 120 || name.starts_with('.') || name.contains(['/', '\\', ':', '\0', '\n']) {
        return Err("A name of up to 120 characters without / \\ or : is needed".into());
    }
    Ok(folder(handle)?.join(format!("{name}.rq")))
}

#[tauri::command]
pub fn queries_list(handle: AppHandle) -> Vec<Kept> {
    let Ok(dir) = folder(&handle) else { return Vec::new() };
    let mut kept: Vec<Kept> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?.strip_suffix(".rq")?.to_string();
            Some(Kept { name, text: std::fs::read_to_string(&path).ok()? })
        })
        .collect();
    kept.sort_by_cached_key(|k| k.name.to_lowercase());
    kept
}

/// Keep a query under a name; one kept under that name before is replaced. Gives the folder it is in.
#[tauri::command]
pub fn query_keep(handle: AppHandle, name: &str, text: &str) -> Result<String, String> {
    let path = file_of(&handle, name)?;
    let dir = folder(&handle)?;
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, text)).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(dir.display().to_string())
}

#[tauri::command]
pub fn query_drop(handle: AppHandle, name: &str) -> Result<(), String> {
    let path = file_of(&handle, name)?;
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))
}
