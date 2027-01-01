//! CIMXML: the files CGMES models come as.
//!
//! One of the standard plugins of CIMlens, the parts of it that come as
//! plugins and are always there. It brings the format (`.xml`, `.rdf`, and
//! archives of them) and the exports that write files. A graph read from
//! CIMXML is kept as its text: values are places in the file, nothing is
//! copied, and the file goes out again as it came in but for what changed.
//! That is why this plugin is compiled in: the store reads such a graph
//! through its syntax (`Xml`), which a plugin in a sandbox could not offer
//! at any useful speed.
//!
//! The crate is also where the rest of CIMlens finds CIMXML as a library:
//! reading paths (`input`), the scanner (`parse`), writing (`codec`) and the
//! text of single objects (`xml`).

pub mod codec;
#[cfg(any(test, feature = "test-support"))]
pub mod fixtures;
pub mod input;
pub mod parse;
pub mod xml;

// Found under the names they have in the store's crate, by what was written when they were one.
pub(crate) use cimlens_model::{names, ops, store};

use cimlens_model::build::{Input, Syntax};
use cimlens_model::parse::{ChunkOut, Interner};
use cimlens_model::store::Store;
use cimlens_plugin::{Context, Exporter, File, Format, Host, Part, Plugin, Values};
use std::any::Any;
use std::path::PathBuf;

/// The syntax of a graph that was read from CIMXML.
pub struct Xml;

impl Syntax for Xml {
    fn parse(&self, text: &[u8], graph: u32, base: u64, symbols: &Interner, chunk_bytes: usize) -> Result<Vec<ChunkOut>, (String, usize)> {
        parse::parse_file(text, graph, base, symbols, chunk_bytes).map_err(|e| (e.0.to_string(), e.1))
    }

    fn decode(&self, raw: &str) -> String {
        parse::decode(raw)
    }
}

/// The exporter that writes the loaded files that have changes, in full: as `cimxml/files`.
pub const FILES: &str = "cimxml/files";

/// CIMXML as a plugin: the format, and the exports that write files.
pub struct Cimxml;

impl Plugin for Cimxml {
    fn id(&self) -> &str {
        "cimxml"
    }

    fn title(&self) -> &str {
        "CIMXML"
    }

    fn register(&self, host: &mut Host) {
        host.format(Documents);
        host.exporter(ChangedFiles);
    }
}

/// CIMXML documents, alone or in archives.
struct Documents;

impl Format for Documents {
    fn id(&self) -> &str {
        "cimxml"
    }

    fn title(&self) -> &str {
        "CGMES (CIMXML or zip)"
    }

    fn extensions(&self) -> Vec<String> {
        ["xml", "rdf", "zip"].map(String::from).to_vec()
    }

    fn read(&self, files: Vec<File>, _: &dyn Fn(&str)) -> Result<Vec<Part>, String> {
        let mut parts = Vec::new();
        for file in files {
            if file.name.to_ascii_lowercase().ends_with(".zip") {
                let inside = input::unzip(&file.name, &file.data).map_err(|e| format!("{}: {e}", file.name))?;
                parts.extend(inside.into_iter().map(|s| Part::Document(File { name: s.name, data: s.data.to_vec() })));
            } else {
                parts.push(Part::Document(file));
            }
        }
        Ok(parts)
    }

    /// Files are mapped into memory and archives inflated in parallel, folders walked: nothing is copied that need not be.
    fn open(&self, paths: &[String], into: &mut dyn Any, _: &dyn Fn(&str)) -> Option<Result<(), String>> {
        let inputs = into.downcast_mut::<Vec<Input>>()?;
        let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        Some(input::load(&paths).map(|sources| inputs.extend(sources.into_iter().map(input::text))).map_err(|e| e.to_string()))
    }
}

/// The loaded files that have changes, with what changed in place and every other byte as it was.
struct ChangedFiles;

impl Exporter for ChangedFiles {
    fn id(&self) -> &str {
        "files"
    }

    fn title(&self) -> &str {
        "Changed Files"
    }

    fn export(&self, cx: &Context, _: &Values) -> Result<Vec<File>, String> {
        let store = cx.native::<Store>().ok_or("This can only be done by a part of CIMlens itself")?;
        Ok(codec::edited_files(store).into_iter().map(|(name, data)| File { name, data }).collect())
    }
}
