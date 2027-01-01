//! Changing what objects a model has: copying one, with or without what
//! belongs to it, deleting one, pointing a reference at another object, and
//! giving an object an attribute it does not set.
//!
//! These are changes to the model's tables (`ops`): fragments go in and out,
//! a fragment gets other properties, a reference another target. Nothing is
//! read or written for them; a file the model was loaded from is only put
//! together again, with the changes in place, when it is written or shown.
//! Each step keeps the change that takes it back, so that it can be undone
//! and redone like any other edit.
//!
//! What all steps come to is kept as well. From it the changed objects are
//! written as they were and as they are, and comparing the two is what lists
//! the changes and writes them as difference models.

// A step that fails hands the session back, so the error is as large as the result: boxing it would gain nothing.
#![allow(clippy::result_large_err)]

use crate::compare::{Comparison, DiffRow};
use crate::diff::{self, FileOut};
use crate::input::{Buf, Source};
use crate::names::{bare, file_name};
use crate::ops::{Delta, Rec, Step};
use crate::parse::{id_hash, Frag, Prop, ESC, EXT, NONE, REF, SYM_MASK};
use crate::stamp::new_uuid;
use crate::store::Store;
use crate::view::{local, Session, CONTAINMENT};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// Associations by which an object belongs to another, besides those the hierarchy shows; child side first.
const BELONGS: &[&str] = &[
    "SvVoltage.TopologicalNode",
    "SvInjection.TopologicalNode",
    "SvPowerFlow.Terminal",
    "SvStatus.ConductingEquipment",
    "SvTapStep.TapChanger",
    "SvShuntCompensatorSections.ShuntCompensator",
    "CurveData.Curve",
    "RatioTapChangerTablePoint.RatioTapChangerTable",
    "PhaseTapChangerTablePoint.PhaseTapChangerTable",
    "NonlinearShuntCompensatorPoint.NonlinearShuntCompensator",
    "RegularTimePoint.IntervalSchedule",
    "AnalogValue.Analog",
    "DiscreteValue.Discrete",
    "AccumulatorValue.Accumulator",
    "DiagramObject.IdentifiedObject",
    "DiagramObjectPoint.DiagramObject",
    "TieFlow.Terminal",
    "ControlAreaGeneratingUnit.GeneratingUnit",
];

/// What a structural change did, for the list of changes.
#[derive(Serialize, Default)]
pub struct StructureOut {
    pub added: Vec<DiffRow>,
    pub deleted: Vec<DiffRow>,
    /// Objects whose statements differ in the files themselves: references set or taken out.
    pub changed: Vec<DiffRow>,
}

/// What deleting an object would take with it.
#[derive(Serialize)]
pub struct DeletePlan {
    pub label: String,
    pub class: String,
    /// Objects that belong to it, by class, most first.
    pub owned: Vec<(String, usize)>,
    pub owned_total: usize,
    /// References to it from objects that stay; they are taken out with it.
    pub references: usize,
    /// The same when what belongs to it goes too.
    pub references_cascade: usize,
}

#[derive(Serialize)]
pub struct Candidate {
    pub res: u32,
    pub label: String,
    pub tag: String,
}

fn class(st: &Store, res: u32) -> &str {
    local(&st.syms[st.class(res) as usize])
}

fn owning(st: &Store) -> Vec<bool> {
    st.syms.iter().map(|s| CONTAINMENT.contains(&local(s)) || BELONGS.contains(&local(s))).collect()
}

/// `root` and everything that belongs to it, however deep; `root` first.
fn owned(st: &Store, root: u32) -> Vec<u32> {
    let owning = owning(st);
    let mut seen = HashSet::from([root]);
    let mut all = vec![root];
    let mut i = 0;
    while i < all.len() {
        for inc in st.incoming(all[i]) {
            let r = st.frag_res[inc.frag as usize];
            if owning[(inc.pred & SYM_MASK) as usize] && seen.insert(r) {
                all.push(r);
            }
        }
        i += 1;
    }
    all
}

/// The object `res` belongs to, if any: the first it points to by an owning association.
fn owner(st: &Store, res: u32) -> Option<u32> {
    let owning = owning(st);
    st.fragments(res).iter().flat_map(|&fi| st.frag_props(fi)).find_map(|pi| {
        let p = &st.props[pi];
        (p.pred & REF != 0 && p.pred & EXT == 0 && owning[(p.pred & SYM_MASK) as usize] && st.targets[pi] != NONE).then(|| st.targets[pi])
    })
}

/// Per graph that `only` lets through: what is not as it was loaded, compared with how it was.
/// With `values`, edited values count too.
fn compared(st: &Store, values: bool, only: impl Fn(usize) -> bool) -> Vec<(usize, Store, Comparison)> {
    (0..st.graphs.len())
        .filter(|&graph| only(graph))
        .filter_map(|graph| {
            let (was, is) = crate::codec::touched(st, graph, values)?;
            let name = &st.graphs[graph].name;
            let read = |data: Vec<u8>| crate::input::build(vec![Source { name: name.clone(), data: Buf::Owned(data) }]).ok().map(|b| b.0);
            let (before, now) = (read(was)?, read(is)?);
            let comparison = Comparison::new(&before, now, file_name(name).to_string());
            Some((graph, before, comparison))
        })
        .collect()
}

fn listing(st: &Store) -> (StructureOut, Vec<bool>) {
    let mut out = StructureOut::default();
    let mut touched = vec![false; st.graphs.len()];
    let mut seen: [HashSet<String>; 3] = Default::default();
    for (graph, before, c) in &compared(st, false, |_| true) {
        touched[*graph] = true;
        for (kind, (into, seen)) in ["added", "removed", "changed"].into_iter().zip([&mut out.added, &mut out.deleted, &mut out.changed].into_iter().zip(&mut seen)) {
            for mut row in c.rows(before, kind, None, 0, usize::MAX).rows {
                // The object as the model on show numbers it, where it still has it.
                row.res = st.lookup(row.id.as_bytes());
                if seen.insert(row.id.clone()) {
                    into.push(row);
                } else if let Some(first) = into.iter_mut().find(|r| r.id == row.id) {
                    first.values.extend(row.values);
                }
            }
        }
    }
    // An object gone from one graph and still in another is changed, not deleted.
    out.deleted.retain(|r| r.res.is_none());
    (out, touched)
}

fn recount(st: &mut Store) {
    let (l, touched) = listing(st);
    let moved = st.edits.props().into_iter().filter(|&p| st.props[p as usize].pred & (REF | EXT) == REF).count();
    let s = &mut st.edits.structure;
    (s.count, s.touched, s.moved) = (l.added.len() + l.deleted.len() + l.changed.len(), touched, moved);
}

/// Objects added and deleted and references changed since the model was loaded.
pub fn changes(s: &mut Session) -> StructureOut {
    listing(&s.store).0
}

/// The edits as difference models: one per loaded file that has changes.
/// `created` and `id` give each its `Model.created` and identifier.
pub fn difference_models(store: &Store, created: &str, mut id: impl FnMut() -> String) -> Vec<FileOut> {
    // Files that objects were added to or removed from are compared as a whole: values edited in them included.
    let mut out = Vec::new();
    for (graph, before, c) in compared(store, true, |g| store.edits.structure.touched(g)) {
        let source = file_name(&store.graphs[graph].name);
        let stem = source.rsplit_once('.').map_or(source, |(stem, _)| stem);
        let mut doc = c.difference_as(&before, &diff::header(store, graph, created), &id(), &format!("{stem}_DIFF.xml"));
        doc.source = source.to_string();
        out.push(doc);
    }
    out.extend(diff::difference_models(store, created, &mut id));
    out
}

/// Make a change to the model; with it comes the change that takes it back. On failure the model is as it was.
fn change(mut s: Session, delta: Delta) -> Result<(Session, Delta), (Session, String)> {
    let back = match s.store.apply(delta) {
        Ok(back) => back,
        Err(e) => return Err((s, e)),
    };
    recount(&mut s.store);
    let schema = s.schema.take();
    Ok((Session::with_schema(s.into_store(), schema), back))
}

/// Make a step of a change: apply it and remember how to take it back.
fn step(s: Session, delta: Delta, then: Option<Vec<u8>>, before: Option<Vec<u8>>) -> Result<Session, (Session, String)> {
    hinted(s, delta, then, before, Vec::new())
}

/// The same, with the prefixes asked for for namespaces a graph does not declare.
pub(crate) fn hinted(s: Session, delta: Delta, then: Option<Vec<u8>>, before: Option<Vec<u8>>, hint: Vec<((usize, String), String)>) -> Result<Session, (Session, String)> {
    if delta.is_empty() {
        return Err((s, "There is nothing to change".into()));
    }
    let (mut s, back) = change(s, delta)?;
    let e = &mut s.store.edits;
    e.forget_redo();
    let depth = e.depth();
    e.structure.undone.clear();
    e.structure.done.push(Step { delta: back, depth, then: before, before: then, hint });
    e.structure.hints();
    Ok(s)
}

/// Take the last structural step back, or make it again. Returns the object to show.
pub fn travel(mut s: Session, back: bool) -> Result<(Session, Option<u32>), (Session, String)> {
    let structure = &mut s.store.edits.structure;
    let Some(step) = (if back { structure.done.pop() } else { structure.undone.pop() }) else { return Err((s, "Nothing to step to".into())) };
    let (mut s, inverse) = match change(s, step.delta.clone()) {
        Ok(changed) => changed,
        Err((mut s, e)) => {
            let structure = &mut s.store.edits.structure;
            if back { &mut structure.done } else { &mut structure.undone }.push(step);
            return Err((s, e));
        }
    };
    let show = step.then.as_deref().and_then(|id| s.store.lookup(id));
    let structure = &mut s.store.edits.structure;
    let other = Step { delta: inverse, depth: step.depth, then: step.before, before: step.then, hint: step.hint };
    if back { &mut structure.undone } else { &mut structure.done }.push(other);
    structure.hints();
    Ok((s, show))
}

fn id_of(st: &Store, res: u32) -> Vec<u8> {
    st.id(res).to_vec()
}

fn count_by_class(st: &Store, objects: &[u32]) -> Vec<(String, usize)> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    objects.iter().for_each(|&r| *counts.entry(class(st, r)).or_default() += 1);
    let mut list: Vec<(String, usize)> = counts.into_iter().map(|(c, n)| (c.to_string(), n)).collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list
}

/// References to any of `gone` from objects that stay.
fn links_to(st: &Store, gone: &[u32]) -> Vec<usize> {
    let set: HashSet<u32> = gone.iter().copied().collect();
    let mut props = HashSet::new();
    for &x in gone {
        for inc in st.incoming(x) {
            if set.contains(&st.frag_res[inc.frag as usize]) {
                continue;
            }
            props.extend(st.frag_props(inc.frag).filter(|&pi| st.props[pi].pred & REF != 0 && st.props[pi].pred & EXT == 0 && st.targets[pi] == x));
        }
    }
    let mut props: Vec<usize> = props.into_iter().collect();
    props.sort_unstable();
    props
}

pub fn delete_plan(s: &Session, res: u32) -> DeletePlan {
    let st = &s.store;
    let all = owned(st, res);
    DeletePlan {
        label: s.label(res),
        class: class(st, res).to_string(),
        owned: count_by_class(st, &all[1..]),
        owned_total: all.len() - 1,
        references: links_to(st, &[res]).len(),
        references_cascade: links_to(st, &all).len(),
    }
}

/// Delete `res`, with `cascade` together with what belongs to it. References to what goes are taken out.
/// Returns the object to show: what it belonged to, if anything.
pub fn delete(s: Session, res: u32, cascade: bool) -> Result<(Session, Option<u32>), (Session, String)> {
    let st = &s.store;
    if class(st, res).ends_with("Model") {
        return Err((s, "The header of a file cannot be deleted".into()));
    }
    let gone = if cascade { owned(st, res) } else { vec![res] };
    let mut delta = Delta { remove: gone.iter().flat_map(|&r| st.fragments(r)).map(|&fi| st.frags[fi as usize].id_off).collect(), ..Default::default() };
    for links in links_to(st, &gone).chunk_by(|&a, &b| st.frag_of(a) == st.frag_of(b)) {
        let fi = st.frag_of(links[0]);
        let stay = st.frag_props(fi).filter(|pi| !links.contains(pi)).map(|pi| st.props[pi]).collect();
        delta.props.push((st.frags[fi as usize].id_off, stay));
    }
    let (show, was) = (owner(st, res).map(|o| id_of(st, o)), id_of(st, res));
    let s = step(s, delta, show.clone(), Some(was))?;
    let show = show.and_then(|id| s.store.lookup(&id));
    Ok((s, show))
}

/// An identifier for a copy: a new UUID where the model uses those, the old one with an ending otherwise.
fn fresh_id(st: &Store, old: &[u8], taken: &HashSet<Vec<u8>>) -> Vec<u8> {
    let hex = old.iter().filter(|b| b.is_ascii_hexdigit()).count();
    if hex == 32 && old.iter().all(|&b| b.is_ascii_hexdigit() || b == b'-') {
        let id = new_uuid();
        return if old.contains(&b'-') { id.into_bytes() } else { id.replace('-', "").into_bytes() };
    }
    (1..).map(|n| [old, format!("-copy{}", if n == 1 { String::new() } else { n.to_string() }).as_bytes()].concat()).find(|id| st.lookup(id).is_none() && !taken.contains(id)).unwrap()
}

/// Copy `res`, with `deep` together with what belongs to it. The copies get identifiers of their own and point at
/// each other where the originals did; the copy of `res` is called `name`. Returns the copy.
pub fn copy(mut s: Session, res: u32, deep: bool, name: &str) -> Result<(Session, Option<u32>), (Session, String)> {
    let st = &s.store;
    if class(st, res).ends_with("Model") {
        return Err((s, "The header of a file cannot be copied".into()));
    }
    let all = if deep { owned(st, res) } else { vec![res] };
    let mut taken = HashSet::new();
    let mut ids: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
    for &r in &all {
        let new = fresh_id(st, st.id(r), &taken);
        taken.insert(new.clone());
        ids.insert(id_of(st, r), new);
    }
    // The fragments to copy, in the order they stand in. A property is the original's unless it has to say something else:
    // name a copy, be the copy's own mRID or name, or carry a value the original was given.
    let mut pieces: Vec<(u32, bool)> = all.iter().flat_map(|&r| st.fragments(r).iter().map(move |&fi| (fi, r == res))).collect();
    pieces.sort_unstable();
    let mut plan = Vec::with_capacity(pieces.len());
    for (fi, root) in pieces {
        let f = st.frags[fi as usize];
        let props: Vec<(Prop, Option<Vec<u8>>)> = st
            .frag_props(fi)
            .map(|pi| {
                let p = st.props[pi];
                let given = st.edits.current(pi).map(|v| v.as_bytes().to_vec());
                let other = if p.pred & REF != 0 {
                    if p.pred & EXT == 0 {
                        ids.get(st.text(pi)).cloned().or(given)
                    } else {
                        given
                    }
                } else {
                    let value = st.value(pi);
                    match local(&st.syms[(p.pred & SYM_MASK) as usize]) {
                        "IdentifiedObject.mRID" if ids.contains_key(bare(&value).as_bytes()) => ids.get(bare(&value).as_bytes()).cloned(),
                        "IdentifiedObject.name" if root => Some(name.as_bytes().to_vec()),
                        _ => given,
                    }
                };
                (p, other)
            })
            .collect();
        // After the last of its graph.
        let after = st.graph_frags(f.graph as usize).last().map(|last| st.frags[last].id_off);
        plan.push((f, ids[st.bytes(f.id_off, f.id_len)].clone(), props, after));
    }
    let (new, was) = (ids[&id_of(st, res)].clone(), id_of(st, res));

    let st = &mut s.store;
    let mut delta = Delta::default();
    for (f, id, props, after) in plan {
        let (id_off, id_len) = st.append(&id);
        let props: Vec<Prop> = props
            .into_iter()
            .map(|(p, other)| match other {
                Some(text) => {
                    let (off, len) = st.append(&text);
                    Prop { pred: p.pred & !ESC, len, off }
                }
                None => p,
            })
            .collect();
        delta.add.push(Rec { frag: Frag { id_off, id_len, id_hash: id_hash(&id), ..f }, props, values: Vec::new(), after });
    }
    let s = step(s, delta, Some(new.clone()), Some(was))?;
    let show = s.store.lookup(&new);
    Ok((s, show))
}

/// Point the reference `prop` at `target` instead of what it names now.
pub fn set_reference(s: Session, prop: u32, target: u32) -> Result<(Session, Option<u32>), (Session, String)> {
    let st = &s.store;
    let Some(p) = st.props.get(prop as usize).filter(|p| p.pred & REF != 0 && p.pred & EXT == 0) else { return Err((s, "This is not a reference to an object".into())) };
    if target as usize >= st.resource_count() {
        return Err((s, "No such object".into()));
    }
    let id = st.id(target);
    if st.text(prop as usize) == id {
        return Err((s, "The reference points there already".into()));
    }
    let f = &st.frags[st.frag_of(prop as usize) as usize];
    // Pointed back at what it was loaded with, it is as loaded.
    let value = (st.bytes(p.off, p.len) != id).then(|| String::from_utf8_lossy(id).into_owned());
    let delta = Delta { values: vec![(f.id_off, prop - f.prop_start, value)], ..Default::default() };
    let owner = id_of(st, st.res_of(prop as usize));
    let s = step(s, delta, Some(owner.clone()), Some(owner.clone()))?;
    let show = s.store.lookup(&owner);
    Ok((s, show))
}

/// Give the object `res` an attribute it does not set yet, in the graph of the attribute's
/// profile where the object has a part in it. `value` is the text of a literal or the IRI of
/// an enumeration value; with `target` the attribute is a reference to that object. Where
/// the graph is a file that does not declare the attribute's namespace, it will be declared
/// as `prefix` if that is free.
pub fn add_attribute(mut s: Session, res: u32, iri: &str, value: &str, target: Option<u32>, prefix: &str) -> Result<(Session, Option<u32>), (Session, String)> {
    let st = &s.store;
    if res as usize >= st.resource_count() || target.is_some_and(|t| t as usize >= st.resource_count()) {
        return Err((s, "No such object".into()));
    }
    let Some((space, _)) = iri.rfind('#').map(|at| iri.split_at(at + 1)).filter(|(_, name)| !name.is_empty() && !name.contains(['<', '>', '"', ' ', ':'])) else {
        return Err((s, format!("{iri} does not name an attribute")));
    };
    let frags = st.fragments(res);
    if frags.iter().flat_map(|&fi| st.frag_props(fi)).any(|pi| st.syms[(st.props[pi].pred & SYM_MASK) as usize] == iri) {
        return Err((s, "The object sets this attribute already".into()));
    }
    let sprop = s.schema.as_ref().and_then(|sc| sc.prop(iri).map(|p| (sc, &sc.props[p as usize])));
    let enumerated = sprop.is_some_and(|(sc, p)| !p.assoc && p.datatype.or(p.range).is_some_and(|d| sc.classes[d as usize].kind == crate::schema::ClassKind::Enum));
    if target.is_none() && (sprop.is_some_and(|(_, p)| p.assoc) || (enumerated && (value.is_empty() || value.contains(['<', '>', '"', ' '])))) {
        return Err((s, if enumerated { format!("\"{value}\" is not a value an enumeration can take") } else { "An association takes an object".into() }));
    }
    if let Some(fault) = target.is_none().then(|| s.schema.as_ref().and_then(|sc| sc.value_fault(iri, value))).flatten() {
        return Err((s, fault));
    }
    // The object as the graph of the attribute's profile has it; failing that, as it is defined.
    let wanted = sprop.map_or(0, |(_, p)| p.profiles);
    let fi = frags.iter().copied().find(|&fi| s.file_profiles[st.frags[fi as usize].graph as usize] & wanted != 0).unwrap_or(frags[0]);
    let f = st.frags[fi as usize];
    let (flags, text) = match target {
        Some(t) => (REF, st.id(t).to_vec()),
        None if enumerated => (REF | EXT, value.as_bytes().to_vec()),
        None => (0, value.as_bytes().to_vec()),
    };
    let mut props = st.props[st.frag_props(fi)].to_vec();
    let owner = id_of(st, res);

    let st = &mut s.store;
    let (off, len) = st.append(&text);
    props.push(Prop { pred: st.sym(iri) | flags, len, off });
    let hint = (!prefix.is_empty() && prefix.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then(|| ((f.graph as usize, space.to_string()), prefix.to_string())).into_iter().collect();
    let delta = Delta { props: vec![(f.id_off, props)], ..Default::default() };
    let s = hinted(s, delta, Some(owner.clone()), Some(owner.clone()), hint)?;
    let show = s.store.lookup(&owner);
    Ok((s, show))
}

/// The classes an association of the schema may point at: its range and what inherits from it.
fn range_names(schema: &crate::schema::Schema, range: u32) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut todo = vec![range];
    while let Some(c) = todo.pop() {
        if names.insert(schema.classes[c as usize].name.clone()) {
            todo.extend(&schema.classes[c as usize].subs);
        }
    }
    names
}

/// Objects an association that is not set yet may point at, by the association's IRI.
pub fn candidates_for(s: &Session, iri: &str, query: &str, limit: usize) -> Vec<Candidate> {
    let allowed = s.schema.as_ref().and_then(|sc| Some(range_names(sc, sc.props[sc.prop(iri)? as usize].range?)));
    pick(s, allowed, query, limit)
}

/// Objects the reference `prop` may point at: of the class the schema gives the association, or of the class of
/// what it points at now; narrowed by `query`, at most `limit` of them.
pub fn candidates(s: &Session, prop: u32, query: &str, limit: usize) -> Vec<Candidate> {
    let st = &s.store;
    let Some(p) = st.props.get(prop as usize) else { return Vec::new() };
    let mut allowed: Option<HashSet<String>> = None;
    if let Some((schema, range)) = s.schema.as_ref().and_then(|sc| Some((sc, sc.props[sc.prop(&st.syms[(p.pred & SYM_MASK) as usize])? as usize].range?))) {
        allowed = Some(range_names(schema, range));
    } else if st.targets[prop as usize] != NONE {
        allowed = Some(HashSet::from([class(st, st.targets[prop as usize]).to_string()]));
    }
    pick(s, allowed, query, limit)
}

fn pick(s: &Session, allowed: Option<HashSet<String>>, query: &str, limit: usize) -> Vec<Candidate> {
    let st = &s.store;
    let fits = |r: u32| allowed.as_ref().is_none_or(|a| a.contains(class(st, r)));
    let query = query.trim();
    let mut found: Vec<u32> = if query.is_empty() {
        (0..st.resource_count() as u32).filter(|&r| fits(r)).take(limit * 4).collect()
    } else {
        st.search(query, usize::MAX).1.into_iter().filter(|&r| fits(r)).take(limit * 4).collect()
    };
    found.sort_by_cached_key(|&r| s.label(r).to_lowercase());
    found.truncate(limit);
    found.into_iter().map(|r| Candidate { res: r, label: s.label(r), tag: class(st, r).to_string() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{prop, store};

    const HEAD: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
"##;
    const EQ: &str = r##"  <cim:Substation rdf:ID="_s1"><cim:IdentifiedObject.name>North</cim:IdentifiedObject.name></cim:Substation>
  <cim:Substation rdf:ID="_s2"><cim:IdentifiedObject.name>South</cim:IdentifiedObject.name></cim:Substation>
  <cim:VoltageLevel rdf:ID="_v1">
    <cim:IdentifiedObject.name>380</cim:IdentifiedObject.name>
    <cim:VoltageLevel.Substation rdf:resource="#_s1"/>
  </cim:VoltageLevel>
  <cim:Breaker rdf:ID="_b1">
    <cim:IdentifiedObject.mRID>b1</cim:IdentifiedObject.mRID>
    <cim:IdentifiedObject.name>Q0</cim:IdentifiedObject.name>
    <cim:Equipment.EquipmentContainer rdf:resource="#_v1"/>
  </cim:Breaker>
  <cim:Terminal rdf:ID="_t1">
    <cim:IdentifiedObject.name>T1</cim:IdentifiedObject.name>
    <cim:Terminal.ConductingEquipment rdf:resource="#_b1"/>
  </cim:Terminal>
  <cim:RegulatingControl rdf:ID="_rc">
    <cim:IdentifiedObject.name>RC</cim:IdentifiedObject.name>
    <cim:RegulatingControl.Terminal rdf:resource="#_t1"/>
  </cim:RegulatingControl>
"##;
    const SSH: &str = "  <cim:Breaker rdf:about=\"#_b1\"><cim:Switch.open>false</cim:Switch.open></cim:Breaker>\n";

    fn session() -> Session {
        Session::new(store(&[("m_EQ.xml", &format!("{HEAD}{EQ}</rdf:RDF>\n")), ("m_SSH.xml", &format!("{HEAD}{SSH}</rdf:RDF>\n"))]))
    }

    fn ok<T>(r: Result<T, (Session, String)>) -> T {
        r.map_err(|(_, e)| e).unwrap()
    }

    #[test]
    fn an_attribute_is_added_where_the_object_stands() {
        let text = |s: &Session, file: usize| String::from_utf8_lossy(&crate::codec::render(&s.store, file)).into_owned();
        let s = session();
        let before = text(&s, 0);
        let b1 = s.store.lookup(b"b1").unwrap();
        let v1 = s.store.lookup(b"v1").unwrap();
        let s1 = s.store.lookup(b"s1").unwrap();

        // A literal goes below the attributes there are, indented like them, and is escaped.
        let (s, shown) = ok(add_attribute(s, b1, "http://iec.ch/TC57/2013/CIM-schema-cim16#IdentifiedObject.description", "a < b", None, ""));
        assert!(
            text(&s, 0).contains("    <cim:Equipment.EquipmentContainer rdf:resource=\"#_v1\"/>\n    <cim:IdentifiedObject.description>a &lt; b</cim:IdentifiedObject.description>\n  </cim:Breaker>")
        );
        let b1 = shown.unwrap();
        assert_eq!(s.store.id(b1), b"b1");
        assert_eq!(s.store.edit_state().changes, 1);
        // Set once, it is a value like any other and cannot be added again.
        let (s, e) = add_attribute(s, b1, "http://iec.ch/TC57/2013/CIM-schema-cim16#IdentifiedObject.description", "x", None, "").err().unwrap();
        assert_eq!(e, "The object sets this attribute already");

        // A namespace the file does not know is declared on its root, under the prefix asked for.
        let at = s.store.lookup(b"b1").unwrap();
        let (s, _) = ok(add_attribute(s, at, "http://example.org/ext#IdentifiedObject.foobar", "1", None, "ext"));
        assert!(text(&s, 0).contains("xmlns:cim=\"http://iec.ch/TC57/2013/CIM-schema-cim16#\" xmlns:ext=\"http://example.org/ext#\">"));
        assert!(text(&s, 0).contains("    <ext:IdentifiedObject.foobar>1</ext:IdentifiedObject.foobar>\n  </cim:Breaker>"));
        // The next one finds it declared.
        let at = s.store.lookup(b"v1").unwrap();
        let (s, _) = ok(add_attribute(s, at, "http://example.org/ext#IdentifiedObject.foobar", "2", None, "other"));
        assert_eq!(text(&s, 0).matches("xmlns:ext").count(), 1);
        assert!(text(&s, 0).contains("<ext:IdentifiedObject.foobar>2</ext:IdentifiedObject.foobar>\n  </cim:VoltageLevel>"));

        // A reference names the object as the file names objects; an object on one line keeps its line.
        let (at, to) = (s.store.lookup(b"s1").unwrap(), s.store.lookup(b"s2").unwrap());
        let (s, _) = ok(add_attribute(s, at, "http://example.org/ext#Substation.Twin", "", Some(to), "ext"));
        assert!(text(&s, 0).contains("North</cim:IdentifiedObject.name><ext:Substation.Twin rdf:resource=\"#_s2\"/></cim:Substation>"));
        let twin = prop(&s.store, "s1", "Substation.Twin");
        assert_eq!(s.store.targets[twin as usize], s.store.lookup(b"s2").unwrap());

        // Each is a step of its own, and all of them taken back leave the file as it was.
        let mut s = s;
        for _ in 0..4 {
            s = ok(travel(s, true)).0;
        }
        assert_eq!(text(&s, 0), before);
        assert_eq!(s.store.edit_state().changes, 0);
        let _ = (v1, s1);
    }

    fn ids(st: &Store) -> Vec<String> {
        let mut all: Vec<String> = (0..st.resource_count() as u32).map(|r| String::from_utf8_lossy(st.id(r)).into_owned()).collect();
        all.sort();
        all
    }

    fn text(st: &Store, file: usize) -> String {
        String::from_utf8_lossy(&crate::codec::render(st, file)).into_owned()
    }

    #[test]
    fn an_object_is_deleted_with_what_belongs_to_it_and_comes_back() {
        let mut s = session();
        let before = (text(&s.store, 0), text(&s.store, 1));
        // A value given to the breaker before it goes is there again when it returns.
        s.store.set(vec![(prop(&s.store, "b1", ".name"), "Q9".to_string())]).unwrap();
        let b1 = s.store.lookup(b"b1").unwrap();
        let plan = delete_plan(&s, b1);
        assert_eq!((plan.owned, plan.references, plan.references_cascade), (vec![("Terminal".to_string(), 1)], 1, 1));

        let (mut s, show) = ok(delete(s, b1, true));
        assert_eq!(ids(&s.store), ["rc", "s1", "s2", "v1"]);
        assert_eq!(show, s.store.lookup(b"v1"));
        // The control keeps its name and loses the reference to the terminal that went.
        assert!(text(&s.store, 0).contains("<cim:IdentifiedObject.name>RC</cim:IdentifiedObject.name>\n  </cim:RegulatingControl>"));
        assert_eq!(text(&s.store, 1), format!("{HEAD}</rdf:RDF>\n"));
        assert_eq!(s.store.dangling(), 0);
        let state = s.store.edit_state();
        assert_eq!((state.changes, state.can_undo, state.can_redo), (3, true, false));
        let list = changes(&mut s);
        assert_eq!((list.added.len(), list.deleted.len(), list.changed.len()), (0, 2, 1));
        assert_eq!(list.changed[0].values[0].attribute, "RegulatingControl.Terminal");

        let (s, show) = ok(travel(s, true));
        assert_eq!(show, s.store.lookup(b"b1"));
        assert_eq!(text(&s.store, 1), before.1);
        assert_eq!(text(&s.store, 0), before.0.replace(">Q0<", ">Q9<"));
        assert!(s.store.edit_state().can_redo);
        let (s, _) = ok(travel(s, false));
        assert_eq!(ids(&s.store), ["rc", "s1", "s2", "v1"]);
    }

    #[test]
    fn a_copy_has_identifiers_of_its_own_and_keeps_its_values_edited_or_not() {
        let mut s = session();
        let b1 = s.store.lookup(b"b1").unwrap();
        let open = s.store.fragments(b1).iter().flat_map(|&fi| s.store.frag_props(fi)).find(|&pi| s.store.syms[(s.store.props[pi].pred & SYM_MASK) as usize].ends_with("Switch.open")).unwrap();
        s.store.set(vec![(open as u32, "true".to_string())]).unwrap();
        let v1 = s.store.lookup(b"v1").unwrap();
        let (mut s, show) = ok(copy(s, v1, true, "380 copy"));
        let st = &s.store;
        assert_eq!(ids(st), ["b1", "b1-copy", "rc", "s1", "s2", "t1", "t1-copy", "v1", "v1-copy"]);
        let copy_res = st.lookup(b"v1-copy").unwrap();
        assert_eq!(show, Some(copy_res));
        assert_eq!(st.literal(copy_res, ".name").as_deref(), Some("380 copy"));
        let breaker = st.lookup(b"b1-copy").unwrap();
        // The copy stands in the copied voltage level, has its own mRID, and took the edited value along.
        assert_eq!(st.literal(breaker, ".mRID").as_deref(), Some("b1-copy"));
        assert_eq!(st.literal(breaker, "Switch.open").as_deref(), Some("true"));
        assert_eq!(st.literal(breaker, ".name").as_deref(), Some("Q0"));
        assert!(text(st, 0).contains("<cim:Equipment.EquipmentContainer rdf:resource=\"#_v1-copy\"/>"));
        assert!(text(st, 0).contains("<cim:Terminal.ConductingEquipment rdf:resource=\"#_b1-copy\"/>"));
        // The copies stand at the end of the file, indented as the originals; the substation is the original's.
        assert!(text(st, 0).ends_with("    <cim:Terminal.ConductingEquipment rdf:resource=\"#_b1-copy\"/>\n  </cim:Terminal>\n</rdf:RDF>\n"));
        assert!(text(st, 0)
            .contains("  <cim:VoltageLevel rdf:ID=\"_v1-copy\">\n    <cim:IdentifiedObject.name>380 copy</cim:IdentifiedObject.name>\n    <cim:VoltageLevel.Substation rdf:resource=\"#_s1\"/>"));
        assert_eq!(st.dangling(), 0);
        // The edit made before is still an edit of the original, and still the first thing to take back after the copy.
        assert_eq!(st.literal(st.lookup(b"b1").unwrap(), "Switch.open").as_deref(), Some("true"));
        assert_eq!(st.edit_state().changes, 1 + 3);
        assert!(st.edits.structure.next(true, st.edits.depth()));
        assert_eq!(changes(&mut s).added.len(), 3);
        let (s, _) = ok(travel(s, true));
        assert_eq!(ids(&s.store), ["b1", "rc", "s1", "s2", "t1", "v1"]);
        assert_eq!(s.store.edit_state().changes, 1);
        assert!(!s.store.edits.structure.touched(0));
    }

    #[test]
    fn a_reference_is_pointed_elsewhere_and_written_as_a_difference() {
        let s = session();
        let st = &s.store;
        let at = prop(st, "v1", "VoltageLevel.Substation");
        let found = candidates(&s, at, "", 10);
        assert_eq!(found.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["North", "South"]);
        let s2 = st.lookup(b"s2").unwrap();
        let (mut s, show) = ok(set_reference(s, at, s2));
        assert_eq!(show, s.store.lookup(b"v1"));
        assert!(text(&s.store, 0).contains("<cim:VoltageLevel.Substation rdf:resource=\"#_s2\"/>"));
        let list = changes(&mut s);
        let v = &list.changed[0].values[0];
        assert_eq!((v.attribute.as_str(), v.here.as_deref(), v.there.as_deref()), ("VoltageLevel.Substation", Some("North"), Some("South")));

        s.store.set(vec![(prop(&s.store, "v1", ".name"), "400".to_string())]).unwrap();
        let docs = difference_models(&s.store, "2026-01-01T00:00:00Z", || "d".to_string());
        assert_eq!(docs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["m_EQ_DIFF.xml"]);
        let d = diff::parse(&docs[0].text).unwrap();
        let said = |stmts: &[diff::Stmt]| stmts.iter().map(|s| format!("{} {}", s.subject, local(&s.pred))).collect::<Vec<_>>();
        assert_eq!(said(&d.reverse), ["v1 IdentifiedObject.name", "v1 VoltageLevel.Substation"]);
        assert_eq!(said(&d.forward), ["v1 IdentifiedObject.name", "v1 VoltageLevel.Substation"]);
        let files = crate::codec::edited_files(&s.store);
        assert_eq!(files.len(), 1);
        assert!(String::from_utf8_lossy(&files[0].1).contains(">400<"));
    }

    /// The same kind of model as `session`, put together instead of read.
    fn made() -> Session {
        use crate::build::GraphBuilder;
        const CIM: &str = "http://iec.ch/TC57/2013/CIM-schema-cim16#";
        let mut b = GraphBuilder::new("made_EQ.xml");
        let sym = |b: &mut GraphBuilder, name: &str| b.sym(&format!("{CIM}{name}"));
        let (name, substation, level, breaker) = (sym(&mut b, "IdentifiedObject.name"), sym(&mut b, "Substation"), sym(&mut b, "VoltageLevel"), sym(&mut b, "Breaker"));
        let (of, container) = (sym(&mut b, "VoltageLevel.Substation"), sym(&mut b, "Equipment.EquipmentContainer"));
        for (id, called) in [("s1", "North"), ("s2", "South")] {
            b.object(substation, id);
            b.literal(name, called);
        }
        b.object(level, "v1");
        b.literal(name, "380");
        b.reference(of, "s1");
        b.object(breaker, "b1");
        b.literal(name, "Q0");
        b.reference(container, "v1");
        Session::new(Store::build_from(vec![b.finish().into()]).unwrap().0)
    }

    #[test]
    fn a_model_that_was_never_a_file_is_changed_the_same_way() {
        let s = made();
        let loaded = text(&s.store, 0);
        let at = prop(&s.store, "v1", "VoltageLevel.Substation");
        let s2 = s.store.lookup(b"s2").unwrap();
        let (s, _) = ok(set_reference(s, at, s2));
        assert_eq!(s.store.incoming(s.store.lookup(b"s2").unwrap()).len(), 1);
        let b1 = s.store.lookup(b"b1").unwrap();
        let (s, _) = ok(add_attribute(s, b1, "http://example.org/ext#Breaker.note", "a < b", None, "x"));
        let v1 = s.store.lookup(b"v1").unwrap();
        let (s, _) = ok(copy(s, v1, true, "380 copy"));
        let s1 = s.store.lookup(b"s1").unwrap();
        let (mut s, _) = ok(delete(s, s1, false));
        assert_eq!(ids(&s.store), ["b1", "b1-copy", "s2", "v1", "v1-copy"]);
        assert_eq!(s.store.dangling(), 0);

        let list = changes(&mut s);
        let rows = |rows: &[DiffRow]| rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            (rows(&list.added), rows(&list.deleted), rows(&list.changed)),
            (vec!["b1-copy".to_string(), "v1-copy".to_string()], vec!["s1".to_string()], vec!["b1".to_string(), "v1".to_string()])
        );
        assert_eq!(s.store.edit_state().changes, 5);

        // Written, it reads as the model it is; the copy stands after what was there.
        let now = text(&s.store, 0);
        assert!(now.contains("<x:Breaker.note>a &lt; b</x:Breaker.note>"));
        assert!(now.contains("  <cim:VoltageLevel rdf:ID=\"_v1-copy\">\n    <cim:IdentifiedObject.name>380 copy</cim:IdentifiedObject.name>\n    <cim:VoltageLevel.Substation rdf:resource=\"#_s2\"/>"));
        assert!(now.find("rdf:ID=\"_b1\"").unwrap() < now.find("rdf:ID=\"_v1-copy\"").unwrap());
        let read = store(&[("made_EQ.xml", &now)]);
        assert_eq!((ids(&read), read.dangling()), (ids(&s.store), 0));

        // As a difference: what went and what came.
        let docs = difference_models(&s.store, "2026-01-01T00:00:00Z", || "d".to_string());
        let d = diff::parse(&docs[0].text).unwrap();
        assert!(d.reverse.iter().any(|x| x.subject == "s1") && d.forward.iter().all(|x| x.subject != "s1"));
        assert!(d.forward.iter().any(|x| x.subject == "b1" && x.pred.ends_with("Breaker.note")));
        assert!(d.forward.iter().any(|x| x.subject == "b1-copy" && x.pred.ends_with("Equipment.EquipmentContainer") && x.value == diff::Value::Resource("#_v1-copy".into())));

        // Every step taken back, it is what was loaded; made again, what it was.
        let mut s = s;
        for _ in 0..4 {
            s = ok(travel(s, true)).0;
        }
        assert_eq!(text(&s.store, 0), loaded);
        assert_eq!(s.store.edit_state().changes, 0);
        for _ in 0..4 {
            s = ok(travel(s, false)).0;
        }
        assert_eq!(text(&s.store, 0), now);
    }

    #[test]
    fn values_and_steps_keep_their_order_through_changes_of_structure() {
        let mut s = session();
        // A value, a deletion that takes the property along, another value: each comes back in turn.
        s.store.set(vec![(prop(&s.store, "t1", ".name"), "T9".to_string())]).unwrap();
        let t1 = s.store.lookup(b"t1").unwrap();
        let (mut s, _) = ok(delete(s, t1, false));
        s.store.set(vec![(prop(&s.store, "rc", ".name"), "RC2".to_string())]).unwrap();
        assert!(!s.store.edits.structure.next(true, s.store.edits.depth()));
        s.store.undo();
        assert!(s.store.edits.structure.next(true, s.store.edits.depth()));
        let (s, _) = ok(travel(s, true));
        assert_eq!(s.store.literal(s.store.lookup(b"t1").unwrap(), ".name").as_deref(), Some("T9"));
        assert_eq!(text(&s.store, 0), format!("{HEAD}{EQ}</rdf:RDF>\n").replace(">T1<", ">T9<"));
    }
}
