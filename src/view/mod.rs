//! What the UI shows, computed next to the data.
//!
//! The UI never holds the model. Each list on screen is a `View`: a flat
//! vector of the rows currently visible (expanded nodes included), from which
//! the UI fetches only the window it is displaying. Expanding a node splices
//! its children into that vector.

mod define;
mod object;
mod out;
mod problems;
mod search;
mod tree;

use crate::edit::ChangeOut;
use crate::names::file_name;
use crate::parse::{EXT, NONE, REF, SYM_MASK};
use crate::schema::{self, ClassKind, Entry, Schema};
use crate::store::Store;
use crate::validate::{self, Problems, Rule, RULES};
pub use out::*;
use rayon::prelude::*;
use std::time::Instant;

/// Associations that read as "is part of", child side first.
pub const CONTAINMENT: &[&str] = &[
    "SubGeographicalRegion.Region",
    "Substation.Region",
    "Line.Region",
    "VoltageLevel.Substation",
    "Bay.VoltageLevel",
    "DCConverterUnit.Substation",
    "Equipment.EquipmentContainer",
    "ConnectivityNode.ConnectivityNodeContainer",
    "TopologicalNode.ConnectivityNodeContainer",
    "DCNode.DCEquipmentContainer",
    "Terminal.ConductingEquipment",
    "DCTerminal.DCConductingEquipment",
    "ACDCConverterDCTerminal.DCConductingEquipment",
    "PowerTransformerEnd.PowerTransformer",
    "RatioTapChanger.TransformerEnd",
    "PhaseTapChanger.TransformerEnd",
    "Measurement.PowerSystemResource",
    "OperationalLimitSet.Equipment",
    "OperationalLimitSet.Terminal",
    "OperationalLimit.OperationalLimitSet",
];

/// Incoming references listed per association before the list is cut off.
const INCOMING_LIMIT: usize = 200;

/// Schema definitions the palette puts ahead of the objects it finds.
const DEFINITIONS_SHOWN: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewId {
    Hierarchy = 0,
    Classes = 1,
    Models = 2,
    Search = 3,
    /// Results of the jump palette, kept apart from the search list.
    Quick = 4,
    /// The standard's classes by package, or the matches of a schema filter.
    Schema = 5,
    /// Validation findings: rule, then attribute or class, then object.
    Problems = 6,
}

impl ViewId {
    pub fn parse(s: &str) -> Option<ViewId> {
        Some(match s {
            "hierarchy" => ViewId::Hierarchy,
            "classes" => ViewId::Classes,
            "models" => ViewId::Models,
            "search" => ViewId::Search,
            "quick" => ViewId::Quick,
            "schema" => ViewId::Schema,
            "problems" => ViewId::Problems,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy)]
enum Node {
    Class(u32),
    Res(u32),
    /// Index into `Session::packages`.
    Package(u32),
    SchemaClass(u32),
    SchemaProp(u32),
    /// Index into `Session::rule_groups`.
    Rule(u32),
    /// Index into `Session::subject_groups`.
    Subject(u32),
    /// Index into the findings.
    Finding(u32),
}

#[derive(Clone, Copy)]
struct Row {
    node: Node,
    depth: u8,
    open: bool,
    kids: u32,
}

pub use crate::names::local;

fn file_label(name: &str) -> &str {
    name.rsplit(['/', '\\', '!']).next().unwrap_or(name)
}

pub struct Session {
    pub store: Store,
    contains: Vec<bool>,
    /// Per class symbol, the level its objects have in the hierarchy (0 for
    /// the outermost); filled by the first palette search.
    class_level: Vec<u8>,
    is_name: Vec<bool>,
    /// Resources per class symbol, sorted by name.
    by_class: Vec<Vec<u32>>,
    views: [Vec<Row>; 7],
    problems: Option<Problems>,
    /// What rule sets and the checks of plugins found, by where it came from. Part of `problems`
    /// while that stands; gone with it when values are edited.
    found: Vec<(String, Vec<RuleResult>)>,
    /// Problems list as filtered: per rule a range of subject groups, per subject group its findings.
    rule_groups: Vec<(u32, std::ops::Range<usize>, usize)>,
    subject_groups: Vec<(u32, Vec<u32>)>,
    pub schema: Option<Schema>,
    /// Per source file and per resource: the profiles it belongs to.
    pub(crate) file_profiles: Vec<u16>,
    res_profiles: Vec<u16>,
    /// Parts of the equipment profile the headers declare: core, operation, short circuit.
    /// Attributes of an undeclared part are not due.
    parts: [bool; 3],
    /// Packages listed in the schema view with their classes.
    packages: Vec<(String, Vec<u32>)>,
}

/// The profiles of each file and each object, and the parts of the equipment profile the headers declare.
/// A file says its profile in its header; failing that, its name does. Profiles of the schema's
/// projects are looked for first: their address may well contain a word of the standard's.
fn profiles_of(store: &Store, schema: Option<&Schema>) -> (Vec<u16>, Vec<u16>, [bool; 3]) {
    let mut file_profiles = vec![0u16; store.graphs.len()];
    let mut parts = [true, false, false];
    for (fi, f) in store.frags.iter().enumerate() {
        if !store.syms[f.class as usize].ends_with("Model") {
            continue;
        }
        for pi in store.frag_props(fi as u32) {
            let p = &store.props[pi];
            if p.pred & REF == 0 && store.syms[(p.pred & SYM_MASK) as usize].ends_with("#Model.profile") {
                let uri = store.value(pi);
                let own = schema.map_or(0, |sc| sc.custom_by_uri(&uri));
                file_profiles[f.graph as usize] |= if own != 0 { own } else { schema::profile_bits(&uri) };
                parts[schema::OPERATION as usize] |= uri.contains("Operation");
                parts[schema::SHORT_CIRCUIT as usize] |= uri.contains("ShortCircuit");
            }
        }
    }
    for (bits, source) in file_profiles.iter_mut().zip(&store.graphs) {
        if *bits == 0 {
            *bits = schema.map_or(0, |sc| sc.custom_by_name(file_label(&source.name)));
        }
        if *bits == 0 {
            *bits = schema::profile_bits(file_label(&source.name));
        }
        if *bits == 0 {
            *bits = schema::OTHER;
        }
    }
    let mut res_profiles = vec![0u16; store.resource_count()];
    for (fi, f) in store.frags.iter().enumerate() {
        res_profiles[store.frag_res[fi] as usize] |= file_profiles[f.graph as usize];
    }
    (file_profiles, res_profiles, parts)
}

impl Session {
    /// A session with the bundled schema that fits the model's namespace.
    pub fn new(store: Store) -> Session {
        let schema = Schema::detect(&store.syms);
        Session::with_schema(store, schema)
    }

    /// Give the model back, to look at it with another schema.
    /// Whether there is data to look at: a session may hold a schema alone, for the studio.
    pub fn has_model(&self) -> bool {
        !self.store.graphs.is_empty()
    }

    pub fn into_store(self) -> Store {
        self.store
    }

    pub fn with_schema(store: Store, schema: Option<Schema>) -> Session {
        let contains = store.syms.iter().map(|s| CONTAINMENT.contains(&local(s))).collect();
        let is_name: Vec<bool> = store.syms.iter().map(|s| s.ends_with("#IdentifiedObject.name")).collect();
        let (file_profiles, res_profiles, parts) = profiles_of(&store, schema.as_ref());
        let mut s = Session {
            store,
            contains,
            class_level: Vec::new(),
            is_name,
            by_class: Vec::new(),
            views: Default::default(),
            problems: None,
            found: Vec::new(),
            rule_groups: Vec::new(),
            subject_groups: Vec::new(),
            schema,
            file_profiles,
            res_profiles,
            parts,
            packages: Vec::new(),
        };

        let n = s.store.resource_count() as u32;
        let mut by_class: Vec<Vec<u32>> = vec![Vec::new(); s.store.syms.len()];
        for r in 0..n {
            by_class[s.store.class(r) as usize].push(r);
        }
        by_class.par_iter_mut().for_each(|v| s.sort_by_name(v));
        s.by_class = by_class;

        let mut classes: Vec<u32> = (0..s.store.syms.len() as u32).filter(|&c| !s.by_class[c as usize].is_empty()).collect();
        classes.sort_by_key(|&c| local(&s.store.syms[c as usize]).to_ascii_lowercase());
        s.views[ViewId::Classes as usize] = classes.iter().map(|&c| Row { node: Node::Class(c), depth: 0, open: false, kids: s.by_class[c as usize].len() as u32 }).collect();

        s.views[ViewId::Models as usize] = (0..s.store.syms.len())
            .filter(|&c| s.store.syms[c].ends_with("#FullModel") || s.store.syms[c].ends_with("#DifferenceModel"))
            .flat_map(|c| s.by_class[c].iter())
            .map(|&r| Row { node: Node::Res(r), depth: 0, open: false, kids: 0 })
            .collect();

        // Hierarchy roots: the topmost container class that is present.
        let roots = ["#GeographicalRegion", "#SubGeographicalRegion", "#Substation", "#VoltageLevel"]
            .iter()
            .find_map(|suffix| {
                let found: Vec<u32> = (0..s.store.syms.len()).filter(|&c| s.store.syms[c].ends_with(suffix)).flat_map(|c| s.by_class[c].iter().copied()).collect();
                (!found.is_empty()).then_some(found)
            })
            .unwrap_or_default();
        s.views[ViewId::Hierarchy as usize] = roots.iter().map(|&r| s.hierarchy_row(r, 0)).collect();
        s.schema_filter("", u16::MAX);
        s
    }

    /// Read the model against another schema. The lists of objects stay as
    /// they are, folded and unfolded; the schema list and the findings start afresh.
    pub fn set_schema(&mut self, schema: Option<Schema>) {
        // Which profile a file is of may depend on the schema: a project can bring profiles of its own.
        (self.file_profiles, self.res_profiles, self.parts) = profiles_of(&self.store, schema.as_ref());
        self.schema = schema;
        self.problems = None;
        self.rule_groups.clear();
        self.subject_groups.clear();
        self.views[ViewId::Problems as usize].clear();
        self.views[ViewId::Schema as usize].clear();
        self.schema_filter("", u16::MAX);
    }

    /// Profiles of the loaded files, in the standard's order.
    pub fn profiles(&self) -> Vec<ProfileOut> {
        let standard = schema::PROFILES.iter().enumerate().map(|(i, name)| (name.to_string(), 1u16 << i));
        let custom = self.schema.iter().flat_map(|sc| sc.custom.iter().map(|c| (c.name.clone(), c.bit)));
        standard
            .chain(custom)
            .chain([("other".to_string(), schema::OTHER)])
            .map(|(name, bit)| ProfileOut { name, bit, files: self.file_profiles.iter().filter(|&&f| f & bit != 0).count() })
            .filter(|p| p.files > 0)
            .collect()
    }

    /// The profiles the schema is made of, each short name once, in the order they were read:
    /// what they are called and what they are for, as their files say.
    pub fn sheets(&self) -> Vec<schema::Sheet> {
        let mut out: Vec<schema::Sheet> = Vec::new();
        for sheet in self.schema.iter().flat_map(|sc| &sc.sheets) {
            match out.iter_mut().find(|s| s.name == sheet.name) {
                // A project adding to a profile of the standard says less about it than the standard.
                Some(first) if first.doc.is_empty() && !sheet.doc.is_empty() => *first = sheet.clone(),
                Some(_) => {}
                None => out.push(sheet.clone()),
            }
        }
        out
    }

    /// Profile names of a mask, with those the schema's projects add.
    fn names(&self, mask: u16) -> Vec<String> {
        self.schema.as_ref().map_or_else(|| schema::profile_names(mask).into_iter().map(String::from).collect(), |sc| sc.names(mask))
    }

    /// Every property that differs from the files, in file order.
    pub fn changes(&self) -> Vec<ChangeOut> {
        let st = &self.store;
        st.edits
            .props()
            .into_iter()
            // A reference pointed elsewhere is a change of the object, listed with those.
            .filter(|&prop| st.props[prop as usize].pred & (REF | EXT) != REF)
            .map(|prop| {
                let p = &st.props[prop as usize];
                let res = st.res_of(prop as usize);
                let iri = &st.syms[(p.pred & SYM_MASK) as usize];
                let is_enum = p.pred & REF != 0;
                let show = |v: String| if is_enum { local(&v).to_string() } else { v };
                ChangeOut {
                    prop,
                    res,
                    label: self.label(res),
                    class: local(&st.syms[st.class(res) as usize]).to_string(),
                    attribute: local(iri).to_string(),
                    iri: iri.clone(),
                    file: file_name(&st.graphs[st.prop_graph(prop as usize)].name).to_string(),
                    kind: if is_enum { "enum" } else { "literal" },
                    before: show(st.file_value(prop as usize)),
                    after: show(st.value(prop as usize).into_owned()),
                }
            })
            .collect()
    }

    /// Check the model against the schema; the result is kept, so later calls are free.
    /// Values were edited: findings made on the old ones no longer hold.
    pub fn edited(&mut self) {
        self.problems = None;
        self.found.clear();
        // The list of problems goes with them: its rows point into findings that are no more.
        self.views[ViewId::Problems as usize].clear();
        self.rule_groups.clear();
        self.subject_groups.clear();
    }

    /// Whether any class or attribute of the model is in `namespace`.
    pub fn uses_namespace(&self, namespace: &str) -> bool {
        !namespace.is_empty() && self.store.syms.iter().any(|s| s.starts_with(namespace))
    }

    /// The namespace most of the model's classes and attributes are in, with the trailing `#`.
    pub fn namespace(&self) -> String {
        let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for iri in &self.store.syms {
            if let Some(at) = iri.rfind('#') {
                *counts.entry(&iri[..=at]).or_default() += 1;
            }
        }
        counts.into_iter().max_by_key(|&(ns, n)| (n, ns)).map(|(ns, _)| ns.to_string()).unwrap_or_default()
    }

    pub fn summary(&self) -> Summary {
        Summary {
            files: self.store.graphs.len(),
            bytes: self.store.graphs.iter().map(|s| s.data.len()).sum(),
            resources: self.store.resource_count(),
            properties: self.store.props.len(),
            classes: self.views[ViewId::Classes as usize].iter().filter(|r| r.depth == 0).count(),
            dangling: self.store.dangling(),
            hierarchy_roots: self.views[ViewId::Hierarchy as usize].iter().filter(|r| r.depth == 0).count(),
            schema: self.schema.as_ref().map(|s| s.version.clone()),
            schema_packages: self.schema.as_ref().map_or(Vec::new(), |s| s.packages.clone()),
            profiles: self.profiles(),
        }
    }

    pub(crate) fn class_name(&self, res: u32) -> &str {
        local(&self.store.syms[self.store.class(res) as usize])
    }

    pub fn label(&self, res: u32) -> String {
        if let Some(name) = self.store.literal(res, "#IdentifiedObject.name") {
            if !name.is_empty() {
                return name.into_owned();
            }
        }
        if self.class_name(res).ends_with("Model") {
            let file = self.store.frags[self.store.fragments(res)[0] as usize].graph;
            return file_label(&self.store.graphs[file as usize].name).to_string();
        }
        String::from_utf8_lossy(self.store.id(res)).into_owned()
    }
}

/// A count as the lists write it: digits in groups of three.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests;
