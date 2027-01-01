//! A graph put together object by object, for models that do not come as
//! files CIMlens reads: a data source reads its database or service and says
//! what objects there are and what they have. The result is the tables the
//! store is made of; its values are kept in a buffer of its own in place of
//! a file's text.

use std::collections::HashMap;
use std::hash::BuildHasher;

/// Flag bits stored in the top of `Prop::pred`.
pub const REF: u32 = 1 << 31; // value names something: an object or, with `EXT`, anything else
pub const ESC: u32 = 1 << 30; // value is written in a way its file's syntax has to decode before display
pub const EXT: u32 = 1 << 29; // the reference is an absolute IRI (enum value), not a model object
pub const SYM_MASK: u32 = EXT - 1;
pub const NONE: u32 = u32::MAX;

/// One property of an object: what (`pred`, a symbol with flags) and where its value is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prop {
    pub pred: u32,
    pub len: u32,
    pub off: u64,
}

/// One description of an object in one graph. The same identifier usually
/// appears in several profiles (EQ, SSH, TP, SV ...); each occurrence is a fragment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frag {
    pub id_off: u64,
    pub id_hash: u64,
    pub id_len: u32,
    pub class: u32,
    pub prop_start: u32,
    pub prop_len: u32,
    /// The graph (a file, or what a data source handed over) the fragment is in.
    pub graph: u32,
}

pub fn id_hash(id: &[u8]) -> u64 {
    foldhash::fast::FixedState::with_seed(0x51ed_270b).hash_one(id)
}

/// A finished graph. Offsets are places in `values`; symbols index `syms`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Built {
    pub name: String,
    pub values: Vec<u8>,
    pub syms: Vec<String>,
    pub frags: Vec<Frag>,
    pub props: Vec<Prop>,
}

impl Built {
    pub fn objects(&self) -> usize {
        self.frags.len()
    }

    /// Whether the tables hold together: every place lies in `values`, every symbol in `syms`, and the
    /// properties of the objects follow one another. A graph from outside is checked before it is believed.
    pub fn check(&self) -> Result<(), String> {
        let bad = |what: &str| Err(format!("{}: the graph is damaged ({what})", self.name));
        let within = |off: u64, len: u32| off.checked_add(len as u64).is_some_and(|end| end <= self.values.len() as u64);
        let syms = self.syms.len() as u32;
        let mut next = 0u32;
        for f in &self.frags {
            if !within(f.id_off, f.id_len) {
                return bad("an identifier lies outside its values");
            }
            let id = &self.values[f.id_off as usize..f.id_off as usize + f.id_len as usize];
            if f.id_len == 0 || f.id_hash != id_hash(id) {
                return bad("an identifier does not match its hash");
            }
            if f.class >= syms {
                return bad("an object is of a class that is not named");
            }
            if f.prop_start != next || f.prop_start.checked_add(f.prop_len).is_none_or(|end| end as usize > self.props.len()) {
                return bad("the properties of an object are not where they should be");
            }
            next = f.prop_start + f.prop_len;
            if f.graph != 0 {
                return bad("an object says it is in another graph");
            }
        }
        if next as usize != self.props.len() {
            return bad("there are properties of no object");
        }
        for p in &self.props {
            if p.pred & SYM_MASK >= syms {
                return bad("a property is not named");
            }
            if p.pred & ESC != 0 || (p.pred & EXT != 0 && p.pred & REF == 0) {
                return bad("a property is flagged as no built one is");
            }
            if !within(p.off, p.len) {
                return bad("a value lies outside the values");
            }
        }
        if std::str::from_utf8(&self.values).is_err() {
            return bad("the values are not text");
        }
        Ok(())
    }
}

pub struct GraphBuilder {
    name: String,
    values: Vec<u8>,
    syms: Vec<String>,
    by_iri: HashMap<String, u32>,
    frags: Vec<Frag>,
    props: Vec<Prop>,
}

impl GraphBuilder {
    /// `name` is what a file's name is to a file: profiles are told from it where no header names one (`…_EQ.xml`).
    pub fn new(name: &str) -> GraphBuilder {
        GraphBuilder { name: name.to_string(), values: Vec::new(), syms: Vec::new(), by_iri: HashMap::new(), frags: Vec::new(), props: Vec::new() }
    }

    /// The number of a class or property IRI in this graph. Worth keeping where the same one is used for many objects.
    pub fn sym(&mut self, iri: &str) -> u32 {
        if let Some(&s) = self.by_iri.get(iri) {
            return s;
        }
        let s = self.syms.len() as u32;
        self.syms.push(iri.to_string());
        self.by_iri.insert(iri.to_string(), s);
        s
    }

    fn keep(&mut self, text: &str) -> (u64, u32) {
        let at = self.values.len() as u64;
        self.values.extend_from_slice(text.as_bytes());
        (at, text.len() as u32)
    }

    /// Begin an object of `class` (from `sym`). `id` is its bare identifier: the mRID without `_` or `urn:uuid:`.
    /// What follows until the next object are its properties.
    pub fn object(&mut self, class: u32, id: &str) {
        let (id_off, id_len) = self.keep(id);
        self.frags.push(Frag { id_off, id_hash: id_hash(id.as_bytes()), id_len, class, prop_start: self.props.len() as u32, prop_len: 0, graph: 0 });
    }

    fn prop(&mut self, pred: u32, text: &str) {
        let (off, len) = self.keep(text);
        self.props.push(Prop { pred, len, off });
        self.frags.last_mut().expect("a property needs an object").prop_len += 1;
    }

    /// A value, as plain text: nothing is escaped.
    pub fn literal(&mut self, pred: u32, value: &str) {
        self.prop(pred, value);
    }

    /// A reference to the object with the bare identifier `id`, in this graph or another of the model.
    pub fn reference(&mut self, pred: u32, id: &str) {
        self.prop(pred | REF, id);
    }

    /// A reference to something outside the model, by its full IRI: a value of an enumeration.
    pub fn resource(&mut self, pred: u32, iri: &str) {
        self.prop(pred | REF | EXT, iri);
    }

    pub fn finish(self) -> Built {
        Built { name: self.name, values: self.values, syms: self.syms, frags: self.frags, props: self.props }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built() -> Built {
        let mut b = GraphBuilder::new("made_EQ.xml");
        let (line, name, at) = (b.sym("x#Line"), b.sym("x#name"), b.sym("x#at"));
        b.object(line, "l1");
        b.literal(name, "North");
        b.reference(at, "s1");
        b.object(line, "l2");
        b.finish()
    }

    #[test]
    fn a_graph_from_outside_is_checked() {
        assert_eq!(built().check(), Ok(()));
        let broken: [fn(&mut Built); 6] =
            [|b| b.props[0].off = 1 << 40, |b| b.props[1].pred = 99 | REF, |b| b.frags[0].class = 7, |b| b.frags[1].prop_start = 0, |b| b.frags[0].id_hash += 1, |b| b.props[0].pred |= ESC];
        for breaks in broken {
            let mut b = built();
            breaks(&mut b);
            assert!(b.check().is_err());
        }
    }
}
