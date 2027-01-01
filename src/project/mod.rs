//! A profile of the user's own: classes, enumerations, attributes and
//! associations added to a standard, and multiplicities of the standard made
//! stricter.
//!
//! A project is one small JSON document. It joins the schema as RDFS: the
//! project writes the same kind of file the standard bodies publish, and the
//! schema layer reads it after theirs. What the app shows is therefore what
//! another tool reading the exported files will see. Multiplicities the
//! project sets on attributes of the standard are laid over the result.

mod infer;
mod rdfs;
mod shacl;

pub use infer::{infer, undefined, Undefined};

use crate::input::{Buf, Source};
use crate::parse::{EXT, NONE, REF, SYM_MASK};
use crate::schema::{self, ClassKind, Schema};
use crate::store::Store;
use crate::validate::{self, Problems, Rule};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const CLASS: &str = "class";

pub const ABSTRACT: &str = "abstract";

pub const ENUMERATION: &str = "enumeration";

pub const MULTIPLICITIES: [&str; 4] = ["0..1", "1..1", "0..n", "1..n"];

const UML: &str = "http://iec.ch/TC57/NonStandard/UML#";

const CIMS: &str = "http://iec.ch/TC57/1999/rdf-schema-extensions-19990926#";

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct PValue {
    pub name: String,
    pub doc: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct PClass {
    pub iri: String,
    pub name: String,
    pub doc: String,
    /// `CLASS`, `ABSTRACT` or `ENUMERATION`.
    pub kind: String,
    /// IRI of the class it inherits from; empty for none.
    pub parent: String,
    pub package: String,
    /// The profile whose files carry it: "EQ", "SSH" ...
    pub profile: String,
    /// Enumerations: the values.
    pub values: Vec<PValue>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct PAttr {
    pub iri: String,
    /// IRI of the class it is defined on: one of the standard or of the project.
    pub class: String,
    /// Without the class: "assetOwner".
    pub name: String,
    pub doc: String,
    /// IRI of the datatype or enumeration; for an association, of the class pointed to.
    pub datatype: String,
    pub assoc: bool,
    pub mult: String,
    pub profile: String,
}

/// A multiplicity the project sets on an attribute of the standard.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct POverride {
    pub iri: String,
    pub mult: String,
}

/// A profile of the project's own, beside those of the standard: a kind of file of its own.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct PProfile {
    /// Short, as the standard's are: "AS".
    pub name: String,
    /// What files of the profile say in their header, as `md:Model.profile`.
    pub uri: String,
    /// A word in a file's name that tells the profile where there is no header; may be empty.
    pub keyword: String,
    pub doc: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Project {
    pub id: String,
    pub title: String,
    /// Where new definitions go, with the trailing `#`.
    pub namespace: String,
    pub prefix: String,
    /// Whether it is part of the schema models are read against.
    pub enabled: bool,
    /// The standard it is written against, by the id of its package: what the studio shows it
    /// with while no model is loaded. Empty in a project from before it was noted.
    pub base: String,
    pub profiles: Vec<PProfile>,
    pub classes: Vec<PClass>,
    pub attributes: Vec<PAttr>,
    pub overrides: Vec<POverride>,
}

/// One change to a project.
#[derive(Deserialize, Clone, Debug)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Add a class or enumeration, or replace the one at `was`.
    PutClass {
        class: PClass,
        was: Option<String>,
    },
    /// Add an attribute or association, or replace the one at `was`.
    PutAttr {
        attr: PAttr,
        was: Option<String>,
    },
    /// Take out a class (with its attributes) or an attribute.
    Drop {
        iri: String,
    },
    /// Set the multiplicity of an attribute of the standard; `None` gives it back to the standard.
    Override {
        iri: String,
        mult: Option<String>,
    },
    Rename {
        title: String,
        namespace: String,
        prefix: String,
    },
    /// Add a profile, or replace the one called `was`; what was in it stays in it.
    PutProfile {
        profile: PProfile,
        was: Option<String>,
    },
    /// Take out a profile nothing is in.
    DropProfile {
        name: String,
    },
}

fn local(iri: &str) -> &str {
    iri.rsplit('#').next().unwrap_or(iri)
}

/// Ids become file and folder names.
pub(crate) fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_')) && !id.starts_with('.')
}

/// Where a project stands in its history.
#[derive(Serialize, Clone, Copy, Debug, Default)]
pub struct Steps {
    pub changes: usize,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// The projects of one workspace, by the order they were added in, and the states each went
/// through since the workspace was opened, for undo. Nothing here touches a disk: the projects
/// are kept with the workspace they belong to.
#[derive(Default, Clone)]
pub struct Projects {
    list: Vec<Project>,
    /// Per project the states it went through: the first `at` steps are in effect.
    history: HashMap<String, (Vec<Project>, usize)>,
}

impl Projects {
    pub fn new(list: Vec<Project>) -> Projects {
        Projects { list: list.into_iter().filter(|p| safe_id(&p.id)).collect(), history: HashMap::new() }
    }

    pub fn list(&self) -> &[Project] {
        &self.list
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&Project> {
        self.list.iter().find(|p| p.id == id)
    }

    fn at(&self, id: &str) -> Result<usize, String> {
        self.list.iter().position(|p| p.id == id).ok_or_else(|| format!("There is no project {id}."))
    }

    /// Start a project against the standard `base`. Its id is made from the title.
    pub fn create(&mut self, title: &str, namespace: &str, prefix: &str, base: &str) -> Result<String, String> {
        let slug: String = title.trim().chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).take(40).collect();
        let slug = slug.trim_matches('-').to_string();
        let stem = if slug.is_empty() { "profile".to_string() } else { slug };
        let id = (1..).map(|n| if n == 1 { stem.clone() } else { format!("{stem}-{n}") }).find(|id| self.get(id).is_none()).unwrap();
        let mut project = Project::new(&id, title, namespace, prefix)?;
        project.base = base.to_string();
        self.list.push(project);
        Ok(id)
    }

    /// Take a project in as it is: from a file an export wrote, or from another place that kept one.
    /// One with the same id is replaced.
    pub fn adopt(&mut self, mut project: Project) -> Result<String, String> {
        if !safe_id(&project.id) {
            return Err("The project file names no usable id.".into());
        }
        project.enabled = true;
        // Checks the whole of it.
        let (title, namespace, prefix) = (project.title.clone(), project.namespace.clone(), project.prefix.clone());
        project.apply(Op::Rename { title, namespace, prefix })?;
        let id = project.id.clone();
        self.list.retain(|p| p.id != id);
        self.history.remove(&id);
        self.list.push(project);
        Ok(id)
    }

    /// Take a project in from a file an export wrote.
    pub fn import(&mut self, json: &[u8]) -> Result<String, String> {
        self.adopt(serde_json::from_slice(json).map_err(|e| format!("This is not a project file: {e}"))?)
    }

    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        let at = self.at(id)?;
        self.list.remove(at);
        self.history.remove(id);
        Ok(())
    }

    /// Change a project; the change can be taken back with `step`. Whether anything changed.
    pub fn edit(&mut self, id: &str, change: impl FnOnce(&mut Project) -> Result<(), String>) -> Result<bool, String> {
        let at = self.at(id)?;
        let before = self.list[at].clone();
        let mut next = before.clone();
        change(&mut next)?;
        if next == before {
            return Ok(false);
        }
        let (states, depth) = self.history.entry(id.to_string()).or_insert_with(|| (vec![before], 0));
        states.truncate(*depth + 1);
        states.push(next.clone());
        *depth += 1;
        self.list[at] = next;
        Ok(true)
    }

    /// One step back or forward in a project's history. Whether there was one to take.
    pub fn step(&mut self, id: &str, back: bool) -> Result<bool, String> {
        let at = self.at(id)?;
        let Some((states, depth)) = self.history.get_mut(id) else { return Ok(false) };
        let to = if back { depth.checked_sub(1) } else { Some(*depth + 1).filter(|&d| d < states.len()) };
        let Some(to) = to else { return Ok(false) };
        // Switching a project on or off, and the standard it is shown with, are no steps of its history.
        let state = Project { enabled: self.list[at].enabled, base: self.list[at].base.clone(), ..states[to].clone() };
        *depth = to;
        self.list[at] = state;
        Ok(true)
    }

    pub fn steps(&self, id: &str) -> Steps {
        self.history.get(id).map_or(Steps::default(), |(states, depth)| Steps { changes: *depth, can_undo: *depth > 0, can_redo: depth + 1 < states.len() })
    }

    pub fn enable(&mut self, id: &str, enabled: bool) -> Result<(), String> {
        let at = self.at(id)?;
        self.list[at].enabled = enabled;
        Ok(())
    }

    /// Note the standard a project is written against where it does not say.
    pub fn set_base(&mut self, id: &str, base: &str) {
        if let Some(p) = self.list.iter_mut().find(|p| p.id == id) {
            p.base = base.to_string();
        }
    }
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn valid_namespace(ns: &str) -> bool {
    ns.ends_with('#') && ns.contains("://") && ns.len() > 8 && !ns.chars().any(|c| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
}

impl Project {
    pub fn new(id: &str, title: &str, namespace: &str, prefix: &str) -> Result<Project, String> {
        let p = Project { id: id.into(), title: title.trim().into(), namespace: namespace.trim().into(), prefix: prefix.trim().into(), enabled: true, ..Default::default() };
        p.check()?;
        Ok(p)
    }

    /// Every IRI the project defines or sets a multiplicity for.
    pub fn iris(&self) -> Vec<String> {
        self.classes.iter().map(|c| c.iri.clone()).chain(self.attributes.iter().map(|a| a.iri.clone())).chain(self.overrides.iter().map(|o| o.iri.clone())).collect()
    }

    /// The definitions a schema has no place for: an attribute on a class it does not
    /// have, a class inheriting from one, a multiplicity for an attribute it does not
    /// know. They are what was made for another version of the standard.
    pub fn misplaced(&self, schema: &Schema) -> Vec<String> {
        let known = |class: &str| schema.class(class).is_some() || self.class(class).is_some();
        let classes = self.classes.iter().filter(|c| !c.parent.is_empty() && !known(&c.parent)).map(|c| c.iri.clone());
        let attributes = self.attributes.iter().filter(|a| !known(&a.class)).map(|a| a.iri.clone());
        let overrides = self.overrides.iter().filter(|o| schema.prop(&o.iri).is_none()).map(|o| o.iri.clone());
        classes.chain(attributes).chain(overrides).collect()
    }

    pub fn class(&self, iri: &str) -> Option<&PClass> {
        self.classes.iter().find(|c| c.iri == iri)
    }

    pub fn attr(&self, iri: &str) -> Option<&PAttr> {
        self.attributes.iter().find(|a| a.iri == iri)
    }

    /// The IRI a new attribute of `class` gets.
    pub fn attr_iri(&self, class: &str, name: &str) -> String {
        format!("{}{}.{}", self.namespace, local(class), name)
    }

    fn check(&self) -> Result<(), String> {
        if self.title.is_empty() {
            return Err("The project needs a name.".into());
        }
        if !valid_namespace(&self.namespace) {
            return Err("The namespace must be an address ending in #, for example http://example.org/cim/ext#".into());
        }
        if !valid_name(&self.prefix) {
            return Err("The prefix must be a short name of letters and digits, for example ext.".into());
        }
        if self.profiles.len() > schema::CUSTOM_MAX {
            return Err(format!("A project can have {} profiles of its own.", schema::CUSTOM_MAX));
        }
        for (i, p) in self.profiles.iter().enumerate() {
            let short = (2..=8).contains(&p.name.len()) && p.name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) && p.name.starts_with(|c: char| c.is_ascii_uppercase());
            if !short {
                return Err(format!("\"{}\" cannot be used as a profile name: two to eight capital letters and digits, such as AS.", p.name));
            }
            if schema::PROFILES.contains(&p.name.as_str()) || schema::profile_bits(&format!("_{}_", p.name)) != 0 {
                return Err(format!("{} is a profile of the standard.", p.name));
            }
            if p.uri.len() < 4 || p.uri.chars().any(|c| c.is_whitespace() || matches!(c, '<' | '>' | '"')) {
                return Err(format!("{} needs the address its files name as their profile, for example http://example.org/cim/Asset/1.0", p.name));
            }
            if !p.keyword.is_empty() && !p.keyword.chars().all(|c| c.is_ascii_alphanumeric()) {
                return Err(format!("{}: the word in file names can only have letters and digits.", p.name));
            }
            if self.profiles[..i].iter().any(|q| q.name == p.name || q.uri == p.uri) {
                return Err(format!("{} is defined twice, by name or by address.", p.name));
            }
        }
        let mut seen = HashSet::new();
        for c in &self.classes {
            if !valid_name(&c.name) {
                return Err(format!("\"{}\" cannot be used as a class name: letters, digits and _ only, starting with a letter.", c.name));
            }
            if ![CLASS, ABSTRACT, ENUMERATION].contains(&c.kind.as_str()) {
                return Err(format!("{}: unknown kind {}", c.name, c.kind));
            }
            if c.parent == c.iri {
                return Err(format!("{} cannot inherit from itself.", c.name));
            }
            if !seen.insert(c.iri.as_str()) {
                return Err(format!("{} is defined twice.", c.name));
            }
            let mut values = HashSet::new();
            for v in &c.values {
                if !valid_name(&v.name) {
                    return Err(format!("\"{}\" cannot be used as a value of {}.", v.name, c.name));
                }
                if !values.insert(v.name.as_str()) {
                    return Err(format!("{} lists the value {} twice.", c.name, v.name));
                }
            }
        }
        for a in &self.attributes {
            if !valid_name(&a.name) {
                return Err(format!("\"{}\" cannot be used as an attribute name: letters, digits and _ only, starting with a letter.", a.name));
            }
            if a.class.is_empty() {
                return Err(format!("{} has no class.", a.name));
            }
            if !MULTIPLICITIES.contains(&a.mult.as_str()) {
                return Err(format!("{}: {} is not a multiplicity.", a.name, a.mult));
            }
            if a.assoc && a.datatype.is_empty() {
                return Err(format!("{}: an association needs a class to point to.", a.name));
            }
            if !seen.insert(a.iri.as_str()) {
                return Err(format!("{}.{} is defined twice.", local(&a.class), a.name));
            }
        }
        for o in &self.overrides {
            if !MULTIPLICITIES.contains(&o.mult.as_str()) {
                return Err(format!("{} is not a multiplicity.", o.mult));
            }
        }
        Ok(())
    }

    /// Apply one change; the project is left as it was when the change does not hold up.
    pub fn apply(&mut self, op: Op) -> Result<(), String> {
        let mut next = self.clone();
        match op {
            Op::PutClass { mut class, was } => {
                class.name = class.name.trim().to_string();
                if class.iri.is_empty() {
                    class.iri = format!("{}{}", next.namespace, class.name);
                }
                if class.package.trim().is_empty() {
                    class.package = next.title.clone();
                }
                class.profile = next.profile_or_default(&class.profile);
                if class.kind != ENUMERATION {
                    class.values.clear();
                }
                match was.and_then(|w| next.classes.iter().position(|c| c.iri == w)) {
                    Some(at) => {
                        let old = std::mem::replace(&mut next.classes[at], class.clone()).iri;
                        // What pointed at the class goes on pointing at it under its new name.
                        if old != class.iri {
                            for a in &mut next.attributes {
                                if a.class == old {
                                    a.class = class.iri.clone();
                                    a.iri = format!("{}.{}", class.iri, a.name);
                                }
                                if a.datatype == old {
                                    a.datatype = class.iri.clone();
                                }
                            }
                            for c in &mut next.classes {
                                if c.parent == old {
                                    c.parent = class.iri.clone();
                                }
                            }
                        }
                    }
                    None => next.classes.push(class),
                }
            }
            Op::PutAttr { mut attr, was } => {
                attr.name = attr.name.trim().to_string();
                if attr.iri.is_empty() {
                    attr.iri = next.attr_iri(&attr.class, &attr.name);
                }
                attr.profile = next.profile_or_default(&attr.profile);
                match was.and_then(|w| next.attributes.iter().position(|a| a.iri == w)) {
                    Some(at) => next.attributes[at] = attr,
                    None => next.attributes.push(attr),
                }
            }
            Op::Drop { iri } => {
                let before = next.classes.len() + next.attributes.len();
                next.classes.retain(|c| c.iri != iri);
                next.attributes.retain(|a| a.iri != iri && a.class != iri);
                if next.classes.len() + next.attributes.len() == before {
                    return Err(format!("{} is not part of the project.", local(&iri)));
                }
            }
            Op::PutProfile { mut profile, was } => {
                profile.name = profile.name.trim().to_string();
                profile.uri = profile.uri.trim().to_string();
                profile.keyword = profile.keyword.trim().to_string();
                match was.and_then(|w| next.profiles.iter().position(|p| p.name == w)) {
                    Some(at) => {
                        let old = std::mem::replace(&mut next.profiles[at], profile.clone()).name;
                        // What was in the profile stays in it under its new name.
                        next.classes.iter_mut().filter(|c| c.profile == old).for_each(|c| c.profile = profile.name.clone());
                        next.attributes.iter_mut().filter(|a| a.profile == old).for_each(|a| a.profile = profile.name.clone());
                    }
                    None => next.profiles.push(profile),
                }
            }
            Op::DropProfile { name } => {
                let inside = next.classes.iter().filter(|c| c.profile == name).count() + next.attributes.iter().filter(|a| a.profile == name).count();
                if inside > 0 {
                    return Err(format!("{name} still has {inside} {} in it. Move them to another profile first.", if inside == 1 { "definition" } else { "definitions" }));
                }
                let before = next.profiles.len();
                next.profiles.retain(|p| p.name != name);
                if next.profiles.len() == before {
                    return Err(format!("{name} is not a profile of the project."));
                }
            }
            Op::Override { iri, mult } => {
                next.overrides.retain(|o| o.iri != iri);
                if let Some(mult) = mult {
                    next.overrides.push(POverride { iri, mult });
                }
            }
            Op::Rename { title, namespace, prefix } => {
                next.title = title.trim().to_string();
                next.namespace = namespace.trim().to_string();
                next.prefix = prefix.trim().to_string();
            }
        }
        next.check()?;
        *self = next;
        Ok(())
    }

    /// A profile name as it is kept: one of the standard or of the project, EQ for anything else.
    fn profile_or_default(&self, profile: &str) -> String {
        if schema::PROFILES.contains(&profile) || self.profiles.iter().any(|p| p.name == profile) {
            profile.to_string()
        } else {
            "EQ".to_string()
        }
    }

    /// Put what is in the project's own profiles into the bits the schema gave those: `slots` has them by name.
    /// The files the definitions were read from could not say it.
    pub fn place(&self, schema: &mut Schema, slots: &[(String, u16)]) {
        let bit = |name: &str| slots.iter().find(|(n, _)| n == name).map(|(_, b)| *b);
        for a in &self.attributes {
            if let Some(b) = bit(&a.profile) {
                schema.set_profile(&a.iri, b);
                // The class is declared wherever one of its attributes lives.
                if self.class(&a.class).is_some() {
                    schema.set_profile(&a.class, b);
                }
            }
        }
        for c in &self.classes {
            if let Some(b) = bit(&c.profile) {
                schema.set_profile(&c.iri, b);
            }
        }
    }

    /// Lay the project's multiplicities over a schema it is already part of.
    pub fn tighten(&self, schema: &mut Schema) {
        for o in &self.overrides {
            if let Some(p) = schema.prop(&o.iri) {
                schema.set_mult(p, &o.mult);
            }
        }
    }
}

#[cfg(test)]
mod tests;
