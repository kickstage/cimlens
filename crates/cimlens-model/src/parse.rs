//! The tables a graph is made of, and what whoever reads one fills them through.
//!
//! Objects and properties are recorded as places in the bytes of their graph
//! (`Frag`, `Prop`); class and property IRIs are numbered once for the whole
//! model (`Interner`). A graph that is read from text is taken apart by its
//! syntax (`build::Syntax`), a large one in several pieces at once.

use hashbrown::HashMap;
use std::sync::Mutex;

// The tables are the ones a plugin builds; they are defined with what plugins are written against.
pub use cimlens_plugin::tables::{id_hash, Frag, Prop, ESC, EXT, NONE, REF, SYM_MASK};

/// The number of each IRI, and the IRIs by number.
type Interned = (HashMap<Vec<u8>, u32>, Vec<String>);

/// Global table of class and property IRIs.
#[derive(Default)]
pub struct Interner {
    inner: Mutex<Interned>,
}

impl Interner {
    pub fn intern(&self, iri: &[u8]) -> u32 {
        let mut g = self.inner.lock().unwrap();
        if let Some(&v) = g.0.get(iri) {
            return v;
        }
        let v = g.1.len() as u32;
        g.1.push(String::from_utf8_lossy(iri).into_owned());
        g.0.insert(iri.to_vec(), v);
        v
    }
    pub fn into_names(self) -> Vec<String> {
        self.inner.into_inner().unwrap().1
    }
}

/// The fragments and properties of one piece of a graph.
pub struct ChunkOut {
    pub frags: Vec<Frag>,
    pub props: Vec<Prop>,
}
