//! All objects of one class as a table: an object a row, an attribute a column.
//! The problems of the model are a table of the same kind: a finding a row.
//!
//! The columns are the attributes any of the objects sets, in whichever file,
//! so that what the profiles say about an object stands in one row. The table
//! keeps only which objects and attributes it shows and in what order; values
//! are read from the store when rows are asked for, so edits show at once.

use crate::parse::{EXT, NONE, REF, SYM_MASK};
use crate::view::{local, Session};
use serde::Serialize;
use std::cmp::Ordering;
use std::io::{self, Write};

#[derive(Clone, Copy, PartialEq)]
enum Col {
    /// The name the lists show for the object.
    Label,
    Attr(u32),
    Id,
    /// Columns of the problems: the class of the object, how bad the finding is, its rule, what it is about, what it says.
    Class,
    Level,
    Rule,
    Subject,
    Message,
}

/// The name the table of the problems is asked for by. No class is called so.
pub const PROBLEMS: &str = "?problems";

pub struct Table {
    class: String,
    /// Rows are findings, not objects.
    problems: bool,
    /// Objects, or indices into the findings.
    rows: Vec<u32>,
    cols: Vec<Col>,
    /// Per column: every value it has is a number.
    numeric: Vec<bool>,
    /// Per column: the length in characters of its longer values, for a width to start with.
    chars: Vec<u16>,
}

/// Rows looked at for the widths of the columns, spread over the table.
const WIDTH_SAMPLE: usize = 400;

#[derive(Serialize)]
pub struct ColOut {
    /// "Name", "mRID" or the attribute with its class: "ACLineSegment.r".
    pub name: String,
    /// Empty for the name and the mRID.
    pub iri: String,
    /// From the schema; may be empty.
    pub unit: String,
    pub numeric: bool,
    /// Length in characters that fits nearly all of its values.
    pub chars: u16,
}

#[derive(Serialize)]
pub struct TableOut {
    pub class: String,
    /// "unknown" for a class the schema does not have, "own" for one of the user's projects.
    pub mark: Option<&'static str>,
    /// The class by its full name, to go to its definition or to define it.
    pub class_iri: String,
    pub total: usize,
    pub columns: Vec<ColOut>,
    /// The table of the problems: its rows are findings, as the filter of the problems list leaves them.
    pub problems: bool,
}

#[derive(Serialize)]
pub struct CellOut {
    pub text: String,
    /// The object a reference points to.
    pub target: Option<u32>,
}

#[derive(Serialize)]
pub struct RowOut {
    /// The object of the row; none for a finding about something else.
    pub res: Option<u32>,
    pub cells: Vec<CellOut>,
}

const NAME: &str = "IdentifiedObject.name";
const MRID: &str = "IdentifiedObject.mRID";

impl Table {
    /// The table of the class with this name, or `None` when the model has no such object.
    pub fn build(s: &Session, class: &str) -> Option<Table> {
        if class == PROBLEMS {
            return Table::problems(s);
        }
        let st = &s.store;
        let mut rows: Vec<u32> = (0..st.resource_count() as u32).filter(|&r| local(&st.syms[st.class(r) as usize]) == class).collect();
        if rows.is_empty() {
            return None;
        }
        // Attributes in the order the objects bring them up. The name and the mRID have columns of their own.
        let mut attrs: Vec<u32> = Vec::new();
        let mut seen = vec![false; st.syms.len()];
        for &r in &rows {
            for &fi in st.fragments(r) {
                for pi in st.frag_props(fi) {
                    let sym = st.props[pi].pred & SYM_MASK;
                    if !std::mem::replace(&mut seen[sym as usize], true) && !matches!(local(&st.syms[sym as usize]), NAME | MRID) {
                        attrs.push(sym);
                    }
                }
            }
        }
        let mut cols = vec![Col::Label];
        cols.extend(attrs.into_iter().map(Col::Attr));
        cols.push(Col::Id);

        let mut numeric = vec![true; cols.len()];
        let mut any = vec![false; cols.len()];
        for &r in &rows {
            for &fi in st.fragments(r) {
                for pi in st.frag_props(fi) {
                    let p = &st.props[pi];
                    let Some(c) = cols.iter().position(|&c| c == Col::Attr(p.pred & SYM_MASK)) else { continue };
                    any[c] = true;
                    if numeric[c] && (p.pred & REF != 0 || st.value(pi).trim().parse::<f64>().is_err()) {
                        numeric[c] = false;
                    }
                }
            }
        }
        for (n, a) in numeric.iter_mut().zip(&any) {
            *n &= a;
        }

        let mut table = Table { class: class.to_string(), problems: false, rows: Vec::new(), cols, numeric, chars: Vec::new() };
        table.order(s, &mut rows, 0, false);
        table.measure(s, &rows);
        table.rows = rows;
        Some(table)
    }

    /// The findings the problems list shows, in its order: by rule, then by what they are about.
    fn problems(s: &Session) -> Option<Table> {
        s.problems()?;
        let rows = s.shown_findings();
        let cols = vec![Col::Label, Col::Class, Col::Level, Col::Rule, Col::Subject, Col::Message, Col::Id];
        let mut table = Table { class: "Problems".into(), problems: true, rows: Vec::new(), numeric: vec![false; cols.len()], cols, chars: Vec::new() };
        table.measure(s, &rows);
        table.rows = rows;
        Some(table)
    }

    /// Set the widths the columns start with.
    fn measure(&mut self, s: &Session, rows: &[u32]) {
        if rows.is_empty() {
            self.chars = vec![0; self.cols.len()];
            return;
        }
        let table = &*self;
        // A column is as wide as nearly all of its values need: one very long text does not set the width for the rest.
        let step = rows.len().div_ceil(WIDTH_SAMPLE).max(1);
        self.chars = table
            .cols
            .iter()
            .map(|&c| {
                let mut lens: Vec<u16> = rows.iter().step_by(step).map(|&r| table.cell(s, r, c).text.chars().count().min(u16::MAX as usize) as u16).collect();
                lens.sort_unstable();
                lens[(lens.len() * 19 / 20).min(lens.len() - 1)]
            })
            .collect();
    }

    pub fn info(&self, s: &Session) -> TableOut {
        let st = &s.store;
        let columns = self
            .cols
            .iter()
            .zip(self.numeric.iter().zip(&self.chars))
            .map(|(&c, (&numeric, &chars))| match c {
                Col::Label => ColOut { name: if self.problems { "Object" } else { "Name" }.into(), iri: String::new(), unit: String::new(), numeric, chars },
                Col::Id => ColOut { name: "mRID".into(), iri: String::new(), unit: String::new(), numeric, chars },
                Col::Class | Col::Level | Col::Rule | Col::Subject | Col::Message => {
                    let name = match c {
                        Col::Class => "Class",
                        Col::Level => "Level",
                        Col::Rule => "Rule",
                        Col::Subject => "About",
                        _ => "Message",
                    };
                    ColOut { name: name.into(), iri: String::new(), unit: String::new(), numeric, chars }
                }
                Col::Attr(sym) => {
                    let iri = &st.syms[sym as usize];
                    let unit = s.schema.as_ref().and_then(|sc| sc.prop(iri).map(|p| sc.type_of(&sc.props[p as usize]).1)).unwrap_or_default();
                    ColOut { name: local(iri).to_string(), iri: iri.clone(), unit: unit.to_string(), numeric, chars }
                }
            })
            .collect();
        if self.problems {
            return TableOut { class: self.class.clone(), mark: None, class_iri: String::new(), total: self.rows.len(), columns, problems: true };
        }
        let mark = self.rows.first().and_then(|&res| s.mark(&s.store.syms[s.store.class(res) as usize]));
        let class_iri = self.rows.first().map(|&res| s.store.syms[s.store.class(res) as usize].clone()).unwrap_or_default();
        TableOut { class: self.class.clone(), mark, class_iri, total: self.rows.len(), columns, problems: false }
    }

    /// What a cell of the problems shows; `at` is the finding.
    fn finding_cell(&self, s: &Session, at: u32, col: Col) -> CellOut {
        let Some(problems) = s.problems() else { return CellOut { text: String::new(), target: None } };
        let f = &problems.findings[at as usize];
        let bound = f.res != NONE;
        let text = match col {
            Col::Label if bound => s.label(f.res),
            Col::Label => problems.notes[f.extra as usize].focus.clone(),
            Col::Id if bound => String::from_utf8_lossy(s.store.id(f.res)).into_owned(),
            Col::Class if bound => s.class_name(f.res).to_string(),
            Col::Level => problems.info(f).level.to_string(),
            Col::Rule => problems.info(f).title.to_string(),
            Col::Subject => crate::validate::subject_name(&s.store, s.schema.as_ref(), f.subject).to_string(),
            Col::Message => problems.message(&s.store, s.schema.as_ref(), &s.file_profiles, f),
            _ => String::new(),
        };
        CellOut { text, target: None }
    }

    /// The object a row stands for.
    fn object(&self, s: &Session, row: u32) -> Option<u32> {
        if !self.problems {
            return Some(row);
        }
        s.problems().map(|p| p.findings[row as usize].res).filter(|&res| res != NONE)
    }

    /// What one cell shows. An attribute set more than once has its values side by side.
    fn cell(&self, s: &Session, res: u32, col: Col) -> CellOut {
        if self.problems {
            return self.finding_cell(s, res, col);
        }
        let st = &s.store;
        let sym = match col {
            Col::Label => return CellOut { text: s.label(res), target: None },
            Col::Id => return CellOut { text: String::from_utf8_lossy(st.id(res)).into_owned(), target: None },
            Col::Attr(sym) => sym,
            _ => return CellOut { text: String::new(), target: None },
        };
        let mut out = CellOut { text: String::new(), target: None };
        for &fi in st.fragments(res) {
            for pi in st.frag_props(fi) {
                let p = &st.props[pi];
                if p.pred & SYM_MASK != sym {
                    continue;
                }
                let raw = || String::from_utf8_lossy(st.text(pi)).into_owned();
                let (text, target) = if p.pred & REF == 0 {
                    (st.value(pi).into_owned(), None)
                } else if p.pred & EXT != 0 {
                    (local(&raw()).to_string(), None)
                } else if st.targets[pi] == NONE {
                    (raw(), None)
                } else {
                    (s.label(st.targets[pi]), Some(st.targets[pi]))
                };
                if out.text.is_empty() {
                    out = CellOut { text, target };
                } else if out.text != text {
                    out.text = format!("{}, {}", out.text, text);
                    out.target = None;
                }
            }
        }
        out
    }

    pub fn rows(&self, s: &Session, offset: usize, limit: usize) -> Vec<RowOut> {
        let end = self.rows.len().min(offset.saturating_add(limit));
        self.rows[offset.min(end)..end].iter().map(|&res| RowOut { res: self.object(s, res), cells: self.cols.iter().map(|&c| self.cell(s, res, c)).collect() }).collect()
    }

    /// Order `rows` by one column. Rows without a value come last either way.
    fn order(&self, s: &Session, rows: &mut Vec<u32>, col: usize, descending: bool) {
        let Some(&c) = self.cols.get(col) else { return };
        let numeric = self.numeric[col];
        let mut keyed: Vec<(Option<f64>, String, u32)> = rows
            .iter()
            .map(|&r| {
                let text = self.cell(s, r, c).text;
                let number = if numeric { text.trim().parse::<f64>().ok() } else { None };
                (number, text.to_lowercase(), r)
            })
            .collect();
        keyed.sort_by(|a, b| {
            let empty = a.1.is_empty().cmp(&b.1.is_empty());
            if empty != Ordering::Equal {
                return empty;
            }
            let by = if numeric { a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal) } else { natural(&a.1, &b.1) };
            if descending {
                by.reverse()
            } else {
                by
            }
        });
        *rows = keyed.into_iter().map(|k| k.2).collect();
    }

    pub fn sort(&mut self, s: &Session, col: usize, descending: bool) {
        let mut rows = std::mem::take(&mut self.rows);
        self.order(s, &mut rows, col, descending);
        self.rows = rows;
    }

    /// The table as comma-separated values, in the order on show, the mRID first.
    pub fn csv(&self, s: &Session, mut w: impl Write) -> io::Result<usize> {
        let info = self.info(s);
        let last = self.cols.len() - 1;
        // The mRID is what other tools key on, so it leads; on screen it trails, out of the way.
        let order: Vec<usize> = std::iter::once(last).chain(0..last).collect();
        // The byte order mark is what makes Excel read the file as UTF-8.
        w.write_all("\u{feff}".as_bytes())?;
        let head: Vec<String> = order.iter().map(|&i| quote(&info.columns[i].name)).collect();
        writeln!(w, "{}", head.join(","))?;
        for &res in &self.rows {
            let line: Vec<String> = order.iter().map(|&i| quote(&self.cell(s, res, self.cols[i]).text)).collect();
            writeln!(w, "{}", line.join(","))?;
        }
        Ok(self.rows.len())
    }
}

/// What writing the whole model as tables did.
#[derive(Serialize, Debug, Default)]
pub struct ExportOut {
    /// Files or sheets: one per class.
    pub classes: usize,
    pub rows: usize,
    /// Classes with more objects than a sheet holds; the rest of their rows is left out.
    pub cut: Vec<String>,
}

/// One class of the whole model: the head and each row, the mRID first.
/// A reference is the mRID of what it points to, so that the tables can be joined.
struct Sheet<'a> {
    table: Table,
    s: &'a Session,
    order: Vec<usize>,
}

impl<'a> Sheet<'a> {
    fn of(s: &'a Session, class: &str) -> Option<Sheet<'a>> {
        let table = Table::build(s, class)?;
        let last = table.cols.len() - 1;
        Some(Sheet { table, s, order: std::iter::once(last).chain(0..last).collect() })
    }

    fn head(&self) -> Vec<String> {
        let info = self.table.info(self.s);
        self.order.iter().map(|&i| info.columns[i].name.clone()).collect()
    }

    fn row(&self, res: u32) -> impl Iterator<Item = String> + '_ {
        let st = &self.s.store;
        self.order.iter().map(move |&i| {
            let cell = self.table.cell(self.s, res, self.table.cols[i]);
            match cell.target {
                Some(target) => String::from_utf8_lossy(st.id(target)).into_owned(),
                None => cell.text,
            }
        })
    }
}

/// The whole model as CSV files in the folder `dir`, one per class, named after it.
pub fn csv_folder(s: &Session, dir: &std::path::Path) -> io::Result<ExportOut> {
    use rayon::prelude::*;
    std::fs::create_dir_all(dir)?;
    let rows: Vec<usize> = s
        .classes()
        .par_iter()
        .map(|class| {
            let Some(sheet) = Sheet::of(s, &class.name) else { return Ok(0) };
            let mut w = io::BufWriter::new(std::fs::File::create(dir.join(format!("{}.csv", class.name)))?);
            w.write_all("\u{feff}".as_bytes())?;
            writeln!(w, "{}", sheet.head().iter().map(|h| quote(h)).collect::<Vec<_>>().join(","))?;
            for &res in &sheet.table.rows {
                writeln!(w, "{}", sheet.row(res).map(|c| quote(&c)).collect::<Vec<_>>().join(","))?;
            }
            w.flush()?;
            Ok(sheet.table.rows.len())
        })
        .collect::<io::Result<_>>()?;
    Ok(ExportOut { classes: rows.len(), rows: rows.iter().sum(), cut: Vec::new() })
}

/// A sheet name Excel takes: at most 31 characters, none of `[]:*?/\`, no two alike whatever the case.
#[cfg(feature = "xlsx")]
fn sheet_name(class: &str, taken: &mut Vec<String>) -> String {
    let clean: String = class.chars().map(|c| if "[]:*?/\\".contains(c) { '_' } else { c }).collect();
    let mut name: String = clean.chars().take(31).collect();
    let mut n = 2;
    while taken.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
        let tail = format!("~{n}");
        name = clean.chars().take(31 - tail.len()).chain(tail.chars()).collect();
        n += 1;
    }
    taken.push(name.clone());
    name
}

/// The whole model as an Excel workbook: a sheet per class behind a first sheet that lists them.
#[cfg(feature = "xlsx")]
pub fn xlsx(s: &Session, path: &std::path::Path) -> Result<ExportOut, String> {
    use rust_xlsxwriter::{Format, Workbook, Worksheet};
    /// Rows a sheet holds below its head, and characters a cell holds.
    const ROWS: usize = 1_048_575;
    const CHARS: usize = 32_767;
    const COLS: usize = 16_384;

    let bold = Format::new().set_bold();
    let classes = s.classes();
    let mut taken = vec!["Classes".to_string()];
    let names: Vec<String> = classes.iter().map(|c| sheet_name(&c.name, &mut taken)).collect();
    let mut out = ExportOut::default();

    let fill = |class: &str, name: &str| -> Result<(Worksheet, usize, bool), rust_xlsxwriter::XlsxError> {
        let mut ws = Worksheet::new();
        ws.set_name(name)?;
        let Some(sheet) = Sheet::of(s, class) else { return Ok((ws, 0, false)) };
        let head = sheet.head();
        let width = head.len().min(COLS);
        let info = sheet.table.info(s);
        for (c, title) in head.iter().take(width).enumerate() {
            ws.write_string_with_format(0, c as u16, title, &bold)?;
            let i = sheet.order[c];
            ws.set_column_width(c as u16, (info.columns[i].chars.max(title.chars().count() as u16) as f64 + 2.0).clamp(8.0, 60.0))?;
        }
        ws.set_freeze_panes(1, 2)?;
        let rows = &sheet.table.rows[..sheet.table.rows.len().min(ROWS)];
        for (r, &res) in rows.iter().enumerate() {
            for (c, text) in sheet.row(res).take(width).enumerate() {
                if text.is_empty() {
                    continue;
                }
                // A number where the whole column is numbers, as long as Excel keeps every digit of it.
                let number = sheet.table.numeric[sheet.order[c]].then(|| text.trim()).filter(|t| t.len() <= 15).and_then(|t| t.parse::<f64>().ok());
                match number {
                    Some(n) if n.is_finite() => ws.write_number(r as u32 + 1, c as u16, n)?,
                    _ if text.len() > CHARS => ws.write_string(r as u32 + 1, c as u16, text.chars().take(CHARS).collect::<String>())?,
                    _ => ws.write_string(r as u32 + 1, c as u16, text)?,
                };
            }
        }
        if !rows.is_empty() {
            ws.autofilter(0, 0, rows.len() as u32, width as u16 - 1)?;
        }
        Ok((ws, rows.len(), rows.len() < sheet.table.rows.len()))
    };
    use rayon::prelude::*;
    let sheets: Vec<_> = classes.par_iter().zip(&names).map(|(class, name)| fill(&class.name, name)).collect::<Result<_, _>>().map_err(|e| e.to_string())?;

    let mut book = Workbook::new();
    let list = book.add_worksheet();
    (|| -> Result<(), rust_xlsxwriter::XlsxError> {
        list.set_name("Classes")?;
        list.write_string_with_format(0, 0, "Class", &bold)?;
        list.write_string_with_format(0, 1, "Objects", &bold)?;
        list.set_column_width(0, 44)?;
        list.set_column_width(1, 12)?;
        list.set_freeze_panes(1, 0)?;
        for (i, (class, name)) in classes.iter().zip(&names).enumerate() {
            list.write_url_with_text(i as u32 + 1, 0, format!("internal:'{name}'!A1").as_str(), &class.name)?;
            list.write_number(i as u32 + 1, 1, class.count as f64)?;
        }
        Ok(())
    })()
    .map_err(|e| e.to_string())?;
    for ((ws, rows, cut), class) in sheets.into_iter().zip(&classes) {
        book.push_worksheet(ws);
        out.classes += 1;
        out.rows += rows;
        if cut {
            out.cut.push(class.name.clone());
        }
    }
    book.save(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(out)
}

/// What a query gave as an Excel workbook: the rows on a first sheet, the query that gave them on a second.
/// `numeric` says which columns hold only numbers. Gives the rows written and whether some did not fit.
#[cfg(feature = "xlsx")]
pub fn grid_xlsx(path: &std::path::Path, head: &[String], numeric: &[bool], rows: &mut dyn Iterator<Item = Vec<String>>, query: &str) -> Result<(usize, bool), String> {
    use rust_xlsxwriter::{Format, Workbook, XlsxError};
    const ROWS: usize = 1_048_575;
    const CHARS: usize = 32_767;
    let width = head.len().min(16_384);
    let bold = Format::new().set_bold();
    let mut book = Workbook::new();
    let mut written = 0;
    let mut cut = false;
    (|| -> Result<(), XlsxError> {
        let ws = book.add_worksheet();
        ws.set_name("Answer")?;
        let mut chars: Vec<usize> = head.iter().map(|h| h.chars().count()).collect();
        for (c, title) in head.iter().take(width).enumerate() {
            ws.write_string_with_format(0, c as u16, title, &bold)?;
        }
        ws.set_freeze_panes(1, 0)?;
        for row in rows {
            if written == ROWS {
                cut = true;
                break;
            }
            for (c, text) in row.into_iter().take(width).enumerate() {
                if text.is_empty() {
                    continue;
                }
                // A number where the whole column is numbers, as long as Excel keeps every digit of it.
                let number = numeric[c].then(|| text.trim()).filter(|t| t.len() <= 15).and_then(|t| t.parse::<f64>().ok());
                if written < 1000 {
                    chars[c] = chars[c].max(text.chars().count());
                }
                match number {
                    Some(n) if n.is_finite() => ws.write_number(written as u32 + 1, c as u16, n)?,
                    _ if text.len() > CHARS => ws.write_string(written as u32 + 1, c as u16, text.chars().take(CHARS).collect::<String>())?,
                    _ => ws.write_string(written as u32 + 1, c as u16, text)?,
                };
            }
            written += 1;
        }
        for (c, &n) in chars.iter().take(width).enumerate() {
            ws.set_column_width(c as u16, (n as f64 + 2.0).clamp(8.0, 60.0))?;
        }
        if written > 0 && width > 0 {
            ws.autofilter(0, 0, written as u32, width as u16 - 1)?;
        }
        let ws = book.add_worksheet();
        ws.set_name("Query")?;
        ws.set_column_width(0, 120)?;
        let mono = Format::new().set_font_name("Menlo");
        for (r, line) in query.lines().take(ROWS).enumerate() {
            ws.write_string_with_format(r as u32, 0, line.chars().take(CHARS).collect::<String>(), &mono)?;
        }
        Ok(())
    })()
    .map_err(|e| e.to_string())?;
    book.save(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((written, cut))
}

#[cfg(all(test, feature = "xlsx"))]
#[test]
fn an_answer_is_written_as_a_workbook() {
    let path = std::env::temp_dir().join(format!("cimlens-grid-{}.xlsx", std::process::id()));
    let head = vec!["object".to_string(), "object mRID".to_string(), "x".to_string()];
    let mut rows = vec![vec!["North".to_string(), "s1".to_string(), "2.5".to_string()], vec!["South".to_string(), "s2".to_string(), String::new()]].into_iter();
    let done = grid_xlsx(&path, &head, &[false, false, true], &mut rows, "SELECT ?object ?x\nWHERE { ?object a ?class }");
    let bytes = std::fs::read(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    assert_eq!(done, Ok((2, false)));
    assert!(bytes.starts_with(b"PK"), "a zip archive, as a workbook is");
}

fn quote(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// Text order in which runs of digits count as numbers: "T2" before "T10".
fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let run = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(d) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(d);
                        it.next();
                    }
                    digits.trim_start_matches('0').to_string()
                };
                let (m, n) = (run(&mut x), run(&mut y));
                let by = m.len().cmp(&n.len()).then_with(|| m.cmp(&n));
                if by != Ordering::Equal {
                    return by;
                }
            }
            (Some(p), Some(q)) => {
                if p != q {
                    return p.cmp(&q);
                }
                x.next();
                y.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::store;

    const EQ: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
  <cim:Substation rdf:ID="_s1"><cim:IdentifiedObject.name>North</cim:IdentifiedObject.name></cim:Substation>
  <cim:ACLineSegment rdf:ID="_l10">
    <cim:IdentifiedObject.name>L10</cim:IdentifiedObject.name>
    <cim:ACLineSegment.r>12.5</cim:ACLineSegment.r>
    <cim:Equipment.EquipmentContainer rdf:resource="#_s1"/>
  </cim:ACLineSegment>
  <cim:ACLineSegment rdf:ID="_l2">
    <cim:IdentifiedObject.name>L2</cim:IdentifiedObject.name>
    <cim:ACLineSegment.r>3</cim:ACLineSegment.r>
    <cim:IdentifiedObject.description>a "quoted", one</cim:IdentifiedObject.description>
  </cim:ACLineSegment>
  <cim:ACLineSegment rdf:ID="_l3"><cim:IdentifiedObject.name>L3</cim:IdentifiedObject.name></cim:ACLineSegment>
</rdf:RDF>"##;
    const SSH: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
  <cim:ACLineSegment rdf:about="#_l2"><cim:Equipment.inService>true</cim:Equipment.inService></cim:ACLineSegment>
</rdf:RDF>"##;

    fn names(t: &Table, s: &Session) -> Vec<String> {
        t.rows(s, 0, 10).into_iter().map(|r| r.cells[0].text.clone()).collect()
    }

    #[test]
    fn a_class_reads_as_a_table_across_its_files() {
        let s = Session::new(store(&[("m_EQ.xml", EQ), ("m_SSH.xml", SSH)]));
        assert!(Table::build(&s, "Breaker").is_none());
        let mut t = Table::build(&s, "ACLineSegment").unwrap();
        let info = t.info(&s);
        let cols: Vec<&str> = info.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(cols, ["Name", "ACLineSegment.r", "Equipment.EquipmentContainer", "IdentifiedObject.description", "Equipment.inService", "mRID"]);
        assert_eq!(info.columns.iter().map(|c| c.numeric).collect::<Vec<_>>(), [false, true, false, false, false, false]);
        assert_eq!(names(&t, &s), ["L2", "L3", "L10"], "names in natural order");
        assert_eq!(info.columns.iter().map(|c| c.chars).collect::<Vec<_>>(), [3, 4, 5, 15, 4, 3]);

        let l10 = &t.rows(&s, 2, 1)[0];
        assert_eq!((l10.cells[2].text.as_str(), l10.cells[2].target), ("North", s.store.lookup(b"s1")));
        assert_eq!(t.rows(&s, 0, 1)[0].cells[4].text, "true", "a value from the second file");

        t.sort(&s, 1, true);
        assert_eq!(names(&t, &s), ["L10", "L2", "L3"], "numbers as numbers, the row without one last");
        t.sort(&s, 1, false);
        assert_eq!(names(&t, &s), ["L2", "L10", "L3"]);

        let mut out = Vec::new();
        assert_eq!(t.csv(&s, &mut out).unwrap(), 3);
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
        assert_eq!(lines[0], "mRID,Name,ACLineSegment.r,Equipment.EquipmentContainer,IdentifiedObject.description,Equipment.inService");
        assert_eq!(lines[1], "l2,L2,3,,\"a \"\"quoted\"\", one\",true");
    }
}
