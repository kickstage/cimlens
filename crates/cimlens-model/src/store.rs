//! In-memory model: fragments and properties as parsed, grouped into resources
//! (one per identifier), with references resolved in both directions and a
//! flat text buffer for substring search.

use crate::build::{Input, Syntax};
use crate::input::Buf;
use crate::parse::{self, Frag, Interner, Prop, ESC, EXT, NONE, REF, SYM_MASK};
use hashbrown::HashTable;
use memchr::memmem;
use rayon::prelude::*;
use std::time::{Duration, Instant};

#[derive(Default, Debug)]
pub struct Timings {
    pub parse: Duration,
    pub merge: Duration,
    pub resources: Duration,
    pub resolve: Duration,
    pub reverse: Duration,
    pub search_index: Duration,
}

/// A reference pointing at a resource: the fragment holding it and its predicate.
#[derive(Clone, Copy)]
pub struct Incoming {
    pub frag: u32,
    pub pred: u32,
}

/// A part of the model that is kept apart: a file, or what a data source handed over as one.
/// Profiles and named graphs go by it.
pub struct Graph {
    pub name: String,
    /// What the graph's objects and values are places in: the text it was read from,
    /// or just the values of a graph that was put together.
    pub data: Buf,
    /// How `data` is written, where it is the text the graph was read from.
    pub syntax: Option<&'static dyn Syntax>,
}

impl Graph {
    /// Whether the graph is kept as the text it was read from.
    pub fn is_text(&self) -> bool {
        self.syntax.is_some()
    }

    /// The text the graph was read from, if it was.
    pub fn text(&self) -> Option<&[u8]> {
        self.is_text().then_some(&self.data[..])
    }
}

/// How a file writes the id of an object where it is named in full: `rdf:about` and references to other files.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IdForm {
    /// `urn:uuid:` before it.
    Urn,
    /// `#_` before it, the id itself starting after the underscore.
    Underscore,
    /// `#` before it.
    Plain,
}

pub struct Store {
    pub graphs: Vec<Graph>,
    bases: Vec<u64>,
    /// Identifiers and values of what was added since loading. They are places past the last graph's.
    extra: Vec<u8>,
    extra_base: u64,
    /// Class and property IRIs; `Frag::class` and `Prop::pred & SYM_MASK` index into this.
    pub syms: Vec<String>,
    pub frags: Vec<Frag>,
    pub props: Vec<Prop>,
    /// Per property: the resource a local reference points at, or `NONE`.
    pub targets: Vec<u32>,
    /// Per fragment: the resource it describes.
    pub frag_res: Vec<u32>,
    res_frag_start: Vec<u32>,
    res_frags: Vec<u32>,
    table: HashTable<u32>,
    rev_start: Vec<u32>,
    rev: Vec<Incoming>,
    hay: Vec<u8>,
    hay_start: Vec<u32>,
    /// What changed since loading. What was loaded is never touched.
    pub edits: crate::edit::Edits,
}

fn locate<'a>(sources: &'a [Graph], bases: &[u64], off: u64, len: u32) -> &'a [u8] {
    let f = bases.partition_point(|&b| b <= off) - 1;
    let at = (off - bases[f]) as usize;
    &sources[f].data[at..at + len as usize]
}

impl Store {
    /// A model of files and of graphs that were put together.
    pub fn build_from(inputs: Vec<Input>) -> Result<(Store, Timings), String> {
        // A built graph gives its values as the graph's bytes and keeps its tables for the merge.
        let mut tables = Vec::with_capacity(inputs.len());
        let sources: Vec<Graph> = inputs
            .into_iter()
            .map(|input| match input {
                Input::Text { source, syntax } => {
                    tables.push(None);
                    Graph { name: source.name, data: source.data, syntax: Some(syntax) }
                }
                Input::Built(b) => {
                    tables.push(Some((b.syms, b.frags, b.props)));
                    Graph { name: b.name, data: Buf::Owned(b.values), syntax: None }
                }
            })
            .collect();
        let mut t = Timings::default();
        let mut bases = Vec::with_capacity(sources.len());
        let mut total = 0u64;
        for s in &sources {
            bases.push(total);
            // +1 keeps offsets of adjacent files distinct even for empty values at a file's end.
            total += s.data.len() as u64 + 1;
        }

        // Parse every file, large ones in several pieces.
        let clock = Instant::now();
        let interner = Interner::default();
        let chunk_bytes = ((total as usize) / (rayon::current_num_threads() * 4)).max(1 << 20);
        let parsed: Vec<Vec<parse::ChunkOut>> = sources
            .par_iter()
            .enumerate()
            .map(|(i, s)| match (&tables[i], s.syntax) {
                (None, Some(syntax)) => syntax.parse(&s.data, i as u32, bases[i], &interner, chunk_bytes).map_err(|e| format!("{}: {} at byte {}", s.name, e.0, e.1)),
                (None, None) => Ok(Vec::new()),
                // Symbols get the model's numbers, places their offset among the graphs.
                (Some((names, frags, props)), _) => {
                    let sym: Vec<u32> = names.iter().map(|n| interner.intern(n.as_bytes())).collect();
                    let frags = frags.iter().map(|f| Frag { id_off: f.id_off + bases[i], class: sym[f.class as usize], graph: i as u32, ..*f }).collect();
                    let props = props.iter().map(|p| Prop { pred: sym[(p.pred & SYM_MASK) as usize] | (p.pred & !SYM_MASK), off: p.off + bases[i], ..*p }).collect();
                    Ok(vec![parse::ChunkOut { frags, props }])
                }
            })
            .collect::<Result<_, _>>()?;
        let syms = interner.into_names();
        t.parse = clock.elapsed();

        // Concatenate the per-chunk tables.
        let clock = Instant::now();
        let n_frags: usize = parsed.iter().flatten().map(|c| c.frags.len()).sum();
        let n_props: usize = parsed.iter().flatten().map(|c| c.props.len()).sum();
        if n_props >= NONE as usize {
            return Err("more than 4 billion properties".into());
        }
        let mut frags: Vec<Frag> = Vec::with_capacity(n_frags);
        let mut props: Vec<Prop> = Vec::with_capacity(n_props);
        for c in parsed.iter().flatten() {
            let shift = props.len() as u32;
            props.extend_from_slice(&c.props);
            frags.extend(c.frags.iter().map(|f| Frag { prop_start: f.prop_start + shift, ..*f }));
        }
        drop(parsed);
        t.merge = clock.elapsed();

        let mut store = Store {
            graphs: sources,
            bases,
            extra: Vec::new(),
            extra_base: total,
            syms,
            frags,
            props,
            targets: Vec::new(),
            frag_res: Vec::new(),
            res_frag_start: Vec::new(),
            res_frags: Vec::new(),
            table: HashTable::new(),
            rev_start: Vec::new(),
            rev: Vec::new(),
            hay: Vec::new(),
            hay_start: Vec::new(),
            edits: Default::default(),
        };
        store.index(&mut t)?;
        Ok((store, t))
    }

    /// Everything that follows from the tables: which fragments are one object, what each
    /// reference points at, who points at whom, and the text to search.
    pub(crate) fn index(&mut self, t: &mut Timings) -> Result<(), String> {
        let (table, frag_res, res_frag_start, res_frags, targets, rev_start, rev, hay, hay_start) = {
            let st = &*self;
            let (frags, props, syms) = (&st.frags, &st.props, &st.syms);
            let n_frags = frags.len();
            if props.len() >= NONE as usize {
                return Err("more than 4 billion properties".into());
            }
            // Group fragments by identifier.
            let clock = Instant::now();
            let id_of = |f: &Frag| st.bytes(f.id_off, f.id_len);
            let mut table: HashTable<u32> = HashTable::with_capacity(n_frags);
            let mut res_first: Vec<u32> = Vec::new();
            let mut frag_res: Vec<u32> = Vec::with_capacity(n_frags);
            for (i, f) in frags.iter().enumerate() {
                let next = res_first.len() as u32;
                if f.id_len == 0 {
                    // No identifier: a resource of its own that nothing can reference.
                    res_first.push(i as u32);
                    frag_res.push(next);
                    continue;
                }
                let id = id_of(f);
                let r = *table
                    .entry(f.id_hash, |&r| id_of(&frags[res_first[r as usize] as usize]) == id, |&r| frags[res_first[r as usize] as usize].id_hash)
                    .or_insert_with(|| {
                        res_first.push(i as u32);
                        next
                    })
                    .get();
                frag_res.push(r);
            }
            let n_res = res_first.len();
            let mut res_frag_start = vec![0u32; n_res + 1];
            for &r in &frag_res {
                res_frag_start[r as usize + 1] += 1;
            }
            for i in 0..n_res {
                res_frag_start[i + 1] += res_frag_start[i];
            }
            let mut cursor = res_frag_start.clone();
            let mut res_frags = vec![0u32; n_frags];
            for (i, &r) in frag_res.iter().enumerate() {
                res_frags[cursor[r as usize] as usize] = i as u32;
                cursor[r as usize] += 1;
            }
            t.resources = clock.elapsed();

            // Resolve references to resources.
            let clock = Instant::now();
            let targets: Vec<u32> = props
                .par_iter()
                .enumerate()
                .map(|(pi, p)| {
                    if p.pred & REF == 0 || p.pred & EXT != 0 {
                        return NONE;
                    }
                    // What it names now: a reference may have been pointed elsewhere.
                    let id = st.text(pi);
                    table.find(parse::id_hash(id), |&r| id_of(&frags[res_first[r as usize] as usize]) == id).copied().unwrap_or(NONE)
                })
                .collect();
            t.resolve = clock.elapsed();

            // Reverse references, grouped by target.
            let clock = Instant::now();
            let mut rev_start = vec![0u32; n_res + 1];
            for &r in &targets {
                if r != NONE {
                    rev_start[r as usize + 1] += 1;
                }
            }
            for i in 0..n_res {
                rev_start[i + 1] += rev_start[i];
            }
            let mut cursor = rev_start.clone();
            let mut rev = vec![Incoming { frag: 0, pred: 0 }; rev_start[n_res] as usize];
            for (fi, f) in frags.iter().enumerate() {
                for pi in f.prop_start..f.prop_start + f.prop_len {
                    let r = targets[pi as usize];
                    if r != NONE {
                        let slot = &mut cursor[r as usize];
                        rev[*slot as usize] = Incoming { frag: fi as u32, pred: props[pi as usize].pred & SYM_MASK };
                        *slot += 1;
                    }
                }
            }
            t.reverse = clock.elapsed();

            // Search text: one lower-cased line per resource holding name, description and id.
            let clock = Instant::now();
            let searchable: Vec<bool> =
                syms.iter().map(|s| s.ends_with("#IdentifiedObject.name") || s.ends_with("#IdentifiedObject.description") || s.ends_with("#IdentifiedObject.shortName")).collect();
            let parts = (rayon::current_num_threads() * 4).max(1);
            let step = n_res.div_ceil(parts).max(1);
            let built: Vec<(Vec<u8>, Vec<u32>)> = (0..n_res)
                .into_par_iter()
                .step_by(step)
                .map(|from| {
                    let to = (from + step).min(n_res);
                    let mut text = Vec::with_capacity((to - from) * 64);
                    let mut starts = Vec::with_capacity(to - from);
                    for r in from..to {
                        starts.push(text.len() as u32);
                        let line = text.len();
                        let own = &res_frags[res_frag_start[r] as usize..res_frag_start[r + 1] as usize];
                        for &fi in own {
                            let f = &frags[fi as usize];
                            for p in &props[f.prop_start as usize..(f.prop_start + f.prop_len) as usize] {
                                if p.pred & REF == 0 && searchable[(p.pred & SYM_MASK) as usize] {
                                    text.extend_from_slice(st.bytes(p.off, p.len));
                                    text.push(0x1f);
                                }
                            }
                        }
                        text.extend_from_slice(id_of(&frags[res_first[r] as usize]));
                        text[line..].make_ascii_lowercase();
                        text.push(b'\n');
                    }
                    (text, starts)
                })
                .collect();
            let hay_len: usize = built.iter().map(|(text, _)| text.len()).sum();
            if hay_len >= NONE as usize {
                return Err("search text exceeds 4 GB".into());
            }
            let mut hay = Vec::with_capacity(hay_len);
            let mut hay_start = Vec::with_capacity(n_res + 1);
            for (text, starts) in &built {
                let shift = hay.len() as u32;
                hay_start.extend(starts.iter().map(|s| s + shift));
                hay.extend_from_slice(text);
            }
            hay_start.push(hay.len() as u32);
            t.search_index = clock.elapsed();
            (table, frag_res, res_frag_start, res_frags, targets, rev_start, rev, hay, hay_start)
        };
        (self.table, self.frag_res, self.res_frag_start, self.res_frags) = (table, frag_res, res_frag_start, res_frags);
        (self.targets, self.rev_start, self.rev, self.hay, self.hay_start) = (targets, rev_start, rev, hay, hay_start);
        Ok(())
    }

    pub fn resource_count(&self) -> usize {
        self.res_frag_start.len() - 1
    }

    pub fn graph_name(&self, graph: usize) -> &str {
        &self.graphs[graph].name
    }

    /// The size of what was loaded, in bytes.
    pub fn loaded_bytes(&self) -> usize {
        self.graphs.iter().map(|g| g.data.len()).sum()
    }

    /// How the graph of a fragment writes the fragment's id in full.
    pub fn id_form(&self, frag: u32) -> IdForm {
        self.id_form_at(self.frags[frag as usize].id_off)
    }

    /// Whether a place is in the text of a file: not in a graph that was put together, and not added since.
    pub fn in_text(&self, off: u64) -> bool {
        off < self.extra_base && self.graphs[self.graph_at(off)].is_text()
    }

    /// Keep `text` as a value of something added; where it is.
    #[doc(hidden)]
    pub fn append(&mut self, text: &[u8]) -> (u64, u32) {
        let at = self.extra_base + self.extra.len() as u64;
        self.extra.extend_from_slice(text);
        (at, text.len() as u32)
    }

    /// The number of a class or property IRI, which becomes one of the model's if it is not yet.
    #[doc(hidden)]
    pub fn sym(&mut self, iri: &str) -> u32 {
        match self.syms.iter().position(|s| s == iri) {
            Some(at) => at as u32,
            None => {
                self.syms.push(iri.to_string());
                self.syms.len() as u32 - 1
            }
        }
    }

    /// Where a place of `graph` is in the graph's own bytes.
    #[doc(hidden)]
    pub fn place_in(&self, graph: usize, off: u64) -> usize {
        (off - self.bases[graph]) as usize
    }

    /// The graph a property is in.
    pub fn prop_graph(&self, prop: usize) -> usize {
        self.frags[self.frag_of(prop) as usize].graph as usize
    }

    /// The fragments of one graph: they stand together.
    pub fn graph_frags(&self, graph: usize) -> std::ops::Range<usize> {
        self.frags.partition_point(|f| (f.graph as usize) < graph)..self.frags.partition_point(|f| f.graph as usize <= graph)
    }

    /// How an object is named where it is described and where it is referred to: with `rdf:about`
    /// or `rdf:ID`, and in which form. A fragment read from a file says so itself; one that was
    /// added or put together goes by the rest of its graph, and a model is always named in full.
    pub fn id_style(&self, f: &Frag) -> (bool, IdForm) {
        if self.in_text(f.id_off) {
            let form = self.id_form_at(f.id_off);
            let lead = self.before(f.id_off, 16);
            let lead = &lead[..lead.len()
                - match form {
                    IdForm::Urn => 9,
                    IdForm::Underscore => 1 + lead.ends_with(b"#_") as usize,
                    IdForm::Plain => lead.ends_with(b"#") as usize,
                }];
            return (!lead[..lead.len().saturating_sub(1)].ends_with(b"ID="), form);
        }
        if self.syms[f.class as usize].ends_with("Model") {
            return (true, IdForm::Urn);
        }
        if !self.graphs[f.graph as usize].is_text() {
            return (false, IdForm::Underscore);
        }
        let own = self.graph_frags(f.graph as usize);
        self.frags[own].iter().find(|o| self.in_text(o.id_off) && o.id_len > 0 && !self.syms[o.class as usize].ends_with("Model")).map_or((false, IdForm::Underscore), |o| self.id_style(o))
    }

    /// The same for an identifier at `off`: that of a fragment, or the one a reference names.
    pub fn id_form_at(&self, off: u64) -> IdForm {
        if !self.in_text(off) {
            // Nothing was written yet: when it is, ids are written the common way.
            IdForm::Underscore
        } else if self.before(off, 9) == b"urn:uuid:" {
            IdForm::Urn
        } else if self.before(off, 1) == b"_" {
            IdForm::Underscore
        } else {
            IdForm::Plain
        }
    }

    /// The graph a place is in.
    pub fn graph_at(&self, off: u64) -> usize {
        self.bases.partition_point(|&b| b <= off) - 1
    }

    pub fn bytes(&self, off: u64, len: u32) -> &[u8] {
        if off >= self.extra_base {
            let at = (off - self.extra_base) as usize;
            return &self.extra[at..at + len as usize];
        }
        locate(&self.graphs, &self.bases, off, len)
    }

    /// Fragments describing a resource, in file order.
    pub fn fragments(&self, res: u32) -> &[u32] {
        &self.res_frags[self.res_frag_start[res as usize] as usize..self.res_frag_start[res as usize + 1] as usize]
    }

    pub fn frag_props(&self, frag: u32) -> std::ops::Range<usize> {
        let f = &self.frags[frag as usize];
        f.prop_start as usize..(f.prop_start + f.prop_len) as usize
    }

    pub fn id(&self, res: u32) -> &[u8] {
        let f = &self.frags[self.fragments(res)[0] as usize];
        self.bytes(f.id_off, f.id_len)
    }

    /// Class of a resource. Profiles that only add values use the same class
    /// as the defining one, so the first fragment is as good as any.
    pub fn class(&self, res: u32) -> u32 {
        self.frags[self.fragments(res)[0] as usize].class
    }

    pub fn lookup(&self, id: &[u8]) -> Option<u32> {
        self.table.find(parse::id_hash(id), |&r| self.id(r) == id).copied()
    }

    pub fn incoming(&self, res: u32) -> &[Incoming] {
        &self.rev[self.rev_start[res as usize] as usize..self.rev_start[res as usize + 1] as usize]
    }

    /// Property value as text: the edited one if there is one, else the file's.
    pub fn value(&self, prop: usize) -> std::borrow::Cow<'_, str> {
        match self.edits.current(prop) {
            Some(v) => std::borrow::Cow::Borrowed(v),
            None => self.original(prop),
        }
    }

    /// A property's value as it stands now, undecoded where it is the file's:
    /// what a reference names, or a literal for comparing and sorting.
    pub fn text(&self, prop: usize) -> &[u8] {
        match self.edits.current(prop) {
            Some(v) => v.as_bytes(),
            None => self.bytes(self.props[prop].off, self.props[prop].len),
        }
    }

    /// The fragment a property belongs to.
    pub fn frag_of(&self, prop: usize) -> u32 {
        self.frags.partition_point(|f| f.prop_start as usize <= prop) as u32 - 1
    }

    /// Up to `n` bytes of the file just before `off`; nothing where the place is not in a file.
    pub fn before(&self, off: u64, n: usize) -> &[u8] {
        if !self.in_text(off) {
            return &[];
        }
        let file = self.graph_at(off);
        let at = (off - self.bases[file]) as usize;
        &self.graphs[file].data[at.saturating_sub(n)..at]
    }

    /// Property value as the file has it, decoding entities and CDATA when the parser flagged them.
    pub fn original(&self, prop: usize) -> std::borrow::Cow<'_, str> {
        self.raw(&self.props[prop])
    }

    /// The same for a property as it was noted down, whether the model still has it or not.
    #[doc(hidden)]
    pub fn raw(&self, p: &Prop) -> std::borrow::Cow<'_, str> {
        let raw = String::from_utf8_lossy(self.bytes(p.off, p.len));
        if p.pred & ESC == 0 {
            return raw;
        }
        // Only a value in the text of a graph is written in the graph's syntax.
        match self.in_text(p.off).then(|| self.graphs[self.graph_at(p.off)].syntax).flatten() {
            Some(syntax) => std::borrow::Cow::Owned(syntax.decode(&raw)),
            None => raw,
        }
    }

    /// First literal value of the property whose IRI ends with `suffix`.
    pub fn literal(&self, res: u32, suffix: &str) -> Option<std::borrow::Cow<'_, str>> {
        for &fi in self.fragments(res) {
            for pi in self.frag_props(fi) {
                let p = &self.props[pi];
                if p.pred & REF == 0 && self.syms[(p.pred & SYM_MASK) as usize].ends_with(suffix) {
                    return Some(self.value(pi));
                }
            }
        }
        None
    }

    /// Case-insensitive (ASCII) substring search over name, description and id.
    /// Returns the number of matching resources and the first `limit` of them.
    pub fn search(&self, query: &str, limit: usize) -> (usize, Vec<u32>) {
        let needle = query.to_ascii_lowercase();
        let n = self.resource_count();
        if needle.is_empty() || n == 0 {
            return (0, Vec::new());
        }
        let finder = memmem::Finder::new(needle.as_bytes());
        let step = n.div_ceil(rayon::current_num_threads() * 4).max(1);
        let parts: Vec<(usize, Vec<u32>)> = (0..n)
            .into_par_iter()
            .step_by(step)
            .map(|from| {
                let to = (from + step).min(n);
                let starts = &self.hay_start[from..=to];
                let text = &self.hay[starts[0] as usize..starts[to - from] as usize];
                let mut count = 0;
                let mut hits = Vec::new();
                let mut pos = 0;
                while let Some(p) = finder.find(&text[pos..]) {
                    let abs = starts[0] + (pos + p) as u32;
                    let entry = starts.partition_point(|&s| s <= abs) - 1;
                    count += 1;
                    if hits.len() < limit {
                        hits.push((from + entry) as u32);
                    }
                    pos = (starts[entry + 1] - starts[0]) as usize;
                }
                (count, hits)
            })
            .collect();
        let total = parts.iter().map(|(c, _)| c).sum();
        let hits = parts.into_iter().flat_map(|(_, h)| h).take(limit).collect();
        (total, hits)
    }

    /// Whether any property of the resource has `needle` (lower case) in what
    /// it says: a value, or the id or IRI a reference names. ASCII case is ignored.
    pub fn says(&self, res: u32, needle: &[u8]) -> bool {
        let Some((&first, rest)) = needle.split_first() else { return false };
        self.fragments(res).iter().any(|&f| {
            self.frag_props(f).any(|pi| {
                let text = self.text(pi);
                text.len() >= needle.len() && (0..=text.len() - needle.len()).any(|at| text[at].to_ascii_lowercase() == first && text[at + 1..at + needle.len()].eq_ignore_ascii_case(rest))
            })
        })
    }

    /// The resources with `query` anywhere in their properties, in store order.
    pub fn search_values(&self, query: &str) -> Vec<u32> {
        let needle = query.to_ascii_lowercase();
        (0..self.resource_count() as u32).into_par_iter().filter(|&r| self.says(r, needle.as_bytes())).collect()
    }

    /// The lower-cased search text of one resource.
    pub fn search_text(&self, res: u32) -> &[u8] {
        &self.hay[self.hay_start[res as usize] as usize..self.hay_start[res as usize + 1] as usize]
    }

    /// Number of fragments per class symbol.
    pub fn class_histogram(&self) -> Vec<u32> {
        let mut counts = vec![0u32; self.syms.len()];
        for r in 0..self.resource_count() as u32 {
            counts[self.class(r) as usize] += 1;
        }
        counts
    }

    /// Local references that point at nothing loaded.
    pub fn dangling(&self) -> usize {
        self.props.par_iter().zip(self.targets.par_iter()).filter(|(p, &t)| p.pred & REF != 0 && p.pred & EXT == 0 && t == NONE).count()
    }

    pub fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        self.frags.capacity() * size_of::<Frag>()
            + self.props.capacity() * size_of::<Prop>()
            + (self.targets.capacity() + self.frag_res.capacity() + self.res_frags.capacity()) * 4
            + (self.res_frag_start.capacity() + self.rev_start.capacity() + self.hay_start.capacity()) * 4
            + self.table.capacity() * 5
            + self.rev.capacity() * size_of::<Incoming>()
            + self.hay.capacity()
    }
}
