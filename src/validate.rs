//! Checks of a model against the standard's schema: what must be there, what
//! may be there, and whether values and references have the right shape.
//!
//! Everything here follows from the RDFS alone. Constraints that need the
//! standard's rule sets (SHACL, QoCDC) are a separate layer.

use crate::parse::{EXT, NONE, REF, SYM_MASK};
use crate::schema::{self, ClassKind, Schema};
use crate::store::Store;
use rayon::prelude::*;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[repr(u8)]
pub enum Rule {
    Dangling,
    MissingRequired,
    BadValue,
    BadEnum,
    WrongTarget,
    WrongClass,
    Duplicate,
    Abstract,
    WrongProfile,
    WrongSide,
    UnknownClass,
    UnknownAttribute,
    /// A constraint of a rule set; `Finding::code` says which.
    External,
}

pub struct RuleInfo {
    pub rule: Rule,
    pub id: &'static str,
    pub title: &'static str,
    /// "error" breaks the standard; "warning" is allowed but worth a look.
    pub level: &'static str,
    pub doc: &'static str,
}

pub const RULES: [RuleInfo; 12] = [
    RuleInfo {
        rule: Rule::Dangling,
        id: "dangling-reference",
        title: "Reference to a missing object",
        level: "error",
        doc: "The attribute points to an object that none of the loaded files contain. Often a file of the set is missing, for example the boundary set.",
    },
    RuleInfo {
        rule: Rule::MissingRequired,
        id: "missing-required",
        title: "Required attribute not set",
        level: "error",
        doc: "The standard requires the attribute (multiplicity 1..1 or 1..n) in a profile the object appears in, but no file sets it.",
    },
    RuleInfo {
        rule: Rule::BadValue,
        id: "invalid-value",
        title: "Value does not fit the datatype",
        level: "error",
        doc: "The value cannot be read as the datatype the standard gives the attribute, or a value stands where a reference is expected (or the other way round).",
    },
    RuleInfo {
        rule: Rule::BadEnum,
        id: "invalid-enum-value",
        title: "Value not in the enumeration",
        level: "error",
        doc: "The attribute takes one of a fixed list of values and the file gives a different one.",
    },
    RuleInfo {
        rule: Rule::WrongTarget,
        id: "wrong-target-class",
        title: "Reference to an object of the wrong class",
        level: "error",
        doc: "The association must point to an object of a given class or one of its subclasses; the referenced object is of another class.",
    },
    RuleInfo {
        rule: Rule::WrongClass,
        id: "attribute-on-wrong-class",
        title: "Attribute does not belong to the class",
        level: "error",
        doc: "The attribute is defined for a class the object's class does not inherit from.",
    },
    RuleInfo {
        rule: Rule::Duplicate,
        id: "duplicate-attribute",
        title: "Attribute set more than once",
        level: "error",
        doc: "The standard allows at most one value, but one description of the object sets the attribute several times.",
    },
    RuleInfo {
        rule: Rule::Abstract,
        id: "abstract-class",
        title: "Object of an abstract class",
        level: "error",
        doc: "The class only exists to be inherited from; objects must use one of its concrete subclasses.",
    },
    RuleInfo {
        rule: Rule::WrongProfile,
        id: "wrong-profile",
        title: "Attribute in a file of another profile",
        level: "warning",
        doc: "The attribute belongs to a different profile than the file that sets it, for example a steady state value in an equipment file.",
    },
    RuleInfo {
        rule: Rule::WrongSide,
        id: "association-wrong-side",
        title: "Association written from the wrong side",
        level: "warning",
        doc: "The standard writes each association from one side only. This is the other side; many tools ignore it.",
    },
    RuleInfo {
        rule: Rule::UnknownClass,
        id: "unknown-class",
        title: "Class not in the standard",
        level: "warning",
        doc: "The class is not defined in this CGMES version: a vendor or project extension, or a misspelled name.",
    },
    RuleInfo {
        rule: Rule::UnknownAttribute,
        id: "unknown-attribute",
        title: "Attribute not in the standard",
        level: "warning",
        doc: "The attribute is not defined in this CGMES version: a vendor or project extension, or a misspelled name.",
    },
];

/// A constraint of a rule set that produced findings.
pub struct ExtRule {
    pub title: String,
    /// "error", "warning" or "info".
    pub level: &'static str,
    pub doc: String,
}

/// What a rule set said about one object.
pub struct Note {
    pub message: String,
    /// What the finding is about when that is not an object of the model, for example a class.
    pub focus: String,
}

/// Findings of rule sets, ready to be merged with the schema checks.
#[derive(Default)]
pub struct External {
    pub rules: Vec<ExtRule>,
    pub notes: Vec<Note>,
    /// `rule` is `External`, `code` an index into `rules`, `extra` one into `notes`.
    pub findings: Vec<Finding>,
}

/// Title, level and explanation of the rule behind a finding.
pub struct Info<'a> {
    pub title: &'a str,
    pub level: &'static str,
    pub doc: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct Finding {
    pub rule: Rule,
    /// Which constraint of a rule set; 0 for the schema checks.
    pub code: u32,
    /// The object, or `NONE` when a rule set speaks about something else (a class, the model).
    pub res: u32,
    /// Index into the store's properties, or `NONE` when the finding is about the object as a whole.
    pub prop: u32,
    /// What the finding is about: a store symbol, or `syms.len() + schema property` for attributes no file uses.
    pub subject: u32,
    /// Rule specific: the schema property that is missing, or how often a duplicate occurs.
    pub extra: u32,
    /// Profiles the finding belongs to, for the profile filter.
    pub profiles: u16,
}

/// What a value must look like.
#[derive(Clone, Copy)]
enum Expect {
    Any,
    Float,
    Int,
    Bool,
    /// Schema class of the enumeration.
    Enum(u32),
    /// Schema class the reference must point to.
    Ref(u32),
}

fn local(iri: &str) -> &str {
    iri.rsplit('#').next().unwrap_or(iri)
}

fn is_a(sc: &Schema, mut class: u32, ancestor: u32) -> bool {
    let mut steps = 0;
    loop {
        if class == ancestor {
            return true;
        }
        match sc.classes[class as usize].parent {
            Some(p) if steps < 64 => class = p,
            _ => return false,
        }
        steps += 1;
    }
}

pub struct Problems {
    /// Sorted by rule, subject and object.
    pub findings: Vec<Finding>,
    pub ext: Vec<ExtRule>,
    pub notes: Vec<Note>,
    /// (object, finding) pairs sorted by object.
    by_res: Vec<(u32, u32)>,
}

impl Problems {
    pub fn of(&self, res: u32) -> impl Iterator<Item = &Finding> {
        let from = self.by_res.partition_point(|&(r, _)| r < res);
        self.by_res[from..].iter().take_while(move |&&(r, _)| r == res).map(|&(_, i)| &self.findings[i as usize])
    }

    pub fn count(&self, level: &str) -> usize {
        self.findings.iter().filter(|f| self.info(f).level == level).count()
    }

    pub fn info(&self, f: &Finding) -> Info<'_> {
        match f.rule {
            Rule::External => {
                let r = &self.ext[f.code as usize];
                Info { title: &r.title, level: r.level, doc: &r.doc }
            }
            rule => {
                let r = &RULES[rule as usize];
                Info { title: r.title, level: r.level, doc: r.doc }
            }
        }
    }

    pub fn message(&self, store: &Store, schema: Option<&Schema>, file_profiles: &[u16], f: &Finding) -> String {
        match f.rule {
            Rule::External => self.notes[f.extra as usize].message.clone(),
            _ => message(store, schema, file_profiles, f),
        }
    }

    /// Schema findings and those of rule sets as one sorted list.
    pub fn with(mut self, external: External) -> Problems {
        self.findings.retain(|f| f.rule != Rule::External);
        self.findings.extend(external.findings);
        self.ext = external.rules;
        self.notes = external.notes;
        index(self.findings, self.ext, self.notes)
    }
}

fn index(mut findings: Vec<Finding>, ext: Vec<ExtRule>, notes: Vec<Note>) -> Problems {
    findings.par_sort_unstable_by_key(|f| (f.rule, f.code, f.subject, f.res, f.prop));
    let mut by_res: Vec<(u32, u32)> = findings.iter().enumerate().filter(|(_, f)| f.res != NONE).map(|(i, f)| (f.res, i as u32)).collect();
    by_res.par_sort_unstable();
    Problems { findings, ext, notes, by_res }
}

/// Name of the attribute or class a finding is about.
pub fn subject_name<'a>(store: &'a Store, schema: Option<&'a Schema>, subject: u32) -> &'a str {
    if subject == NONE {
        return "";
    }
    match store.syms.get(subject as usize) {
        Some(iri) => local(iri),
        None => schema.map_or("", |sc| sc.props[subject as usize - store.syms.len()].name.as_str()),
    }
}

pub fn subject_iri<'a>(store: &'a Store, schema: Option<&'a Schema>, subject: u32) -> &'a str {
    if subject == NONE {
        return "";
    }
    match store.syms.get(subject as usize) {
        Some(iri) => iri,
        None => schema.map_or("", |sc| sc.props[subject as usize - store.syms.len()].iri.as_str()),
    }
}

/// One sentence saying what is wrong, without repeating the attribute or object name.
/// Profile names of a mask, with those the schema's projects add.
fn names(schema: Option<&Schema>, mask: u16) -> String {
    schema.map_or_else(|| schema::profile_names(mask).into_iter().map(String::from).collect(), |sc| sc.names(mask)).join(", ")
}

pub fn message(store: &Store, schema: Option<&Schema>, file_profiles: &[u16], f: &Finding) -> String {
    let raw = || String::from_utf8_lossy(store.text(f.prop as usize)).into_owned();
    let def = || {
        let sc = schema?;
        let iri = &store.syms[(store.props[f.prop as usize].pred & SYM_MASK) as usize];
        sc.prop(iri).map(|p| (sc, &sc.props[p as usize]))
    };
    let class_name = |res: u32| local(&store.syms[store.class(res) as usize]);
    let version = schema.map_or("", |s| s.version.as_str());
    match f.rule {
        Rule::Dangling => format!("points to {}, which is not in the loaded files", raw()),
        Rule::MissingRequired => {
            let p = &schema.unwrap().props[f.extra as usize];
            format!("required in {} ({}) but not set", names(schema, f.profiles), p.mult_in(f.profiles))
        }
        Rule::BadValue => {
            let is_ref = store.props[f.prop as usize].pred & REF != 0;
            match def() {
                Some((sc, p)) if p.assoc && !is_ref => {
                    let range = p.range.map_or("object", |r| sc.classes[r as usize].name.as_str());
                    format!("expected a reference to a {range}, found the value \"{}\"", raw())
                }
                Some((sc, p)) if is_ref => format!("expected a {} value, found a reference", sc.type_of(p).0),
                Some((sc, p)) => {
                    let (dtype, _) = sc.type_of(p);
                    let primitive = p.datatype.map(|d| &sc.classes[d as usize]).map_or("", |c| if c.primitive.is_empty() { "" } else { c.primitive.as_str() });
                    if primitive.is_empty() || primitive == dtype {
                        format!("\"{}\" is not a valid {dtype}", raw())
                    } else {
                        format!("\"{}\" is not a valid {dtype} ({primitive})", raw())
                    }
                }
                None => format!("\"{}\" is not valid", raw()),
            }
        }
        Rule::BadEnum => {
            let name = def().and_then(|(sc, p)| p.datatype.map(|d| sc.classes[d as usize].name.clone())).unwrap_or_default();
            format!("{} is not a value of {name}", local(&raw()))
        }
        Rule::WrongTarget => {
            let target = store.targets[f.prop as usize];
            let range = def().and_then(|(sc, p)| p.range.map(|r| sc.classes[r as usize].name.clone())).unwrap_or_default();
            format!("points to a {}, expected a {range}", class_name(target))
        }
        Rule::WrongClass => {
            let domain = def().map(|(sc, p)| sc.classes[p.domain as usize].name.clone()).unwrap_or_default();
            format!("defined for {domain}, which {} does not inherit from", class_name(f.res))
        }
        Rule::Duplicate => format!("set {} times in one description, at most one value allowed", f.extra),
        Rule::Abstract => format!("{} is abstract; use one of its concrete subclasses", class_name(f.res)),
        Rule::WrongProfile => {
            let file = store.frags[store.fragments(f.res).iter().copied().find(|&fi| store.frag_props(fi).contains(&(f.prop as usize))).unwrap_or(0) as usize].graph;
            let defined = def().map(|(_, p)| names(schema, p.profiles)).unwrap_or_default();
            format!("belongs to {defined} but is set in a {} file", names(schema, file_profiles[file as usize]))
        }
        Rule::WrongSide => match def() {
            Some((_, p)) if !p.inverse.is_empty() => format!("the standard writes this association as {}", local(&p.inverse)),
            _ => "the standard writes this association from the other side".to_string(),
        },
        Rule::UnknownClass => format!("class is not defined in {version}"),
        Rule::UnknownAttribute => format!("attribute is not defined in {version}"),
        Rule::External => String::new(),
    }
}

/// Check every object. Without a schema only dangling references can be found.
pub fn run(store: &Store, schema: Option<&Schema>, file_profiles: &[u16], res_profiles: &[u16], parts: [bool; 3]) -> Problems {
    let nsyms = store.syms.len();
    let sym_prop: Vec<u32> = store.syms.iter().map(|s| schema.and_then(|sc| sc.prop(s)).unwrap_or(NONE)).collect();
    let sym_class: Vec<u32> = store.syms.iter().map(|s| schema.and_then(|sc| sc.class(s)).unwrap_or(NONE)).collect();

    let mut prop_sym = vec![NONE; schema.map_or(0, |sc| sc.props.len())];
    for (sym, &p) in sym_prop.iter().enumerate() {
        if p != NONE {
            prop_sym[p as usize] = sym as u32;
        }
    }
    let expect: Vec<Expect> = schema.map_or(Vec::new(), |sc| {
        sc.props
            .iter()
            .map(|p| {
                if p.assoc {
                    return Expect::Ref(p.range.unwrap_or(NONE));
                }
                let Some(d) = p.datatype else { return Expect::Any };
                let c = &sc.classes[d as usize];
                let primitive = match c.kind {
                    ClassKind::Enum => return Expect::Enum(d),
                    ClassKind::Datatype => c.primitive.as_str(),
                    ClassKind::Primitive => c.name.as_str(),
                    _ => "",
                };
                match primitive {
                    "Float" | "Decimal" => Expect::Float,
                    "Integer" => Expect::Int,
                    "Boolean" => Expect::Bool,
                    _ => Expect::Any,
                }
            })
            .collect()
    });
    let enum_values: Vec<HashSet<&str>> = schema.map_or(Vec::new(), |sc| sc.classes.iter().map(|c| c.values.iter().map(|&v| local(&sc.values[v as usize].iri)).collect()).collect());

    let header = schema::profile_bits("header");
    let check = |res: u32, out: &mut Vec<Finding>| {
        let class_sym = store.class(res);
        let class = sym_class[class_sym as usize];
        let mut seen: Vec<u32> = Vec::new();
        if let Some(sc) = schema {
            if class == NONE {
                out.push(Finding { rule: Rule::UnknownClass, code: 0, res, prop: NONE, subject: class_sym, extra: 0, profiles: res_profiles[res as usize] });
            } else if sc.classes[class as usize].kind != ClassKind::Concrete {
                out.push(Finding { rule: Rule::Abstract, code: 0, res, prop: NONE, subject: class_sym, extra: 0, profiles: res_profiles[res as usize] });
            }
        }
        for &fi in store.fragments(res) {
            let file_bits = file_profiles[store.frags[fi as usize].graph as usize];
            let range = store.frag_props(fi);
            let first_seen = seen.len();
            for pi in range.clone() {
                let p = &store.props[pi];
                let sym = p.pred & SYM_MASK;
                let is_ref = p.pred & REF != 0;
                let local_ref = is_ref && p.pred & EXT == 0;
                let target = store.targets[pi];
                let mut add = |rule: Rule, extra: u32| out.push(Finding { rule, code: 0, res, prop: pi as u32, subject: sym, extra, profiles: file_bits });
                let Some(sc) = schema else {
                    if local_ref && target == NONE {
                        add(Rule::Dangling, 0);
                    }
                    continue;
                };
                let d = sym_prop[sym as usize];
                if d == NONE {
                    add(Rule::UnknownAttribute, 0);
                    if local_ref && target == NONE {
                        add(Rule::Dangling, 0);
                    }
                    continue;
                }
                let def = &sc.props[d as usize];
                seen.push(sym);
                if class != NONE && !is_a(sc, class, def.domain) {
                    add(Rule::WrongClass, 0);
                }
                // Header attributes are at home in every file.
                if (file_bits | def.profiles) & schema::OTHER == 0 && def.profiles & (file_bits | header) == 0 {
                    add(Rule::WrongProfile, 0);
                }
                if def.assoc && !def.used {
                    add(Rule::WrongSide, 0);
                }
                let text = || std::str::from_utf8(store.text(pi)).unwrap_or("").trim();
                match expect[d as usize] {
                    Expect::Ref(range_class) => {
                        if !is_ref {
                            add(Rule::BadValue, 0);
                        } else if local_ref && target == NONE {
                            add(Rule::Dangling, 0);
                        } else if local_ref && range_class != NONE {
                            let target_class = sym_class[store.class(target) as usize];
                            if target_class != NONE && !is_a(sc, target_class, range_class) {
                                add(Rule::WrongTarget, 0);
                            }
                        }
                    }
                    Expect::Enum(class) => {
                        if !is_ref {
                            add(Rule::BadValue, 0);
                        } else if !enum_values[class as usize].contains(local(text())) {
                            add(Rule::BadEnum, 0);
                        }
                    }
                    _ if is_ref => add(Rule::BadValue, 0),
                    Expect::Float => {
                        if text().parse::<f64>().is_err() {
                            add(Rule::BadValue, 0);
                        }
                    }
                    Expect::Int => {
                        if text().parse::<i64>().is_err() {
                            add(Rule::BadValue, 0);
                        }
                    }
                    Expect::Bool => {
                        if !matches!(text(), "true" | "false" | "1" | "0") {
                            add(Rule::BadValue, 0);
                        }
                    }
                    Expect::Any => {}
                }
            }
            // The same attribute twice in one description.
            let here = &mut seen[first_seen..];
            here.sort_unstable();
            for group in here.chunk_by(|a, b| a == b).filter(|g| g.len() > 1) {
                let def = &schema.unwrap().props[sym_prop[group[0] as usize] as usize];
                if def.mult_in(file_bits).ends_with("..1") {
                    let pi = range.clone().rfind(|&pi| store.props[pi].pred & SYM_MASK == group[0]).unwrap();
                    out.push(Finding { rule: Rule::Duplicate, code: 0, res, prop: pi as u32, subject: group[0], extra: group.len() as u32, profiles: file_bits });
                }
            }
        }
        let Some(sc) = schema else { return };
        if class == NONE {
            return;
        }
        let present = res_profiles[res as usize];
        let mut at = Some(class);
        let mut steps = 0;
        while let Some(c) = at.filter(|_| steps < 64) {
            for &d in &sc.classes[c as usize].props {
                let def = &sc.props[d as usize];
                // Where the profile of a file or of a schema part is unknown, nothing can be said to be due.
                let due = def.required_in() & present & !schema::OTHER;
                if due == 0 || (def.assoc && !def.used) || !parts[def.part as usize] {
                    continue;
                }
                let sym = prop_sym[d as usize];
                if sym == NONE || !seen.contains(&sym) {
                    let subject = if sym == NONE { nsyms as u32 + d } else { sym };
                    out.push(Finding { rule: Rule::MissingRequired, code: 0, res, prop: NONE, subject, extra: d, profiles: due });
                }
            }
            at = sc.classes[c as usize].parent;
            steps += 1;
        }
    };

    let findings: Vec<Finding> = (0..store.resource_count() as u32)
        .into_par_iter()
        .fold(Vec::new, |mut out, res| {
            check(res, &mut out);
            out
        })
        .reduce(Vec::new, |mut a, mut b| {
            a.append(&mut b);
            a
        });
    index(findings, Vec::new(), Vec::new())
}
