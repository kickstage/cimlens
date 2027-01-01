//! CIMXML out of the store.
//!
//! A graph that was read from a file is written as that file with what
//! changed put in place, every other byte as it was. A graph that was put
//! together has no text to go by and is written afresh.

pub mod rdfxml;
#[doc(hidden)]
pub mod text;
pub mod write;

use crate::names::file_name;
use crate::parse::{EXT, NONE, REF};
use crate::store::Store;
use rdfxml::Spaces;
use std::collections::BTreeSet;
use text::Text;
use write::Mode;

/// One graph as CIMXML, as the model stands now.
pub fn render(store: &Store, graph: usize) -> Vec<u8> {
    match Text::new(store, graph, Mode::Now) {
        Some(text) => text.render(),
        None if store.graphs[graph].is_text() => store.graphs[graph].data.to_vec(),
        None => write::graph(store, graph, &|_| true),
    }
}

/// Whether what `render` gives for the graph differs from what was loaded. A graph
/// that was put together was never written, so it always does.
pub fn changed(store: &Store, graph: usize) -> bool {
    !store.graphs[graph].is_text() || store.edits.structure.touched(graph) || store.edits.props().iter().any(|&p| store.prop_graph(p as usize) == graph)
}

/// The loaded files that have changes, with what changed in place and every other byte as it was.
pub fn edited_files(store: &Store) -> Vec<(String, Vec<u8>)> {
    (0..store.graphs.len()).filter(|&g| store.graphs[g].is_text() && changed(store, g)).map(|file| (file_name(&store.graphs[file].name).to_string(), render(store, file))).collect()
}

/// The fragments of a graph that are not what they were loaded as: those that went, and those
/// that are there now, new or with other properties, references or (with `values`) values.
/// With them come the objects they refer to in the graph, so that those can be called by name.
/// Returned as two documents: how they were, and how they are.
#[doc(hidden)]
pub fn touched(st: &Store, graph: usize, values: bool) -> Option<(Vec<u8>, Vec<u8>)> {
    let net = &st.edits.structure.net;
    let run = st.graph_frags(graph);
    let moved = |p: u32| st.props[p as usize].pred & (REF | EXT) == REF;
    let mut both: BTreeSet<usize> = st.edits.props().into_iter().filter(|&p| values || moved(p)).map(|p| st.frag_of(p as usize) as usize).filter(|fi| run.contains(fi)).collect();
    let mut added = BTreeSet::new();
    if !net.changed.is_empty() || !net.added.is_empty() {
        for fi in run.clone() {
            let key = st.frags[fi].id_off;
            if net.added.contains(&key) {
                added.insert(fi);
            } else if net.changed.contains_key(&key) {
                both.insert(fi);
            }
        }
    }
    both.retain(|fi| !added.contains(fi));
    let mut removed: Vec<_> = net.removed.values().filter(|r| r.frag.graph as usize == graph).collect();
    removed.sort_by_key(|r| r.frag.id_off);
    if both.is_empty() && added.is_empty() && removed.is_empty() {
        return None;
    }

    // What they refer to, before and now.
    let mut named = BTreeSet::new();
    let mut name = |res: u32| {
        if let Some(&fi) = st.fragments(res).iter().find(|&&fi| st.frags[fi as usize].graph as usize == graph) {
            named.insert(fi as usize);
        }
    };
    let noted = |props: &[crate::parse::Prop]| props.iter().filter(|p| p.pred & (REF | EXT) == REF).filter_map(|p| st.lookup(st.bytes(p.off, p.len))).collect::<Vec<u32>>();
    let mut targets: Vec<u32> = Vec::new();
    for &fi in both.iter().chain(&added) {
        let own = st.frag_props(fi as u32);
        targets.extend(own.clone().map(|pi| st.targets[pi]).filter(|&t| t != NONE));
        // One that was pointed elsewhere named another before.
        targets.extend(noted(&st.props[own]));
        if let Some(loaded) = net.changed.get(&st.frags[fi].id_off) {
            targets.extend(noted(loaded));
        }
    }
    for rec in &removed {
        targets.extend(noted(net.changed.get(&rec.frag.id_off).unwrap_or(&rec.props)));
    }
    targets.into_iter().for_each(&mut name);
    named.retain(|fi| !both.contains(fi) && !added.contains(fi));

    let mode = if values { Mode::Now } else { Mode::Placed };
    if let Some(mut text) = Text::new(st, graph, mode) {
        let join = |head: &[u8], parts: Vec<&[u8]>, close: &[u8]| {
            let mut out = head.to_vec();
            for part in parts {
                out.extend_from_slice(part);
                out.push(b'\n');
            }
            out.extend_from_slice(close);
            out
        };
        let same: Vec<&[u8]> = named.iter().filter_map(|&fi| text.loaded(&st.frags[fi])).collect();
        let before: Vec<&[u8]> = both.iter().filter_map(|&fi| text.loaded(&st.frags[fi])).chain(removed.iter().filter_map(|r| text.loaded(&r.frag))).chain(same.iter().copied()).collect();
        let was = join(&text.head(), before, text.close());
        let now: Vec<Vec<u8>> = both.iter().chain(&added).filter_map(|&fi| Some(text.element(fi)?.1)).collect();
        let is = join(&text.head(), now.iter().map(|n| &n[..]).chain(same.iter().copied()).collect(), text.close());
        return Some((was, is));
    }

    let document = |now: bool| {
        let mut spaces = Spaces::default();
        let mut body = String::new();
        let mut names = |iri: &str| spaces.name(iri);
        for &fi in &both {
            let f = &st.frags[fi];
            match net.changed.get(&f.id_off).filter(|_| !now) {
                Some(loaded) => write::element(st, f, loaded, 0, Mode::Noted, &mut names, "rdf", "  ", &mut body),
                None => write::fragment(st, fi, if now { mode } else { Mode::Noted }, &mut names, "  ", &mut body),
            }
        }
        if now {
            added.iter().for_each(|&fi| write::fragment(st, fi, mode, &mut names, "  ", &mut body));
        } else {
            for rec in &removed {
                write::element(st, &rec.frag, net.changed.get(&rec.frag.id_off).unwrap_or(&rec.props), 0, Mode::Noted, &mut names, "rdf", "  ", &mut body);
            }
        }
        named.iter().for_each(|&fi| write::fragment(st, fi, Mode::Noted, &mut names, "  ", &mut body));
        write::document(&body, &spaces)
    };
    Some((document(false), document(true)))
}
