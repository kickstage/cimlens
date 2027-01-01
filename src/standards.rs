//! The standards a model can be read against: the two CGMES schemas that ship
//! with the app, packages downloaded from ENTSO-E's application profiles
//! library, and RDFS files the user adds.
//!
//! A package is a folder of files with a `manifest.json`. Schema packages
//! (RDFS) feed the schema layer; rule sets (SHACL) are kept for the rule
//! engine. Profiles the user writes (`project`) belong to a workspace and are
//! handed in where a schema is put together: they join every schema they are
//! switched on for. Fetching bytes is the caller's business: this module never
//! touches the network.

use crate::input::{self, Buf, Source};
use crate::project::{safe_id, Project};
use crate::schema::{self, Schema};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const SCHEMA: &str = "schema";
pub const RULES: &str = "rules";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Manifest {
    pub id: String,
    pub title: String,
    pub version: String,
    /// `SCHEMA` or `RULES`.
    pub kind: String,
    /// Where the files came from: a URL or a local path.
    pub source: String,
    pub licence: String,
    /// Schema packages: the namespace most of their classes live in, with the
    /// trailing `#`. A model that uses it gets this package.
    pub namespace: String,
    pub files: usize,
    /// Seconds since the Unix epoch.
    pub installed: u64,
    /// Commit the download was taken from, when the archive names it.
    pub commit: String,
    /// Whether file names tell the CGMES profile (EQ, SSH ...).
    pub cgmes_profiles: bool,
}

/// Something that can be downloaded.
pub struct Offer {
    pub id: &'static str,
    pub title: &'static str,
    pub version: &'static str,
    pub kind: &'static str,
    pub about: &'static str,
    /// Zip archive of the repository.
    pub url: &'static str,
    /// Shown as the source.
    pub home: &'static str,
    /// Folder inside the archive (below its top folder) and the extension of the files wanted.
    pub folder: &'static str,
    pub ext: &'static str,
    pub licence: &'static str,
}

/// ENTSO-E's application profiles library, all Apache-2.0.
pub const CATALOG: [Offer; 4] = [
    Offer {
        id: "nc",
        title: "Network code profiles",
        version: "latest",
        kind: SCHEMA,
        about: "Contingencies, remedial actions, assessed elements, schedules and the other profiles the network codes add on top of CGMES.",
        url: "https://codeload.github.com/entsoe/NC-AP/zip/refs/heads/main",
        home: "github.com/entsoe/NC-AP",
        folder: "NCP/RDFS/",
        ext: ".rdf",
        licence: "Apache-2.0",
    },
    Offer {
        id: "cgmes-3.0-rules",
        title: "CGMES 3.0 constraints",
        version: "latest",
        kind: RULES,
        about: "The SHACL constraints published with CGMES 3.0.",
        url: "https://codeload.github.com/entsoe/CGMES-AP/zip/refs/heads/main",
        home: "github.com/entsoe/CGMES-AP",
        folder: "CGMES/SHACL/",
        ext: ".ttl",
        licence: "Apache-2.0",
    },
    Offer {
        id: "nc-rules",
        title: "Network code constraints",
        version: "latest",
        kind: RULES,
        about: "The SHACL constraints published with the network code profiles.",
        url: "https://codeload.github.com/entsoe/NC-AP/zip/refs/heads/main",
        home: "github.com/entsoe/NC-AP",
        folder: "NCP/SHACL/",
        ext: ".ttl",
        licence: "Apache-2.0",
    },
    Offer {
        id: "qocdc-2.4.15-rules",
        title: "QoCDC 4.1.4 for CGMES 2.4.15",
        version: "4.1.4",
        kind: RULES,
        about: "ENTSO-E's Quality of CGMES Datasets and Calculations rules, levels 2 to 8, as SHACL.",
        url: "https://codeload.github.com/entsoe/QoCDC-AP/zip/refs/heads/main",
        home: "github.com/entsoe/QoCDC-AP",
        folder: "CGMES_v2_4_constraints/QoCDC4_1_4/",
        ext: ".ttl",
        licence: "Apache-2.0",
    },
];

struct Bundled {
    id: &'static str,
    title: &'static str,
    version: &'static str,
    namespace: &'static str,
}

const BUNDLED: [Bundled; 2] = [
    Bundled { id: "cgmes-2.4.15", title: "CGMES 2.4.15", version: "2.4.15", namespace: "http://iec.ch/TC57/2013/CIM-schema-cim16#" },
    Bundled { id: "cgmes-3.0", title: "CGMES 3.0", version: "3.0", namespace: "http://iec.ch/TC57/CIM100#" },
];

/// One line of the standards list.
#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub version: String,
    pub kind: String,
    pub about: String,
    pub source: String,
    pub licence: String,
    /// "bundled", "installed", "available", or "project" for a profile of the studio.
    pub state: &'static str,
    /// Schema packages: taken into account when a model uses their namespace.
    pub enabled: bool,
    /// Whether a fresh copy can be downloaded.
    pub downloadable: bool,
    pub namespace: String,
    pub files: usize,
    pub installed: u64,
    pub commit: String,
    /// Where an update is looked for: the repository on GitHub and the folder in it.
    pub repo: String,
    pub folder: String,
}

/// The kind of a studio project in the standards list.
pub const PROJECT: &str = "project";

fn namespace_of(iri: &str) -> Option<&str> {
    iri.find('#').map(|at| &iri[..=at])
}

/// The namespaces of the standards a project builds on: where the classes it
/// extends, inherits from, points to and tightens live. None for a project
/// that stands by itself.
pub fn builds_on(p: &Project) -> Vec<String> {
    let own: Vec<&str> = std::iter::once(p.namespace.as_str()).chain(p.classes.iter().filter_map(|c| namespace_of(&c.iri))).collect();
    let used = p.classes.iter().map(|c| c.parent.as_str()).chain(p.attributes.iter().flat_map(|a| [a.class.as_str(), a.datatype.as_str()])).chain(p.overrides.iter().map(|o| o.iri.as_str()));
    let mut out: Vec<String> = used.filter_map(namespace_of).filter(|ns| !own.contains(ns)).map(str::to_string).collect();
    out.sort();
    out.dedup();
    out
}

/// Whether a project goes with schemas of these namespaces: it builds on one of them, or on none at all.
fn fits(p: &Project, spaces: &[String]) -> bool {
    let base = builds_on(p);
    base.is_empty() || base.iter().any(|ns| spaces.contains(ns))
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    disabled: Vec<String>,
}

pub struct Library {
    /// Where installed packages live; `None` gives the bundled schemas only.
    dir: Option<PathBuf>,
    state: State,
}

/// The id a project has among the packages of a schema.
pub fn project_package(id: &str) -> String {
    format!("project-{id}")
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Files by name, each with what is in it.
pub type Files = Vec<(String, Vec<u8>)>;

/// The files of one folder of a repository archive, named by their path below
/// that folder with `/` turned into `_`. GitHub puts everything under one top
/// folder and writes the commit into the archive comment.
pub fn from_archive(zip: &[u8], folder: &str, ext: &str) -> io::Result<(Files, String)> {
    let mut files = Vec::new();
    for (name, data) in input::zip_files(zip, |name| {
        let below = name.split_once('/').map_or("", |(_, rest)| rest);
        (below.starts_with(folder) && below.to_ascii_lowercase().ends_with(ext)) || matches!(below, "LICENSE.txt" | "NOTICE.txt")
    })? {
        let below = name.split_once('/').map_or("", |(_, rest)| rest);
        let short = below.strip_prefix(folder).unwrap_or(below).replace('/', "_");
        files.push((short, data));
    }
    let tail = &zip[zip.len().saturating_sub(40)..];
    let commit = if tail.len() == 40 && tail.iter().all(|b| b.is_ascii_hexdigit()) { String::from_utf8_lossy(tail).into_owned() } else { String::new() };
    Ok((files, commit))
}

fn sources(files: &[(String, Vec<u8>)]) -> Vec<Source> {
    files
        .iter()
        .filter(|(name, _)| name.to_ascii_lowercase().ends_with(".rdf") || name.to_ascii_lowercase().ends_with(".xml"))
        .map(|(name, data)| Source { name: name.clone(), data: Buf::Owned(data.clone()) })
        .collect()
}

/// The namespace most classes of a set of RDFS files live in.
fn main_namespace(files: &[(String, Vec<u8>)]) -> Result<String, String> {
    let schema = Schema::from_parts("check".into(), Vec::new(), vec![(sources(files), false)])?;
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for c in &schema.classes {
        if let Some(at) = c.iri.rfind('#') {
            *counts.entry(&c.iri[..=at]).or_default() += 1;
        }
    }
    counts.into_iter().max_by_key(|&(ns, n)| (n, ns)).map(|(ns, _)| ns.to_string()).ok_or_else(|| "No classes found: these are not RDFS schema files.".to_string())
}

impl Library {
    pub fn open(dir: Option<PathBuf>) -> Library {
        let state = dir.as_ref().and_then(|d| fs::read(d.join("state.json")).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        Library { dir, state }
    }

    /// The projects the app kept here itself, before they belonged to workspaces. They are
    /// only read: a workspace takes a copy of the ones it wants.
    pub fn legacy_projects(&self) -> Vec<Project> {
        let mut projects: Vec<Project> = self
            .dir
            .as_ref()
            .and_then(|d| fs::read_dir(d.join("projects")).ok())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| fs::read(e.path().join("project.json")).ok())
            .filter_map(|bytes| serde_json::from_slice::<Project>(&bytes).ok())
            .filter(|p| safe_id(&p.id))
            .collect();
        projects.sort_by_key(|p| p.title.to_lowercase());
        projects
    }

    /// The schema packages there are to read against, bundled ones first: id, title and namespace.
    pub fn schemas(&self) -> Vec<(String, String, String)> {
        let bundled = BUNDLED.iter().map(|b| (b.id.to_string(), b.title.to_string(), b.namespace.to_string()));
        bundled.chain(self.installed().into_iter().filter(|m| m.kind == SCHEMA).map(|m| (m.id, m.title, m.namespace))).collect()
    }

    /// The standard a project is written against: the one it says, else the first whose namespace it builds on.
    pub fn base_of(&self, p: &Project) -> Option<String> {
        let schemas = self.schemas();
        if schemas.iter().any(|(id, ..)| *id == p.base) {
            return Some(p.base.clone());
        }
        let spaces = builds_on(p);
        schemas.into_iter().find(|(_, _, ns)| spaces.contains(ns)).map(|(id, ..)| id)
    }

    /// Whether a project goes with a model that uses these class and property IRIs.
    pub fn goes_with(&self, p: &Project, syms: &[String]) -> bool {
        let spaces: Vec<String> = self.schemas().into_iter().map(|(_, _, ns)| ns).filter(|ns| !ns.is_empty() && syms.iter().any(|s| s.starts_with(ns.as_str()))).collect();
        !spaces.is_empty() && fits(p, &spaces)
    }

    fn installed(&self) -> Vec<Manifest> {
        let Some(dir) = &self.dir else { return Vec::new() };
        let Ok(read) = fs::read_dir(dir) else { return Vec::new() };
        let mut out: Vec<Manifest> =
            read.flatten().filter_map(|e| fs::read(e.path().join("manifest.json")).ok()).filter_map(|bytes| serde_json::from_slice::<Manifest>(&bytes).ok()).filter(|m| safe_id(&m.id)).collect();
        out.sort_by_key(|m| m.title.to_lowercase());
        out
    }

    fn enabled(&self, id: &str) -> bool {
        !self.state.disabled.iter().any(|d| d == id)
    }

    /// Bundled schemas, installed packages, what can still be downloaded, then the `projects` of the workspace.
    pub fn list(&self, projects: &[Project]) -> Vec<Entry> {
        let offer = |id: &str| CATALOG.iter().find(|o| o.id == id);
        let mut out: Vec<Entry> = BUNDLED
            .iter()
            .map(|b| Entry {
                id: b.id.into(),
                title: b.title.into(),
                version: b.version.into(),
                kind: SCHEMA.into(),
                about: "Classes, attributes and enumerations with their descriptions, datatypes and multiplicities. Ships with the app.".into(),
                source: "github.com/entsoe/CGMES-AP".into(),
                licence: "Apache-2.0".into(),
                state: "bundled",
                enabled: self.enabled(b.id),
                downloadable: false,
                namespace: b.namespace.into(),
                files: 0,
                installed: 0,
                commit: String::new(),
                repo: String::new(),
                folder: String::new(),
            })
            .collect();
        let installed = self.installed();
        for m in &installed {
            out.push(Entry {
                id: m.id.clone(),
                title: m.title.clone(),
                version: m.version.clone(),
                kind: m.kind.clone(),
                about: offer(&m.id).map_or("Added from local files.", |o| o.about).into(),
                source: offer(&m.id).map_or(m.source.as_str(), |o| o.home).into(),
                licence: m.licence.clone(),
                state: "installed",
                enabled: self.enabled(&m.id),
                downloadable: offer(&m.id).is_some(),
                namespace: m.namespace.clone(),
                files: m.files,
                installed: m.installed,
                commit: m.commit.clone(),
                repo: offer(&m.id).and_then(|o| o.home.strip_prefix("github.com/")).unwrap_or_default().into(),
                folder: offer(&m.id).map_or("", |o| o.folder.trim_end_matches('/')).into(),
            });
        }
        for o in CATALOG.iter().filter(|o| !installed.iter().any(|m| m.id == o.id)) {
            out.push(Entry {
                id: o.id.into(),
                title: o.title.into(),
                version: o.version.into(),
                kind: o.kind.into(),
                about: o.about.into(),
                source: o.home.into(),
                licence: o.licence.into(),
                state: "available",
                enabled: false,
                downloadable: true,
                namespace: String::new(),
                files: 0,
                installed: 0,
                commit: String::new(),
                repo: String::new(),
                folder: String::new(),
            });
        }
        // The profiles of the studio: schemas too, made here.
        let spaces: Vec<(String, String)> = out.iter().filter(|e| e.kind == SCHEMA && !e.namespace.is_empty()).map(|e| (e.namespace.clone(), e.title.clone())).collect();
        for p in projects {
            let base: Vec<String> = builds_on(p).into_iter().filter_map(|ns| spaces.iter().find(|(space, _)| *space == ns).map(|(_, title)| title.clone())).collect();
            out.push(Entry {
                id: project_package(&p.id),
                title: p.title.clone(),
                version: String::new(),
                kind: PROJECT.into(),
                about: if base.is_empty() { "Stands by itself: used with every schema.".into() } else { format!("Builds on {}: used for models read against it.", base.join(" and ")) },
                source: String::new(),
                licence: String::new(),
                state: "project",
                enabled: p.enabled,
                downloadable: false,
                namespace: p.namespace.clone(),
                files: p.classes.len() + p.attributes.len() + p.overrides.len(),
                installed: 0,
                commit: String::new(),
                repo: String::new(),
                folder: String::new(),
            });
        }
        out
    }

    /// Store a package, replacing an earlier one with the same id. Schema
    /// packages must parse; their namespace is worked out here.
    pub fn install(&mut self, mut manifest: Manifest, files: Vec<(String, Vec<u8>)>) -> Result<(), String> {
        let dir = self.dir.clone().ok_or("No place to store standards.")?;
        if !safe_id(&manifest.id) || BUNDLED.iter().any(|b| b.id == manifest.id) {
            return Err(format!("\"{}\" cannot be used as a package name.", manifest.id));
        }
        let wanted = |name: &str| !matches!(name, "LICENSE.txt" | "NOTICE.txt");
        manifest.files = files.iter().filter(|(name, _)| wanted(name)).count();
        if manifest.files == 0 {
            return Err("No matching files found.".into());
        }
        if manifest.kind == SCHEMA {
            manifest.namespace = main_namespace(&files)?;
        }
        manifest.installed = now();

        let io = |e: io::Error| format!("Could not store the package: {e}");
        fs::create_dir_all(&dir).map_err(io)?;
        let staging = dir.join(format!(".{}.new", manifest.id));
        let _ = fs::remove_dir_all(&staging);
        fs::create_dir_all(&staging).map_err(io)?;
        for (name, data) in &files {
            // Names come from archives: keep the last path component only.
            let name = Path::new(name).file_name().ok_or_else(|| format!("Bad file name {name}"))?;
            fs::write(staging.join(name), data).map_err(io)?;
        }
        fs::write(staging.join("manifest.json"), serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?).map_err(io)?;
        let target = dir.join(&manifest.id);
        let _ = fs::remove_dir_all(&target);
        fs::rename(&staging, &target).map_err(io)?;
        self.set_enabled(&manifest.id, true)
    }

    /// Add RDFS files from disk as a schema package of their own.
    pub fn import(&mut self, paths: &[PathBuf]) -> Result<String, String> {
        let first = paths.first().ok_or("Nothing chosen.")?;
        let loaded = input::load(paths).map_err(|e| e.to_string())?;
        let files: Vec<(String, Vec<u8>)> = loaded
            .iter()
            .map(|s| {
                let name = s.name.rsplit(['/', '\\', '!']).next().unwrap_or(&s.name).to_string();
                (name, s.data.to_vec())
            })
            .collect();
        let title = first.file_stem().map_or_else(|| "Custom schema".to_string(), |s| s.to_string_lossy().into_owned());
        let slug: String = title.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).take(48).collect();
        let id = format!("custom-{}", slug.trim_matches('-'));
        self.install(
            Manifest {
                id: id.clone(),
                title,
                version: "custom".into(),
                kind: SCHEMA.into(),
                source: first.display().to_string(),
                licence: "not stated".into(),
                cgmes_profiles: true,
                ..Default::default()
            },
            files,
        )?;
        Ok(id)
    }

    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        let dir = self.dir.clone().ok_or("No place to store standards.")?;
        if !safe_id(id) || !dir.join(id).join("manifest.json").is_file() {
            return Err(format!("{id} is not installed."));
        }
        fs::remove_dir_all(dir.join(id)).map_err(|e| e.to_string())?;
        self.state.disabled.retain(|d| d != id);
        self.save()
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), String> {
        self.state.disabled.retain(|d| d != id);
        if !enabled {
            self.state.disabled.push(id.to_string());
        }
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        let Some(dir) = &self.dir else { return Ok(()) };
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        fs::write(dir.join("state.json"), serde_json::to_vec_pretty(&self.state).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    /// Installed rule sets with their Turtle files, by name.
    pub fn rule_sets(&self) -> Vec<(Manifest, Vec<(String, String)>)> {
        let Some(dir) = &self.dir else { return Vec::new() };
        self.installed()
            .into_iter()
            .filter(|m| m.kind == RULES)
            .map(|m| {
                let mut files: Vec<(String, String)> = fs::read_dir(dir.join(&m.id))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("ttl")))
                    .filter_map(|e| Some((e.file_name().to_string_lossy().into_owned(), fs::read_to_string(e.path()).ok()?)))
                    .collect();
                files.sort();
                (m, files)
            })
            .collect()
    }

    /// The schema for a model: every enabled package whose namespace the model uses, and
    /// those of `projects` that are switched on and build on one of them.
    pub fn schema_for(&self, syms: &[String], projects: &[Project]) -> Option<Schema> {
        let uses = |ns: &str| !ns.is_empty() && syms.iter().any(|s| s.starts_with(ns));
        self.schema_where(&|id, namespace| self.enabled(id) && uses(namespace), projects)
    }

    /// One schema package by id, whatever namespace the model uses and whether
    /// or not the package is ticked: the user asked for it.
    pub fn schema_of(&self, id: &str, projects: &[Project]) -> Option<Schema> {
        self.schema_where(&|package, _| package == id, projects)
    }

    fn schema_where(&self, wanted: &dyn Fn(&str, &str) -> bool, all: &[Project]) -> Option<Schema> {
        let mut titles = Vec::new();
        let mut ids = Vec::new();
        let mut parts = Vec::new();
        let mut spaces = Vec::new();
        for b in BUNDLED.iter().filter(|b| wanted(b.id, b.namespace)) {
            spaces.push(b.namespace.to_string());
            let zip = schema::bundled_zip(b.version)?;
            parts.push((input::unzip(&format!("{}.zip", b.id), zip).ok()?, true));
            titles.push(b.title.to_string());
            ids.push(b.id.to_string());
        }
        for m in self.installed().iter().filter(|m| m.kind == SCHEMA && wanted(&m.id, &m.namespace)) {
            let Ok(loaded) = input::load(&[self.dir.as_ref()?.join(&m.id)]) else { continue };
            parts.push((loaded, m.cgmes_profiles));
            spaces.push(m.namespace.clone());
            titles.push(m.title.clone());
            ids.push(m.id.clone());
        }
        if parts.is_empty() {
            return None;
        }
        // The user's own profiles come last: they build on the standards. One made for
        // another version of the standard has nothing to hang its definitions on here.
        let projects: Vec<&Project> = all.iter().filter(|p| p.enabled && fits(p, &spaces)).collect();
        for p in &projects {
            parts.push((p.sources(), true));
            titles.push(p.title.clone());
            ids.push(project_package(&p.id));
        }
        // Projects were added last, so their files are the last sheets of the schema.
        let own: usize = projects.iter().map(|p| p.sources().len()).sum();
        let mut schema = Schema::from_parts(titles.join(" + "), ids, parts).ok()?;
        let all = schema.sheets.len().min(64);
        schema.own_sheets = (all - own.min(all)..all).fold(0, |bits, i| bits | 1 << i);
        for p in projects {
            p.tighten(&mut schema);
            // The projects' own profiles take the bits after the standard's, as far as there are any left.
            let mut slots = Vec::new();
            for own in &p.profiles {
                if schema.custom.len() == schema::CUSTOM_MAX || schema.custom.iter().any(|c| c.name == own.name) {
                    continue;
                }
                let bit = 1u16 << (schema::PROFILES.len() + schema.custom.len());
                schema.custom.push(schema::Custom { name: own.name.clone(), uri: own.uri.clone(), keyword: own.keyword.clone(), bit });
                slots.push((own.name.clone(), bit));
            }
            p.place(&mut schema, &slots);
        }
        Some(schema)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTENSION: &str = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#"
        xmlns:cims="http://iec.ch/TC57/1999/rdf-schema-extensions-19990926#" xml:base="http://example.org/ext">
        <rdf:Description rdf:about="#Gadget"><rdfs:label>Gadget</rdfs:label><rdfs:comment>A thing of ours.</rdfs:comment>
            <cims:stereotype rdf:resource="http://iec.ch/TC57/NonStandard/UML#concrete"/>
            <rdfs:subClassOf rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#IdentifiedObject"/>
            <rdf:type rdf:resource="http://www.w3.org/2000/01/rdf-schema#Class"/></rdf:Description>
        <rdf:Description rdf:about="#Gadget.size"><rdfs:label>size</rdfs:label><rdfs:domain rdf:resource="#Gadget"/>
            <cims:dataType rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#Float"/>
            <cims:multiplicity rdf:resource="http://iec.ch/TC57/1999/rdf-schema-extensions-19990926#M:1..1"/>
            <rdf:type rdf:resource="http://www.w3.org/1999/02/22-rdf-syntax-ns#Property"/></rdf:Description>
    </rdf:RDF>"##;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cimlens-standards-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_schema_can_be_picked_against_the_namespace() {
        let library = Library::open(None);
        let model = vec!["http://iec.ch/TC57/CIM100#ACLineSegment".to_string()];
        assert_eq!(library.schema_for(&model, &[]).unwrap().packages, ["cgmes-3.0"]);
        assert_eq!(library.schema_of("cgmes-2.4.15", &[]).unwrap().packages, ["cgmes-2.4.15"]);
        assert!(library.schema_of("no-such-schema", &[]).is_none());
    }

    #[test]
    fn the_schema_knows_its_profiles() {
        let lib = Library::open(None);
        let sc = lib.schema_of("cgmes-3.0", &[]).unwrap();
        let names: Vec<&str> = sc.sheets.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["DL", "DY", "EQ", "EQBD", "GL", "MD", "OP", "SC", "SV", "SSH", "TP"]);
        let op = sc.sheets.iter().find(|s| s.name == "OP").unwrap();
        assert_eq!((op.title.as_str(), op.uri.as_str(), op.version.as_str()), ("Operation", "http://iec.ch/TC57/ns/CIM/Operation-EU/3.0", "3.0.0"));
        assert!(op.doc.contains("operation profile"));
        // What the operation profile adds is told apart from the equipment core, though both travel in EQ files.
        let accumulator = sc.class("http://iec.ch/TC57/CIM100#Accumulator").unwrap();
        assert_eq!(sc.sheet_names(sc.classes[accumulator as usize].sheets), ["OP"]);
        assert_eq!(sc.names(sc.classes[accumulator as usize].profiles), ["EQ"]);
        // A value is held to the type of its attribute.
        let fault = |name: &str, value: &str| sc.value_fault(&format!("http://iec.ch/TC57/CIM100#{name}"), value).is_some();
        assert!(fault("Switch.normalOpen", "maybe") && !fault("Switch.normalOpen", "true"));
        assert!(fault("ACLineSegment.r", "low") && !fault("ACLineSegment.r", "0.42"));
        assert!(fault("Terminal.phases", "http://iec.ch/TC57/CIM100#PhaseCode.XYZ") && !fault("Terminal.phases", "http://iec.ch/TC57/CIM100#PhaseCode.ABC"));
        assert!(!fault("IdentifiedObject.name", "anything") && !fault("Unknown.thing", "anything"));
        let open = &sc.props[sc.prop("http://iec.ch/TC57/CIM100#Switch.normalOpen").unwrap() as usize];
        assert_eq!(sc.choices(open).iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["true", "false"]);
        // The older version has no headers: its files go by the profile their name tells.
        let old = lib.schema_of("cgmes-2.4.15", &[]).unwrap();
        let mut names: Vec<&str> = old.sheets.iter().map(|s| s.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["DL", "DY", "EQ", "EQBD", "GL", "MD", "SSH", "SV", "TP", "TPBD"]);
    }

    #[test]
    fn bundled_only() {
        let lib = Library::open(None);
        let list = lib.list(&[]);
        assert_eq!(list.iter().filter(|e| e.state == "bundled").count(), 2);
        assert_eq!(list.iter().filter(|e| e.state == "available").count(), CATALOG.len());
        let cim16 = vec!["http://iec.ch/TC57/2013/CIM-schema-cim16#Breaker".to_string()];
        assert_eq!(lib.schema_for(&cim16, &[]).unwrap().version, "CGMES 2.4.15");
        assert!(lib.schema_for(&["http://example.org/x#Y".to_string()], &[]).is_none());
    }

    #[test]
    fn install_merge_disable_remove() {
        let dir = scratch("install");
        let mut lib = Library::open(Some(dir.clone()));
        let manifest = Manifest { id: "ext".into(), title: "Our extension".into(), kind: SCHEMA.into(), ..Default::default() };
        lib.install(manifest, vec![("ext.rdf".into(), EXTENSION.as_bytes().to_vec()), ("LICENSE.txt".into(), b"x".to_vec())]).unwrap();

        // A fresh library reads the package back from disk.
        let mut lib = Library::open(Some(dir.clone()));
        let entry = lib.list(&[]).into_iter().find(|e| e.id == "ext").unwrap();
        assert_eq!((entry.state, entry.enabled, entry.files, entry.namespace.as_str()), ("installed", true, 1, "http://example.org/ext#"));

        let syms = vec!["http://iec.ch/TC57/2013/CIM-schema-cim16#Breaker".to_string(), "http://example.org/ext#Gadget".to_string()];
        let merged = lib.schema_for(&syms, &[]).unwrap();
        assert_eq!(merged.version, "CGMES 2.4.15 + Our extension");
        let gadget = merged.class("http://example.org/ext#Gadget").unwrap();
        // The extension class hangs below a class of the base schema.
        assert_eq!(merged.lineage(gadget).len(), 2);
        assert!(merged.prop("http://example.org/ext#Gadget.size").is_some());

        lib.set_enabled("ext", false).unwrap();
        assert!(Library::open(Some(dir.clone())).schema_for(&syms, &[]).unwrap().class("http://example.org/ext#Gadget").is_none());
        lib.remove("ext").unwrap();
        assert!(lib.list(&[]).iter().all(|e| e.id != "ext"));
        assert!(lib.install(Manifest { id: "../x".into(), kind: RULES.into(), ..Default::default() }, vec![("a.ttl".into(), vec![1])]).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn projects_are_merged_and_undone() {
        use crate::project::{Op, PAttr, PClass, Projects};
        let lib = Library::open(None);
        let mut own = Projects::default();
        let id = own.create("Our extension!", "http://example.org/ext#", "ext", "cgmes-3.0").unwrap();
        assert_eq!(id, "our-extension");
        assert_eq!(own.create("Our extension", "http://example.org/ext2#", "ext2", "").unwrap(), "our-extension-2");
        assert!(own.create("x", "no namespace", "x", "").is_err());
        own.remove("our-extension-2").unwrap();

        let put = |name: &str| Op::PutClass { class: PClass { name: name.into(), kind: "class".into(), parent: "http://iec.ch/TC57/CIM100#IdentifiedObject".into(), ..Default::default() }, was: None };
        assert!(own.edit(&id, |p| p.apply(put("Gadget"))).unwrap());
        own.edit(&id, |p| p.apply(Op::PutAttr { attr: PAttr { class: "http://example.org/ext#Gadget".into(), name: "size".into(), mult: "1..1".into(), ..Default::default() }, was: None })).unwrap();
        assert!(own.edit(&id, |p| p.apply(put("Gadget"))).is_err());
        assert_eq!(own.steps(&id).changes, 2);

        let model = vec!["http://iec.ch/TC57/CIM100#ACLineSegment".to_string()];
        let schema = lib.schema_for(&model, own.list()).unwrap();
        assert_eq!((schema.version.as_str(), schema.packages.as_slice()), ("CGMES 3.0 + Our extension!", ["cgmes-3.0".to_string(), "project-our-extension".to_string()].as_slice()));
        assert!(schema.prop("http://example.org/ext#Gadget.size").is_some());
        // Only the projects handed in are part of the schema.
        assert!(lib.schema_for(&model, &[]).unwrap().class("http://example.org/ext#Gadget").is_none());
        // Asked for by name, a standard still comes with the projects.
        assert!(lib.schema_of("cgmes-3.0", own.list()).unwrap().class("http://example.org/ext#Gadget").is_some());
        // A project goes with the standard it builds on, not with another version of it.
        let cim16 = vec!["http://iec.ch/TC57/2013/CIM-schema-cim16#Breaker".to_string()];
        assert_eq!(lib.schema_for(&cim16, own.list()).unwrap().packages, ["cgmes-2.4.15"]);
        assert!(lib.goes_with(own.get(&id).unwrap(), &model) && !lib.goes_with(own.get(&id).unwrap(), &cim16));
        let entry = lib.list(own.list()).into_iter().find(|e| e.kind == PROJECT).unwrap();
        assert_eq!((entry.id.as_str(), entry.files, entry.about.as_str()), ("project-our-extension", 2, "Builds on CGMES 3.0: used for models read against it."));

        assert!(own.step(&id, true).unwrap());
        assert!(lib.schema_for(&model, own.list()).unwrap().prop("http://example.org/ext#Gadget.size").is_none());
        own.step(&id, false).unwrap();
        assert_eq!(own.get(&id).unwrap().attributes.len(), 1);
        let steps = own.steps(&id);
        assert!(steps.can_undo && !steps.can_redo);
        assert!(!own.step(&id, false).unwrap(), "nothing left to make again");

        // An attribute given to a class of the other version is offered on that version's objects, down the hierarchy.
        let on16 = PAttr {
            class: "http://iec.ch/TC57/2013/CIM-schema-cim16#IdentifiedObject".into(),
            name: "foobar".into(),
            datatype: "http://iec.ch/TC57/2013/CIM-schema-cim16#String".into(),
            mult: "0..1".into(),
            profile: "EQ".into(),
            ..Default::default()
        };
        own.edit(&id, |p| p.apply(Op::PutAttr { attr: on16, was: None })).unwrap();
        let sc = lib.schema_for(&cim16, own.list()).unwrap();
        let foobar = sc.prop("http://example.org/ext#IdentifiedObject.foobar").unwrap();
        let transformer = sc.class("http://iec.ch/TC57/2013/CIM-schema-cim16#PowerTransformer").unwrap();
        assert!(sc.lineage(transformer).iter().any(|&c| sc.classes[c as usize].props.contains(&foobar)));
        assert_eq!(schema::profile_names(sc.props[foobar as usize].profiles), ["EQ"]);
        // Each version has no place for what was made for the other.
        assert_eq!(own.get(&id).unwrap().misplaced(&sc), ["http://example.org/ext#Gadget"]);
        assert_eq!(own.get(&id).unwrap().misplaced(&lib.schema_for(&model, own.list()).unwrap()), ["http://example.org/ext#IdentifiedObject.foobar"]);
        // The standard it says it is written against is the one it is shown with.
        assert_eq!(lib.base_of(own.get(&id).unwrap()).as_deref(), Some("cgmes-3.0"));

        own.enable(&id, false).unwrap();
        assert!(lib.schema_for(&model, own.list()).unwrap().class("http://example.org/ext#Gadget").is_none());

        let exported = serde_json::to_vec(own.get(&id).unwrap()).unwrap();
        own.remove(&id).unwrap();
        assert_eq!(own.import(&exported).unwrap(), id);
        assert!(own.get(&id).unwrap().enabled);
        assert_eq!(own.steps(&id).changes, 0);
    }

    #[test]
    fn projects_kept_by_the_app_before_workspaces_are_read_and_left_alone() {
        use crate::project::Project;
        let dir = scratch("legacy");
        let folder = dir.join("projects").join("old");
        fs::create_dir_all(&folder).unwrap();
        let mut old = Project::new("old", "Old one", "http://example.org/old#", "old").unwrap();
        old.overrides.push(crate::project::POverride { iri: "http://iec.ch/TC57/CIM100#ACLineSegment.r".into(), mult: "1..1".into() });
        let bytes = serde_json::to_vec_pretty(&old).unwrap();
        fs::write(folder.join("project.json"), &bytes).unwrap();
        let lib = Library::open(Some(dir.clone()));
        let found = lib.legacy_projects();
        assert_eq!(found.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["Old one"]);
        // It says no standard; the one it tightens is taken for it.
        assert_eq!((found[0].base.as_str(), lib.base_of(&found[0]).as_deref()), ("", Some("cgmes-3.0")));
        // No schema has it unless it is handed in.
        assert!(lib.schema_of("cgmes-3.0", &[]).unwrap().packages.iter().all(|p| !p.starts_with("project-")));
        assert_eq!(fs::read(folder.join("project.json")).unwrap(), bytes);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_project_brings_profiles_of_its_own() {
        use crate::project::{Op, PAttr, PProfile, Projects};
        const CIM: &str = "http://iec.ch/TC57/CIM100#";
        const URI: &str = "http://example.org/cim/Asset/1.0";
        let lib = Library::open(None);
        let mut own = Projects::default();
        let id = own.create("Assets", "http://example.org/ext#", "ext", "cgmes-3.0").unwrap();
        let profile = |name: &str| PProfile { name: name.into(), uri: URI.into(), keyword: "asset".into(), ..Default::default() };
        // A name of the standard is taken, and so is one that reads as one.
        assert!(own.edit(&id, |p| p.apply(Op::PutProfile { profile: profile("EQ"), was: None })).is_err());
        assert!(own.edit(&id, |p| p.apply(Op::PutProfile { profile: profile("as"), was: None })).is_err());
        own.edit(&id, |p| p.apply(Op::PutProfile { profile: profile("AS"), was: None })).unwrap();
        let owner = PAttr { class: format!("{CIM}PowerTransformer"), name: "owner".into(), datatype: format!("{CIM}String"), mult: "1..1".into(), profile: "AS".into(), ..Default::default() };
        own.edit(&id, |p| p.apply(Op::PutAttr { attr: owner, was: None })).unwrap();
        // A profile with something in it stays; renamed, it takes what is in it along.
        assert!(own.edit(&id, |p| p.apply(Op::DropProfile { name: "AS".into() })).is_err());
        own.edit(&id, |p| p.apply(Op::PutProfile { profile: profile("ASSET"), was: Some("AS".into()) })).unwrap();
        assert_eq!(own.get(&id).unwrap().attributes[0].profile, "ASSET");

        let head = |profile: &str| {
            format!("<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:cim=\"{CIM}\" xmlns:md=\"http://iec.ch/TC57/61970-552/ModelDescription/1#\" xmlns:ext=\"http://example.org/ext#\">\n<md:FullModel rdf:about=\"urn:uuid:{profile}\"><md:Model.profile>{profile}</md:Model.profile></md:FullModel>\n")
        };
        let eq = format!("{}<cim:PowerTransformer rdf:ID=\"_t1\"><cim:IdentifiedObject.name>T1</cim:IdentifiedObject.name></cim:PowerTransformer>\n<cim:PowerTransformer rdf:ID=\"_t2\"><cim:IdentifiedObject.name>T2</cim:IdentifiedObject.name></cim:PowerTransformer>\n</rdf:RDF>", head("http://iec.ch/TC57/ns/CIM/CoreEquipment-EU/3.0"));
        // One file says its profile in the header, the other only by its name.
        let by_header = format!("{}<cim:PowerTransformer rdf:about=\"#_t1\"><ext:PowerTransformer.owner>Us</ext:PowerTransformer.owner></cim:PowerTransformer>\n</rdf:RDF>", head(URI));
        let by_name = "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:cim=\"http://iec.ch/TC57/CIM100#\">\n<cim:PowerTransformer rdf:about=\"#_t2\"/>\n</rdf:RDF>";
        let store = crate::fixtures::store(&[("m_EQ.xml", &eq), ("m_one.xml", &by_header), ("m_ASSET_two.xml", by_name)]);
        let schema = lib.schema_for(&store.syms, own.list()).unwrap();
        assert_eq!(schema.custom.iter().map(|c| (c.name.as_str(), c.bit)).collect::<Vec<_>>(), [("ASSET", 1 << 10)]);
        let owner = &schema.props[schema.prop("http://example.org/ext#PowerTransformer.owner").unwrap() as usize];
        assert_eq!((schema.names(owner.profiles), owner.mult_in(1 << 10)), (vec!["ASSET".to_string()], "1..1"));

        let mut session = crate::view::Session::with_schema(store, Some(schema));
        let files: Vec<(String, usize)> = session.profiles().into_iter().map(|p| (p.name, p.files)).collect();
        assert_eq!(files, [("EQ".to_string(), 1), ("ASSET".to_string(), 2)]);
        // Required in the project's profile, the attribute is missed where a file of that profile leaves it out, and nowhere else.
        let about = session.findings_about(&["http://example.org/ext#PowerTransformer.owner".to_string()]);
        assert_eq!(about.iter().map(|a| (a.level, a.count)).collect::<Vec<_>>(), [("error", 1)]);
        let t2 = session.store.lookup(b"t2").unwrap();
        let missing = session.object(t2).unwrap().missing;
        let m = missing.iter().find(|m| m.name == "PowerTransformer.owner").unwrap();
        assert_eq!((m.required, m.profiles.clone()), (true, vec!["ASSET".to_string()]));

        // Without the project the files are of no known profile again.
        own.enable(&id, false).unwrap();
        session.set_schema(lib.schema_for(&session.store.syms, own.list()));
        assert_eq!(session.profiles().into_iter().map(|p| p.name).collect::<Vec<_>>(), ["EQ", "other"]);
    }

    #[test]
    fn classes_are_told_apart_by_where_they_come_from() {
        use crate::project::{Op, PClass, Projects};
        const CIM: &str = "http://iec.ch/TC57/CIM100#";
        let lib = Library::open(None);
        let mut own = Projects::default();
        let id = own.create("Colours", "http://example.org/ext#", "ext", "cgmes-3.0").unwrap();
        let colour =
            PClass { iri: "http://example.org/ext#Colour".into(), name: "Colour".into(), kind: "class".into(), parent: format!("{CIM}IdentifiedObject"), profile: "EQ".into(), ..Default::default() };
        own.edit(&id, |p| p.apply(Op::PutClass { class: colour, was: None })).unwrap();
        let doc = format!("<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:cim=\"{CIM}\" xmlns:ext=\"http://example.org/ext#\">\n<cim:Breaker rdf:ID=\"_b\"/>\n<ext:Colour rdf:ID=\"_c\"/>\n<ext:Gadget rdf:ID=\"_g\"/>\n</rdf:RDF>");
        let store = crate::fixtures::store(&[("m_EQ.xml", &doc)]);
        let schema = lib.schema_for(&store.syms, own.list()).unwrap();
        let mut session = crate::view::Session::with_schema(store, Some(schema));
        assert_eq!((session.mark(&format!("{CIM}Breaker")), session.mark("http://example.org/ext#Colour"), session.mark("http://example.org/ext#Gadget")), (None, Some("own"), Some("unknown")));
        let rows = session.rows(crate::view::ViewId::Classes, 0, 10).rows;
        assert_eq!(rows.iter().map(|r| (r.label.as_str(), r.mark)).collect::<Vec<_>>(), [("Breaker", None), ("Colour", Some("own")), ("Gadget", Some("unknown"))]);
        // A class the schema does not have is found by its name too: it has a table to go to.
        session.search(crate::view::ViewId::Quick, "gadg", None, None, None);
        let found = session.rows(crate::view::ViewId::Quick, 0, 5).rows;
        assert!(
            found.iter().any(|r| (r.label.as_str(), r.tag.as_str(), r.path.as_str(), r.mark, r.def.is_none() && r.res.is_none()) == ("Gadget", "class", "1 object", Some("unknown"), true)),
            "{:?}",
            found.iter().map(|r| &r.label).collect::<Vec<_>>()
        );
    }

    #[test]
    fn rejects_files_that_are_no_schema() {
        let dir = scratch("reject");
        let mut lib = Library::open(Some(dir.clone()));
        let manifest = Manifest { id: "bad".into(), kind: SCHEMA.into(), ..Default::default() };
        let doc = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"></rdf:RDF>"##;
        assert!(lib.install(manifest, vec![("a.rdf".into(), doc.as_bytes().to_vec())]).is_err());
        assert!(lib.list(&[]).iter().all(|e| e.id != "bad"));
        let _ = fs::remove_dir_all(dir);
    }
}
