//! Changes to what a model is made of: fragments taken out and put in, the
//! properties of a fragment exchanged for others, references pointed
//! elsewhere. A change rewrites the tables and what follows from them; no
//! text is read or written. Applying one gives the change that takes it
//! back.
//!
//! A fragment is named by where its identifier stands, which no two share
//! and which stays what it is however the tables are renumbered.

use crate::parse::{Frag, Prop, NONE};
use crate::store::Store;
use std::collections::{HashMap, HashSet};

/// The name of a fragment: `Frag::id_off`.
pub type Key = u64;

/// A fragment as it was noted down, to be put in.
#[derive(Clone)]
pub struct Rec {
    pub frag: Frag,
    pub props: Vec<Prop>,
    /// Values its properties have in place of their own, by place among them.
    pub values: Vec<(u32, String)>,
    /// The fragment it stands after; none for the first of its graph.
    pub after: Option<Key>,
}

#[derive(Clone, Default)]
pub struct Delta {
    pub remove: Vec<Key>,
    pub add: Vec<Rec>,
    /// Fragments that get other properties.
    pub props: Vec<(Key, Vec<Prop>)>,
    /// A value in place of a property's own, or its own again: by fragment and place among its properties once those are exchanged.
    pub values: Vec<(Key, u32, Option<String>)>,
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        self.remove.is_empty() && self.add.is_empty() && self.props.is_empty() && self.values.is_empty()
    }
}

/// What all changes so far come to, against the model as it was loaded.
#[derive(Default)]
pub struct Net {
    pub removed: HashMap<Key, Rec>,
    pub added: HashSet<Key>,
    /// The properties as loaded of fragments that have others now.
    pub changed: HashMap<Key, Vec<Prop>>,
}

pub fn same(a: &Prop, b: &Prop) -> bool {
    a.pred == b.pred && a.off == b.off && a.len == b.len
}

struct Tables<'a> {
    frags: Vec<Frag>,
    props: Vec<Prop>,
    values: Vec<(u32, String)>,
    added: Vec<Key>,
    wanted: &'a HashSet<Key>,
    at: HashMap<Key, u32>,
}

impl Tables<'_> {
    fn add(&mut self, rec: Rec, net: &mut Net) {
        let start = self.props.len() as u32;
        let key = rec.frag.id_off;
        self.props.extend_from_slice(&rec.props);
        self.frags.push(Frag { prop_start: start, prop_len: rec.props.len() as u32, ..rec.frag });
        self.values.extend(rec.values.into_iter().map(|(i, v)| (start + i, v)));
        self.added.push(key);
        if self.wanted.contains(&key) {
            self.at.insert(key, start);
        }
        if net.removed.remove(&key).is_none() {
            net.added.insert(key);
        }
    }
}

impl Store {
    /// Make a change. Returns the one that takes it back; on failure nothing has changed.
    pub fn apply(&mut self, delta: Delta) -> Result<Delta, String> {
        let remove: HashSet<Key> = delta.remove.iter().copied().collect();
        let mut lists: HashMap<Key, Vec<Prop>> = delta.props.into_iter().collect();
        let mut anchored: HashMap<Key, Vec<Rec>> = HashMap::new();
        let mut first = Vec::new();
        let extra: usize = delta.add.iter().map(|r| r.props.len()).sum::<usize>() + lists.values().map(Vec::len).sum::<usize>();
        let n_add = delta.add.len();
        for rec in delta.add {
            match rec.after {
                Some(key) => anchored.entry(key).or_default().push(rec),
                None => first.push(rec),
            }
        }
        // Everything the change names has to be there, and nothing is put after what goes.
        let named = self.frags.iter().filter(|f| remove.contains(&f.id_off) || lists.contains_key(&f.id_off)).count();
        let anchors = self.frags.iter().filter(|f| anchored.contains_key(&f.id_off) && !remove.contains(&f.id_off)).count();
        if named != remove.len() + lists.len() || anchors != anchored.len() || remove.iter().any(|k| lists.contains_key(k)) {
            return Err("The change does not fit the model as it is now".into());
        }
        first.sort_by_key(|r| r.frag.graph);
        let mut first = first.into_iter().peekable();

        let wanted: HashSet<Key> = delta.values.iter().map(|v| v.0).collect();
        let mut edits = std::mem::take(&mut self.edits);
        let mut net = std::mem::take(&mut edits.structure.net);
        let (old_frags, old_props) = (std::mem::take(&mut self.frags), std::mem::take(&mut self.props));
        let mut t = Tables {
            frags: Vec::with_capacity(old_frags.len() + n_add),
            props: Vec::with_capacity(old_props.len() + extra),
            values: Vec::new(),
            added: Vec::new(),
            wanted: &wanted,
            at: HashMap::new(),
        };
        let mut to = vec![NONE; old_props.len()];
        let mut inverse = Delta::default();
        let mut last: Option<(u32, Key)> = None;
        for f in &old_frags {
            while first.peek().is_some_and(|r| r.frag.graph <= f.graph) {
                let rec = first.next().unwrap();
                last = Some((rec.frag.graph, rec.frag.id_off));
                t.add(rec, &mut net);
            }
            let from = f.prop_start as usize;
            let own = &old_props[from..from + f.prop_len as usize];
            let key = f.id_off;
            if remove.contains(&key) {
                let values = (0..own.len()).filter_map(|i| Some((i as u32, edits.current(from + i)?.to_string()))).collect();
                let rec = Rec { frag: *f, props: own.to_vec(), values, after: last.filter(|l| l.0 == f.graph).map(|l| l.1) };
                if !net.added.remove(&key) {
                    net.removed.insert(key, rec.clone());
                }
                inverse.add.push(rec);
                continue;
            }
            let start = t.props.len() as u32;
            match lists.remove(&key) {
                Some(new) => {
                    // A property that stays is the same one after; a value given to one that goes is noted to come back with it.
                    let mut used = vec![false; new.len()];
                    for (i, p) in own.iter().enumerate() {
                        match (0..new.len()).find(|&j| !used[j] && same(&new[j], p)) {
                            Some(j) => {
                                used[j] = true;
                                to[from + i] = start + j as u32;
                            }
                            None => {
                                if let Some(v) = edits.current(from + i) {
                                    inverse.values.push((key, i as u32, Some(v.to_string())));
                                }
                            }
                        }
                    }
                    if !net.added.contains(&key) {
                        let loaded = net.changed.entry(key).or_insert_with(|| own.to_vec());
                        if loaded.len() == new.len() && loaded.iter().zip(&new).all(|(a, b)| same(a, b)) {
                            net.changed.remove(&key);
                        }
                    }
                    inverse.props.push((key, own.to_vec()));
                    t.frags.push(Frag { prop_start: start, prop_len: new.len() as u32, ..*f });
                    t.props.extend_from_slice(&new);
                }
                None => {
                    (0..own.len()).for_each(|i| to[from + i] = start + i as u32);
                    t.frags.push(Frag { prop_start: start, ..*f });
                    t.props.extend_from_slice(own);
                }
            }
            if wanted.contains(&key) {
                t.at.insert(key, start);
            }
            last = Some((f.graph, key));
            for rec in anchored.remove(&key).unwrap_or_default() {
                last = Some((rec.frag.graph, rec.frag.id_off));
                t.add(rec, &mut net);
            }
        }
        for rec in first {
            t.add(rec, &mut net);
        }

        edits.structure.net = net;
        edits.renumber(|p| Some(to[p as usize]).filter(|&n| n != NONE));
        for (prop, value) in t.values {
            edits.overlay(prop, Some(value));
        }
        for (key, place, value) in delta.values {
            let Some(&start) = t.at.get(&key) else { continue };
            let before = edits.overlay(start + place, value);
            inverse.values.push((key, place, before));
        }
        inverse.remove = t.added;
        edits.touch();
        (self.frags, self.props, self.edits) = (t.frags, t.props, edits);
        self.index(&mut Default::default())?;
        Ok(inverse)
    }
}

/// A structural change that leads from one state of the model to the next, and the object to show in each.
pub struct Step {
    pub delta: Delta,
    /// Steps of the value history in effect when it was made: it is taken back after those made since.
    pub depth: usize,
    /// Identifier of the object to show once the change is made, and once it is taken back.
    pub then: Option<Vec<u8>>,
    pub before: Option<Vec<u8>>,
    /// The prefixes asked for with it, each for a namespace of a graph.
    pub hint: Vec<((usize, String), String)>,
}

/// The structural changes made to a model: the steps that can be taken back and made again, and what they come to.
#[derive(Default)]
pub struct Structure {
    /// Each as the change that takes it back.
    pub done: Vec<Step>,
    /// Each as the change that makes it again.
    pub undone: Vec<Step>,
    /// What the steps in effect come to.
    pub net: Net,
    /// The prefix asked for for a namespace a graph did not declare, by graph and namespace:
    /// what the steps in effect asked for, the first of them where they differ.
    pub prefixes: HashMap<(usize, String), String>,
    /// Per graph: whether it differs from what was loaded by more than values.
    pub touched: Vec<bool>,
    pub count: usize,
    /// References pointed elsewhere. They are kept as values and counted with their objects.
    pub moved: usize,
}

impl Structure {
    /// Objects added, removed or changed in their references.
    pub fn count(&self) -> usize {
        self.count
    }

    pub fn moved(&self) -> usize {
        self.moved
    }

    /// Whether the graph of this index differs from what was loaded by more than values.
    pub fn touched(&self, graph: usize) -> bool {
        self.touched.get(graph).copied().unwrap_or(false)
    }

    /// Whether the next step back (or forward) is one of these rather than a value; `depth` is the value history's.
    pub fn next(&self, back: bool, depth: usize) -> bool {
        if back { &self.done } else { &self.undone }.last().is_some_and(|s| s.depth == depth)
    }

    pub fn forget_redo(&mut self) {
        self.undone.clear();
    }

    /// Work out the prefixes asked for from the steps in effect.
    pub fn hints(&mut self) {
        self.prefixes.clear();
        for (at, prefix) in self.done.iter().flat_map(|s| s.hint.iter()) {
            self.prefixes.entry(at.clone()).or_insert_with(|| prefix.clone());
        }
    }

    pub fn prefix(&self, graph: usize, space: &str) -> Option<&str> {
        self.prefixes.get(&(graph, space.to_string())).map(String::as_str)
    }
}
