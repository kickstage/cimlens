//! Turning paths (XML files, zips, zips of zips, directories) into byte buffers.
//!
//! Plain files are memory-mapped. Zip entries are inflated in parallel with
//! libdeflate, which needs the whole compressed entry and the uncompressed
//! size up front; the zip central directory gives us both.

use crate::Xml;
use cimlens_model::build::Input;
use cimlens_model::store::{Store, Timings};
use cimlens_plugin::Part;
use rayon::prelude::*;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

// The bytes of a graph and zip archives are not CIMXML's alone; they are found here as well, as they always were.
pub use cimlens_model::input::{bad, central_directory, inflate, zip_files, Buf, Entry, Source};

/// A document as what a model is built from: a graph kept as its text.
pub fn text(source: Source) -> Input {
    Input::Text { source, syntax: &Xml }
}

/// What a data source or a format handed over, as what a model is built from. A document is taken to be CIMXML.
pub fn part(part: Part) -> Input {
    match part {
        Part::Built(built) => Input::Built(built),
        Part::Document(file) => text(Source { name: file.name, data: Buf::Owned(file.data) }),
    }
}

/// A model of documents.
pub fn build(sources: Vec<Source>) -> Result<(Store, Timings), String> {
    Store::build_from(sources.into_iter().map(text).collect())
}

fn has_ext(name: &str, ext: &str) -> bool {
    name.len() > ext.len() && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext)
}

/// CIMXML documents are usually `.xml`; schemas and some exports use `.rdf`.
fn is_doc(name: &str) -> bool {
    has_ext(name, ".xml") || has_ext(name, ".rdf")
}

/// The documents inside a zip archive held in memory.
pub fn unzip(name: &str, zip: &[u8]) -> io::Result<Vec<Source>> {
    expand_zip(name, zip)
}

fn walk(path: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    if path.is_dir() {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(path)?.filter_map(|e| e.ok().map(|e| e.path())).collect();
        entries.sort();
        for e in entries {
            walk(&e, out)?;
        }
    } else if let Some(name) = path.to_str() {
        if is_doc(name) || has_ext(name, ".zip") {
            out.push(path.to_path_buf());
        }
    }
    Ok(())
}

/// Load every CIMXML document reachable from `paths`.
pub fn load(paths: &[PathBuf]) -> io::Result<Vec<Source>> {
    let mut files = Vec::new();
    for p in paths {
        if !p.exists() {
            return Err(io::Error::new(io::ErrorKind::NotFound, p.display().to_string()));
        }
        walk(p, &mut files)?;
    }
    let nested: Vec<Vec<Source>> = files
        .par_iter()
        .map(|p| {
            let name = p.display().to_string();
            let file = File::open(p)?;
            if file.metadata()?.len() == 0 {
                return Ok(Vec::new());
            }
            // SAFETY: the mapping is read-only; a file truncated underneath us
            // would fault, which is the accepted trade-off for not copying.
            let map = unsafe { memmap2::Mmap::map(&file)? };
            if has_ext(&name, ".zip") {
                expand_zip(&name, &map)
            } else {
                Ok(vec![Source { name, data: Buf::Mmap(map) }])
            }
        })
        .collect::<io::Result<_>>()?;
    Ok(nested.into_iter().flatten().collect())
}

fn expand_zip(zip_name: &str, z: &[u8]) -> io::Result<Vec<Source>> {
    let entries = central_directory(z)?;
    let nested: Vec<Vec<Source>> = entries
        .par_iter()
        .filter(|e| !e.name.ends_with('/') && !e.name.starts_with("__MACOSX/"))
        .map(|e| {
            let name = format!("{zip_name}!{}", e.name);
            if has_ext(&e.name, ".zip") {
                expand_zip(&name, &inflate(z, e)?)
            } else if is_doc(&e.name) {
                Ok(vec![Source { name, data: Buf::Owned(inflate(z, e)?) }])
            } else {
                Ok(Vec::new())
            }
        })
        .collect::<io::Result<_>>()?;
    Ok(nested.into_iter().flatten().collect())
}
