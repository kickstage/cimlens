//! The standard a model is written against: classes, attributes, associations
//! and enumerations with their descriptions, datatypes, units, multiplicities
//! and the profiles (EQ, SSH, TP ...) that define them.
//!
//! Read from the RDFS files ENTSO-E publishes per CGMES version. Those are
//! flat RDF/XML like the models themselves, so the model parser reads them;
//! this module only interprets the result.

use crate::input::{self, Source};
use crate::parse::{EXT, REF, SYM_MASK};
use std::collections::HashMap;

/// Profiles in display order. A profile set is a bit mask over this list.
pub const PROFILES: [&str; 10] = ["EQ", "SSH", "TP", "SV", "DL", "GL", "DY", "EQBD", "TPBD", "MD"];
/// Files whose profile could not be told.
pub const OTHER: u16 = 1 << 15;
/// Profiles of the user's own take the bits after the standard's; this many fit.
pub const CUSTOM_MAX: usize = 5;

/// A profile a project defines beside the standard's: its files are known by the
/// profile URI in their header, or by a word in their name.
#[derive(Clone, Debug, PartialEq)]
pub struct Custom {
    pub name: String,
    pub uri: String,
    pub keyword: String,
    pub bit: u16,
}
/// Parts of the equipment profile a model header declares separately.
pub const CORE: u8 = 0;
pub const OPERATION: u8 = 1;
pub const SHORT_CIRCUIT: u8 = 2;

static CGMES_2_4_15: &[u8] = include_bytes!("../schemas/cgmes-2.4.15.zip");
static CGMES_3_0: &[u8] = include_bytes!("../schemas/cgmes-3.0.zip");

/// Profile named by a schema file name, a model header's profile URI or a model file name.
/// Operation and short-circuit parts count as EQ: models ship them in the EQ file.
pub fn profile_bits(text: &str) -> u16 {
    let t = text.to_ascii_lowercase();
    let bit = |name: &str| 1u16 << PROFILES.iter().position(|p| *p == name).unwrap();
    for (needle, name) in [
        ("equipmentboundary", "EQBD"),
        ("equipment-boundary", "EQBD"),
        ("topologyboundary", "TPBD"),
        ("steadystate", "SSH"),
        ("statevariable", "SV"),
        ("diagramlayout", "DL"),
        ("geographicallocation", "GL"),
        ("dynamics", "DY"),
        ("topology", "TP"),
        ("equipment", "EQ"),
        ("operation", "EQ"),
        ("shortcircuit", "EQ"),
        ("fileheader", "MD"),
        ("header", "MD"),
    ] {
        if t.contains(needle) {
            return bit(name);
        }
    }
    // File names such as 20210325T1530Z_1D_BE_SSH_001.xml.
    let tokens: Vec<&str> = t.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    for (i, tok) in tokens.iter().enumerate() {
        let next_is_bd = tokens.get(i + 1) == Some(&"bd");
        let name = match *tok {
            "eqbd" => "EQBD",
            "tpbd" => "TPBD",
            "eq" if next_is_bd => "EQBD",
            "tp" if next_is_bd => "TPBD",
            "eq" => "EQ",
            "ssh" => "SSH",
            "tp" => "TP",
            "sv" => "SV",
            "dl" => "DL",
            "gl" => "GL",
            "dy" => "DY",
            _ => continue,
        };
        return bit(name);
    }
    0
}

pub fn profile_names(mask: u16) -> Vec<&'static str> {
    let mut v: Vec<&str> = PROFILES.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, p)| *p).collect();
    if mask & OTHER != 0 {
        v.push("other");
    }
    v
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClassKind {
    Concrete,
    Abstract,
    Enum,
    Datatype,
    Primitive,
    Compound,
}

impl ClassKind {
    pub fn label(self) -> &'static str {
        match self {
            ClassKind::Concrete => "class",
            ClassKind::Abstract => "abstract class",
            ClassKind::Enum => "enumeration",
            ClassKind::Datatype => "datatype",
            ClassKind::Primitive => "primitive",
            ClassKind::Compound => "compound",
        }
    }
}

/// One file of the schema: a profile as the standard publishes it. The data's profiles are
/// fewer (operation and short circuit travel in EQ files); this is what the schema itself says.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Sheet {
    /// Short: "EQ", "OP", "CO".
    pub name: String,
    pub title: String,
    pub doc: String,
    /// The address files of the profile name, with its version.
    pub uri: String,
    pub version: String,
}

pub struct SClass {
    pub iri: String,
    pub name: String,
    pub doc: String,
    pub parent: Option<u32>,
    pub package: String,
    pub stereotypes: Vec<String>,
    pub kind: ClassKind,
    pub profiles: u16,
    /// The files of the schema that declare it, as bits over `Schema::sheets`.
    pub sheets: u64,
    /// Attributes and associations declared on this class itself.
    pub props: Vec<u32>,
    pub subs: Vec<u32>,
    /// Enumeration values.
    pub values: Vec<u32>,
    /// For datatypes: unit with multiplier ("kV"), and the primitive behind the value.
    pub unit: String,
    pub primitive: String,
}

pub struct SProp {
    pub iri: String,
    /// "Class.attribute".
    pub name: String,
    pub doc: String,
    pub domain: u32,
    pub datatype: Option<u32>,
    pub range: Option<u32>,
    /// "1..1", "0..1", "0..n", "1..n"; empty when not stated. Profiles may
    /// disagree (a name is required in EQ and optional in TP): this is the
    /// first one read, `mults` has them all.
    pub mult: String,
    pub mults: Vec<(u16, String)>,
    pub inverse: String,
    /// For associations: whether this is the side that is written to files.
    pub used: bool,
    pub assoc: bool,
    pub profiles: u16,
    /// The files of the schema that declare it, as bits over `Schema::sheets`.
    pub sheets: u64,
    pub fixed: String,
    pub stereotypes: Vec<String>,
    /// `CORE`, `OPERATION` or `SHORT_CIRCUIT`.
    pub part: u8,
}

impl SProp {
    /// Multiplicity in the given profiles, falling back to the general one.
    pub fn mult_in(&self, profiles: u16) -> &str {
        self.mults.iter().find(|(bits, _)| bits & profiles != 0).map_or(self.mult.as_str(), |(_, m)| m.as_str())
    }

    /// Profiles that require the attribute.
    pub fn required_in(&self) -> u16 {
        self.mults.iter().filter(|(_, m)| m.starts_with('1')).fold(0, |all, (bits, _)| all | bits)
    }

    /// Multiplicity for display: one value, or one per profile where they differ.
    pub fn mult_text(&self) -> String {
        if self.mults.iter().all(|(_, m)| *m == self.mult) {
            return self.mult.clone();
        }
        self.mults.iter().map(|(bits, m)| format!("{m} in {}", profile_names(*bits).join(", "))).collect::<Vec<_>>().join(" · ")
    }
}

pub struct SValue {
    pub iri: String,
    pub name: String,
    pub doc: String,
    pub class: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entry {
    Class(u32),
    Prop(u32),
    Value(u32),
}

pub struct Schema {
    /// What the schema is called: "CGMES 3.0", or several titles joined when packages are merged.
    pub version: String,
    /// Ids of the standards packages it was built from.
    pub packages: Vec<String>,
    pub classes: Vec<SClass>,
    pub props: Vec<SProp>,
    pub values: Vec<SValue>,
    /// Profiles of the projects that are part of the schema.
    pub custom: Vec<Custom>,
    /// The files it was read from, each a profile with what its header says about it.
    pub sheets: Vec<Sheet>,
    /// Which of the sheets come from projects of the user, as bits over `sheets`.
    pub own_sheets: u64,
    by_iri: HashMap<String, Entry>,
}

const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const CIMS: &str = "http://iec.ch/TC57/1999/rdf-schema-extensions-19990926#";

fn xml_base(doc: &[u8]) -> String {
    let head = &doc[..doc.len().min(16 * 1024)];
    let Some(at) = memchr::memmem::find(head, b"xml:base") else {
        return String::new();
    };
    let rest = &head[at + 8..];
    let Some(q) = rest.iter().position(|&b| b == b'"' || b == b'\'') else {
        return String::new();
    };
    let quote = rest[q];
    let value = &rest[q + 1..];
    let end = value.iter().position(|&b| b == quote).unwrap_or(0);
    String::from_utf8_lossy(&value[..end]).trim_end_matches('#').to_string()
}

fn local(iri: &str) -> &str {
    iri.rsplit('#').next().unwrap_or(iri)
}

fn pretty_unit(multiplier: &str, unit: &str) -> String {
    let m = if multiplier == "none" { "" } else { multiplier };
    let u = match unit {
        "none" | "" => return String::new(),
        "ohm" => "Ω",
        "deg" => "°",
        "degC" => "°C",
        "VAr" => "var",
        "VArh" => "varh",
        u => u,
    };
    format!("{m}{u}")
}

pub fn bundled_zip(version: &str) -> Option<&'static [u8]> {
    match version {
        "3.0" => Some(CGMES_3_0),
        "2.4.15" => Some(CGMES_2_4_15),
        _ => None,
    }
}

/// Everything one top-level description says, with identifiers made absolute.
#[derive(Default)]
struct Raw {
    label: String,
    doc: String,
    types: Vec<String>,
    stereotypes: Vec<String>,
    parent: String,
    category: String,
    domain: String,
    range: String,
    datatype: String,
    mult: String,
    inverse: String,
    fixed: String,
    used: bool,
}

impl Schema {
    /// The schema matching the namespaces a model uses, if one is bundled.
    pub fn detect(syms: &[String]) -> Option<Schema> {
        let has = |ns: &str| syms.iter().any(|s| s.starts_with(ns));
        if has("http://iec.ch/TC57/CIM100#") {
            Schema::bundled("3.0")
        } else if has("http://iec.ch/TC57/2013/CIM-schema-cim16#") {
            Schema::bundled("2.4.15")
        } else {
            None
        }
    }

    pub fn bundled(version: &str) -> Option<Schema> {
        let sources = input::unzip(&format!("cgmes-{version}.zip"), bundled_zip(version)?).ok()?;
        Schema::from_parts(format!("CGMES {version}"), vec![format!("cgmes-{version}")], vec![(sources, true)]).ok()
    }

    /// Build one schema from several sets of RDFS files; where two define the
    /// same thing the first wins. The flag says whether a set's file names
    /// tell the CGMES profile.
    pub fn from_parts(version: String, packages: Vec<String>, parts: Vec<(Vec<Source>, bool)>) -> Result<Schema, String> {
        let mut sources = Vec::new();
        let mut file_bits: Vec<u16> = Vec::new();
        for (part, cgmes) in parts {
            for s in part {
                let bits = if cgmes { profile_bits(s.name.rsplit(['/', '!']).next().unwrap_or(&s.name)) } else { 0 };
                file_bits.push(if bits == 0 { OTHER } else { bits });
                sources.push(s);
            }
        }
        let bases: Vec<String> = sources.iter().map(|s| xml_base(&s.data)).collect();
        // 3.0 ships operation and short circuit as files of their own; 2.4.15 marks them by stereotype.
        let file_part: Vec<u8> = sources
            .iter()
            .map(|s| {
                let name = s.name.to_ascii_lowercase();
                if name.contains("shortcircuit-ap") {
                    SHORT_CIRCUIT
                } else if name.contains("operation-ap") {
                    OPERATION
                } else {
                    CORE
                }
            })
            .collect();
        let (st, _) = crate::input::build(sources)?;

        let abs = |raw: &[u8], file: u32| -> String {
            let raw = String::from_utf8_lossy(raw);
            if raw.contains("://") {
                raw.into_owned()
            } else {
                format!("{}#{}", bases[file as usize], raw)
            }
        };

        let mut schema = Schema { version, packages, classes: Vec::new(), props: Vec::new(), values: Vec::new(), custom: Vec::new(), sheets: Vec::new(), own_sheets: 0, by_iri: HashMap::new() };
        // What a file says about itself comes from its header; until that is read, its name stands in.
        for (source, &bits) in st.graphs.iter().zip(&file_bits) {
            let file = source.name.rsplit(['/', '!']).next().unwrap_or(&source.name);
            let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
            let name = profile_names(bits & !OTHER).first().map_or_else(|| stem.to_string(), |n| n.to_string());
            schema.sheets.push(Sheet { name, title: stem.to_string(), ..Default::default() });
        }
        let sheet_bit = |file: u32| if file < 64 { 1u64 << file } else { 0 };
        let mut categories: HashMap<String, String> = HashMap::new();
        let mut class_parent: Vec<String> = Vec::new();
        let mut class_category: Vec<String> = Vec::new();
        // Properties and enumeration values refer to classes that may come later in the file.
        let mut later: Vec<(String, Raw, u16, u8, u32)> = Vec::new();

        for (fi, f) in st.frags.iter().enumerate() {
            let iri = abs(st.bytes(f.id_off, f.id_len), f.graph);
            let mut raw = Raw::default();
            for pi in st.frag_props(fi as u32) {
                let p = &st.props[pi];
                let pred = st.syms[(p.pred & SYM_MASK) as usize].as_str();
                let is_ref = p.pred & REF != 0;
                let text = || st.value(pi).trim().to_string();
                let target = || {
                    let bytes = st.bytes(p.off, p.len);
                    if p.pred & EXT != 0 {
                        String::from_utf8_lossy(bytes).into_owned()
                    } else {
                        abs(bytes, f.graph)
                    }
                };
                match pred.strip_prefix(RDFS).or(pred.strip_prefix(RDF)).or(pred.strip_prefix(CIMS)) {
                    Some("label") => raw.label = text(),
                    Some("comment") if raw.doc.is_empty() => raw.doc = text(),
                    Some("type") if is_ref => raw.types.push(target()),
                    Some("stereotype") => raw.stereotypes.push(if is_ref { local(&target()).to_string() } else { text() }),
                    Some("subClassOf") if is_ref => raw.parent = target(),
                    Some("belongsToCategory") if is_ref => raw.category = target(),
                    Some("domain") if is_ref => raw.domain = target(),
                    Some("range") if is_ref => raw.range = target(),
                    Some("dataType") if is_ref => raw.datatype = target(),
                    Some("multiplicity") if is_ref => raw.mult = target().rsplit("M:").next().unwrap_or("").to_string(),
                    Some("inverseRoleName") if is_ref => raw.inverse = target(),
                    Some("isFixed") => raw.fixed = text(),
                    Some("AssociationUsed") => raw.used = text().eq_ignore_ascii_case("yes"),
                    _ => {}
                }
            }
            let bits = file_bits[f.graph as usize];
            let is = |suffix: &str| raw.types.iter().any(|t| t.ends_with(suffix));
            if is("owl#Ontology") {
                // The header of a profile: its short name, what it is called and what it is for.
                let sheet = &mut schema.sheets[f.graph as usize];
                for pi in st.frag_props(fi as u32) {
                    let p = &st.props[pi];
                    let pred = st.syms[(p.pred & SYM_MASK) as usize].as_str();
                    let text = st.value(pi).trim().to_string();
                    match pred.rsplit(['#', '/']).next().unwrap_or("") {
                        // The header's files call themselves FH; here they go by MD, as the model description they carry.
                        "keyword" if !text.is_empty() && text != "FH" => sheet.name = text,
                        "title" if !text.is_empty() => sheet.title = text.trim_end_matches(" Vocabulary").to_string(),
                        "description" if !text.is_empty() => sheet.doc = text,
                        "versionInfo" => sheet.version = text,
                        "versionIRI" if p.pred & REF != 0 => sheet.uri = String::from_utf8_lossy(st.bytes(p.off, p.len)).into_owned(),
                        _ => {}
                    }
                }
            } else if is("#ClassCategory") {
                categories.insert(iri, raw.label);
            } else if is("rdf-schema#Class") {
                let at = match schema.by_iri.get(&iri) {
                    Some(&Entry::Class(c)) => c as usize,
                    _ => {
                        schema.by_iri.insert(iri.clone(), Entry::Class(schema.classes.len() as u32));
                        schema.classes.push(SClass {
                            name: if raw.label.is_empty() { local(&iri).to_string() } else { raw.label.clone() },
                            iri,
                            doc: String::new(),
                            parent: None,
                            package: String::new(),
                            stereotypes: Vec::new(),
                            kind: ClassKind::Abstract,
                            profiles: 0,
                            sheets: 0,
                            props: Vec::new(),
                            subs: Vec::new(),
                            values: Vec::new(),
                            unit: String::new(),
                            primitive: String::new(),
                        });
                        class_parent.push(String::new());
                        class_category.push(String::new());
                        schema.classes.len() - 1
                    }
                };
                let c = &mut schema.classes[at];
                c.profiles |= bits;
                c.sheets |= sheet_bit(f.graph);
                if c.doc.is_empty() {
                    c.doc = raw.doc;
                }
                for s in raw.stereotypes {
                    if !c.stereotypes.contains(&s) {
                        c.stereotypes.push(s);
                    }
                }
                if class_parent[at].is_empty() {
                    class_parent[at] = raw.parent;
                }
                if class_category[at].is_empty() {
                    class_category[at] = raw.category;
                }
            } else {
                later.push((iri, raw, bits, file_part[f.graph as usize], f.graph));
            }
        }

        for (at, c) in schema.classes.iter_mut().enumerate() {
            let has = |s: &str| c.stereotypes.iter().any(|x| x.eq_ignore_ascii_case(s));
            c.kind = if has("enumeration") {
                ClassKind::Enum
            } else if has("CIMDatatype") {
                ClassKind::Datatype
            } else if has("Primitive") {
                ClassKind::Primitive
            } else if has("Compound") {
                ClassKind::Compound
            } else if has("concrete") {
                ClassKind::Concrete
            } else {
                ClassKind::Abstract
            };
            c.stereotypes.retain(|s| !["concrete", "enumeration", "CIMDatatype", "Primitive", "Compound", "abstract"].contains(&s.as_str()));
            let cat = &class_category[at];
            c.package = match categories.get(cat) {
                Some(label) if !label.is_empty() => label.clone(),
                _ => local(cat).trim_start_matches("Package_").to_string(),
            };
        }
        for at in 0..schema.classes.len() {
            if let Some(&Entry::Class(p)) = schema.by_iri.get(&class_parent[at]) {
                schema.classes[at].parent = Some(p);
                schema.classes[p as usize].subs.push(at as u32);
            }
        }

        for (iri, raw, bits, file_part, file) in later {
            let class_of = |iri: &str| match schema.by_iri.get(iri) {
                Some(&Entry::Class(c)) => Some(c),
                _ => None,
            };
            if raw.types.iter().any(|t| t.ends_with("#Property")) {
                let Some(domain) = class_of(&raw.domain) else { continue };
                let part = if raw.stereotypes.iter().any(|s| s == "ShortCircuit") {
                    SHORT_CIRCUIT
                } else if raw.stereotypes.iter().any(|s| s == "Operation") {
                    OPERATION
                } else {
                    file_part
                };
                if let Some(&Entry::Prop(p)) = schema.by_iri.get(&iri) {
                    let p = &mut schema.props[p as usize];
                    p.profiles |= bits;
                    p.sheets |= sheet_bit(file);
                    p.part = p.part.min(part);
                    match p.mults.iter_mut().find(|(_, m)| *m == raw.mult) {
                        Some((seen, _)) => *seen |= bits,
                        None => p.mults.push((bits, raw.mult)),
                    }
                    p.used |= raw.used;
                    if p.doc.is_empty() {
                        p.doc = raw.doc;
                    }
                    continue;
                }
                let datatype = class_of(&raw.datatype);
                let range = class_of(&raw.range);
                // An attribute typed by an enumeration is written with rdfs:range too.
                let assoc = datatype.is_none() && range.is_some_and(|r| schema.classes[r as usize].kind != ClassKind::Enum);
                let at = schema.props.len() as u32;
                schema.by_iri.insert(iri.clone(), Entry::Prop(at));
                schema.classes[domain as usize].props.push(at);
                schema.props.push(SProp {
                    name: local(&iri).to_string(),
                    iri,
                    doc: raw.doc,
                    domain,
                    datatype: if assoc { None } else { datatype.or(range) },
                    range: if assoc { range } else { None },
                    mults: vec![(bits, raw.mult.clone())],
                    mult: raw.mult,
                    inverse: raw.inverse,
                    used: raw.used,
                    assoc,
                    profiles: bits,
                    sheets: sheet_bit(file),
                    fixed: raw.fixed,
                    part,
                    stereotypes: raw.stereotypes.into_iter().filter(|s| s != "attribute").collect(),
                });
            } else if let Some(class) = raw.types.iter().find_map(|t| class_of(t)) {
                if schema.by_iri.contains_key(&iri) {
                    continue;
                }
                let at = schema.values.len() as u32;
                schema.by_iri.insert(iri.clone(), Entry::Value(at));
                schema.classes[class as usize].values.push(at);
                schema.values.push(SValue { name: if raw.label.is_empty() { local(&iri).rsplit('.').next().unwrap_or("").to_string() } else { raw.label }, iri, doc: raw.doc, class });
            }
        }

        for at in 0..schema.classes.len() {
            if schema.classes[at].kind != ClassKind::Datatype {
                continue;
            }
            let (mut unit, mut multiplier, mut primitive) = (String::new(), String::new(), String::new());
            for &p in &schema.classes[at].props {
                let p = &schema.props[p as usize];
                if p.name.ends_with(".unit") {
                    unit = p.fixed.clone();
                } else if p.name.ends_with(".multiplier") {
                    multiplier = p.fixed.clone();
                } else if p.name.ends_with(".value") {
                    primitive = p.datatype.map(|d| schema.classes[d as usize].name.clone()).unwrap_or_default();
                }
            }
            schema.classes[at].unit = pretty_unit(&multiplier, &unit);
            schema.classes[at].primitive = primitive;
        }
        for c in &mut schema.classes {
            c.subs.sort_unstable();
        }
        Ok(schema)
    }

    /// Give a property one multiplicity in every profile it has, in place of what the files said.
    pub fn set_mult(&mut self, prop: u32, mult: &str) {
        let p = &mut self.props[prop as usize];
        p.mult = mult.to_string();
        p.mults = vec![(p.profiles, mult.to_string())];
    }

    pub fn find(&self, iri: &str) -> Option<Entry> {
        self.by_iri.get(iri).copied()
    }

    /// Profile names of a mask: the standard's, then the projects' own, then "other".
    pub fn names(&self, mask: u16) -> Vec<String> {
        let mut out: Vec<String> = profile_names(mask & !OTHER).into_iter().map(String::from).collect();
        out.extend(self.custom.iter().filter(|c| mask & c.bit != 0).map(|c| c.name.clone()));
        if mask & OTHER != 0 {
            out.push("other".into());
        }
        out
    }

    /// Whether a class is defined by a project of the user and by nothing of the standards.
    pub fn own_class(&self, class: u32) -> bool {
        let sheets = self.classes[class as usize].sheets;
        sheets != 0 && sheets & !self.own_sheets == 0
    }

    /// The same for an attribute or association.
    pub fn own_prop(&self, prop: u32) -> bool {
        let sheets = self.props[prop as usize].sheets;
        sheets != 0 && sheets & !self.own_sheets == 0
    }

    /// The profiles of the schema a definition is declared in, by their short names; each once.
    pub fn sheet_names(&self, sheets: u64) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (i, sheet) in self.sheets.iter().enumerate().take(64) {
            if sheets & (1 << i) != 0 && !out.contains(&sheet.name) {
                out.push(sheet.name.clone());
            }
        }
        out
    }

    /// The files of the schema that go by one of these short names, as bits; all of them for no name.
    pub fn sheets_named(&self, names: &[String]) -> u64 {
        if names.is_empty() {
            return u64::MAX;
        }
        self.sheets.iter().enumerate().take(64).filter(|(_, s)| names.contains(&s.name)).fold(0, |all, (i, _)| all | 1 << i)
    }

    /// The profile of the projects that a header's profile URI names, if any.
    pub fn custom_by_uri(&self, uri: &str) -> u16 {
        self.custom.iter().filter(|c| !c.uri.is_empty() && c.uri == uri.trim()).fold(0, |all, c| all | c.bit)
    }

    /// The profile of the projects that a file name tells, by one of its words.
    pub fn custom_by_name(&self, file: &str) -> u16 {
        let lower = file.to_ascii_lowercase();
        let words: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).collect();
        self.custom.iter().filter(|c| !c.keyword.is_empty() && words.contains(&c.keyword.to_ascii_lowercase().as_str())).fold(0, |all, c| all | c.bit)
    }

    /// Put a definition into one profile, whatever the file it was read from said.
    pub fn set_profile(&mut self, iri: &str, bit: u16) {
        match self.find(iri) {
            Some(Entry::Prop(p)) => {
                let p = &mut self.props[p as usize];
                p.profiles = bit;
                p.mults = vec![(bit, p.mult.clone())];
            }
            Some(Entry::Class(c)) => {
                let c = &mut self.classes[c as usize];
                c.profiles = (c.profiles & !OTHER) | bit;
            }
            _ => {}
        }
    }

    pub fn class(&self, iri: &str) -> Option<u32> {
        match self.find(iri) {
            Some(Entry::Class(c)) => Some(c),
            _ => None,
        }
    }

    pub fn prop(&self, iri: &str) -> Option<u32> {
        match self.find(iri) {
            Some(Entry::Prop(p)) => Some(p),
            _ => None,
        }
    }

    /// The class and its superclasses, nearest first.
    pub fn lineage(&self, class: u32) -> Vec<u32> {
        let mut out = vec![class];
        let mut at = class;
        while let Some(p) = self.classes[at as usize].parent {
            if out.contains(&p) {
                break;
            }
            out.push(p);
            at = p;
        }
        out
    }

    /// Datatype name and unit as shown next to a value.
    /// What an attribute can be set to where that is a short list: the values of its
    /// enumeration by name and IRI, or true and false. Empty for anything else.
    pub fn choices(&self, prop: &SProp) -> Vec<(String, String)> {
        let Some(c) = (!prop.assoc).then(|| prop.datatype.or(prop.range)).flatten().map(|d| &self.classes[d as usize]) else { return Vec::new() };
        if c.kind == ClassKind::Enum {
            c.values.iter().map(|&v| (self.values[v as usize].name.clone(), self.values[v as usize].iri.clone())).collect()
        } else if c.name == "Boolean" || c.primitive == "Boolean" {
            vec![("true".into(), "true".into()), ("false".into(), "false".into())]
        } else {
            Vec::new()
        }
    }

    /// Why an attribute cannot take a value, going by its type: a number that is none, a
    /// boolean that is neither true nor false, a value its enumeration does not have.
    /// `None` for what fits, and for attributes the schema does not know.
    pub fn value_fault(&self, iri: &str, value: &str) -> Option<String> {
        let prop = &self.props[self.prop(iri)? as usize];
        if prop.assoc {
            return None;
        }
        let c = &self.classes[prop.datatype.or(prop.range)? as usize];
        let primitive = match c.kind {
            ClassKind::Enum => {
                let known = c.values.iter().any(|&v| self.values[v as usize].iri == value || self.values[v as usize].iri.rsplit(['#', '.']).next() == value.rsplit(['#', '.']).next());
                return (!known).then(|| format!("{} has no value \"{}\"", c.name, value.rsplit('#').next().unwrap_or(value)));
            }
            ClassKind::Datatype => c.primitive.as_str(),
            ClassKind::Primitive => c.name.as_str(),
            _ => "",
        };
        let text = value.trim();
        let (fits, want) = match primitive {
            "Float" | "Decimal" => (text.parse::<f64>().is_ok_and(f64::is_finite), "a number"),
            "Integer" => (text.parse::<i64>().is_ok(), "a whole number"),
            "Boolean" => (text == "true" || text == "false", "true or false"),
            _ => return None,
        };
        let of = if c.name == primitive { c.name.clone() } else { format!("{} ({primitive})", c.name) };
        (!fits).then(|| format!("\"{value}\" is not {want}: {} is of type {of}", prop.name))
    }

    pub fn type_of(&self, prop: &SProp) -> (String, String) {
        match prop.datatype.or(prop.range) {
            Some(d) => {
                let c = &self.classes[d as usize];
                (c.name.clone(), c.unit.clone())
            }
            None => (String::new(), String::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_from_names() {
        let name = |t: &str| profile_names(profile_bits(t)).join(",");
        assert_eq!(name("EquipmentBoundaryProfileRDFSAugmented-v2_4_15-4Sep2020.rdf"), "EQBD");
        assert_eq!(name("61970-600-2_ShortCircuit-AP-Voc-RDFS2020.rdf"), "EQ");
        assert_eq!(name("http://entsoe.eu/CIM/SteadyStateHypothesis/1/1"), "SSH");
        assert_eq!(name("http://iec.ch/TC57/ns/CIM/CoreEquipment-EU/3.0"), "EQ");
        assert_eq!(name("20261021T1000Z_RT____TP_000.xml"), "TP");
        assert_eq!(name("20210325T1530Z_ENTSO-E_EQ_BD_1234.xml"), "EQBD");
        assert_eq!(name("model.xml"), "");
    }

    #[test]
    fn bundled_2_4_15() {
        let s = Schema::bundled("2.4.15").expect("schema loads");
        let ns = "http://iec.ch/TC57/2013/CIM-schema-cim16#";
        let line = &s.classes[s.class(&format!("{ns}ACLineSegment")).unwrap() as usize];
        assert_eq!(line.kind, ClassKind::Concrete);
        assert!(line.doc.starts_with("A wire or combination of wires"));
        let lineage: Vec<&str> = s.lineage(s.class(&line.iri).unwrap()).iter().map(|&c| s.classes[c as usize].name.as_str()).collect();
        assert_eq!(lineage, ["ACLineSegment", "Conductor", "ConductingEquipment", "Equipment", "PowerSystemResource", "IdentifiedObject"]);

        let r = &s.props[s.prop(&format!("{ns}ACLineSegment.r")).unwrap() as usize];
        assert!(r.required_in() == 1 && !r.assoc);
        let name = &s.props[s.prop(&format!("{ns}IdentifiedObject.name")).unwrap() as usize];
        assert_eq!((name.mult_in(profile_bits("_EQ_")), name.mult_in(profile_bits("_TP_"))), ("1..1", "0..1"));
        assert_eq!(s.type_of(r), ("Resistance".to_string(), "Ω".to_string()));
        assert_eq!(profile_names(r.profiles), ["EQ"]);

        let open = &s.props[s.prop(&format!("{ns}Switch.open")).unwrap() as usize];
        assert_eq!(profile_names(open.profiles), ["SSH"]);

        let container = &s.props[s.prop(&format!("{ns}Equipment.EquipmentContainer")).unwrap() as usize];
        assert!(container.assoc && container.used);
        assert_eq!(s.classes[container.range.unwrap() as usize].name, "EquipmentContainer");

        let kind = &s.props[s.prop(&format!("{ns}Terminal.phases")).unwrap() as usize];
        assert!(!kind.assoc);
        let phases = &s.classes[kind.datatype.unwrap() as usize];
        assert_eq!(phases.kind, ClassKind::Enum);
        assert!(phases.values.len() > 5);

        let voltage = &s.classes[s.class(&format!("{ns}Voltage")).unwrap() as usize];
        assert_eq!((voltage.kind, voltage.unit.as_str(), voltage.primitive.as_str()), (ClassKind::Datatype, "kV", "Float"));
        assert!(s.class("http://iec.ch/TC57/61970-552/ModelDescription/1#FullModel").is_some());
    }

    #[test]
    fn bundled_3_0() {
        let s = Schema::bundled("3.0").expect("schema loads");
        let ns = "http://iec.ch/TC57/CIM100#";
        assert!(s.class(&format!("{ns}ACLineSegment")).is_some());
        let r = &s.props[s.prop(&format!("{ns}ACLineSegment.r")).unwrap() as usize];
        assert_eq!(s.type_of(r).0, "Resistance");
        assert!(s.classes.len() > 300 && s.props.len() > 1500);
    }
}
