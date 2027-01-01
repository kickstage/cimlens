//! Changing values of a loaded model.
//!
//! What was loaded stays as it is. An edit is kept beside it: per changed
//! property the value it has now, and the steps that led there so that each
//! can be taken back and redone. Everything that reads a value goes through
//! `Store::value` or `Store::text` and so sees the edited one.
//!
//! What can be edited is the value of an attribute an object already sets: a
//! literal, or which value of an enumeration. Copying and deleting objects,
//! pointing references elsewhere and giving an object an attribute it does
//! not set change what the model is made of and are in `structure`; taking a
//! single attribute out again is not covered, other than by undo.

use crate::parse::{EXT, REF};
use crate::store::Store;
use serde::Serialize;
use std::collections::HashMap;

/// One property going from one value to another; `None` is the file's value.
#[derive(Clone)]
struct Change {
    prop: u32,
    before: Option<String>,
    after: Option<String>,
}

#[derive(Default)]
pub struct Edits {
    /// Properties whose value differs from the file's, with the value they have now.
    current: HashMap<u32, String>,
    /// Steps in the order they were made; the first `at` are in effect.
    history: Vec<Vec<Change>>,
    at: usize,
    /// Objects added and removed, attributes added and references set.
    pub structure: crate::ops::Structure,
    /// Counts every change made, undone or redone: two states with the same count are the same.
    revision: u64,
}

impl Edits {
    pub fn current(&self, prop: usize) -> Option<&str> {
        if self.current.is_empty() {
            return None;
        }
        self.current.get(&(prop as u32)).map(String::as_str)
    }

    /// Changed properties, in file order.
    pub fn props(&self) -> Vec<u32> {
        let mut all: Vec<u32> = self.current.keys().copied().collect();
        all.sort_unstable();
        all
    }

    /// How many steps of the value history are in effect.
    pub fn depth(&self) -> usize {
        self.at
    }

    /// A number that moves with every change, whichever way it goes: what was saved at one
    /// revision is still what the model holds while the revision stands.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn touch(&mut self) {
        self.revision += 1;
    }

    /// Steps taken back cannot be redone once the files change under them.
    #[doc(hidden)]
    pub fn forget_redo(&mut self) {
        self.history.truncate(self.at);
    }

    /// The tables were rewritten: properties have new numbers, and some are gone.
    pub(crate) fn renumber(&mut self, to: impl Fn(u32) -> Option<u32>) {
        self.current = std::mem::take(&mut self.current).into_iter().filter_map(|(p, v)| Some((to(p)?, v))).collect();
        for step in &mut self.history {
            *step = std::mem::take(step).into_iter().filter_map(|c| Some(Change { prop: to(c.prop)?, ..c })).collect();
        }
    }

    /// Give a property a value in place of its own, or its own again, outside the history; what it had.
    pub(crate) fn overlay(&mut self, prop: u32, value: Option<String>) -> Option<String> {
        match value {
            Some(v) => self.current.insert(prop, v),
            None => self.current.remove(&prop),
        }
    }

    fn put(&mut self, prop: u32, value: &Option<String>) {
        match value {
            Some(v) => self.current.insert(prop, v.clone()),
            None => self.current.remove(&prop),
        };
    }
}

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
pub struct EditState {
    /// Properties that differ from the files.
    pub changes: usize,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// A changed property, for listing.
#[derive(Serialize)]
pub struct ChangeOut {
    pub prop: u32,
    pub res: u32,
    pub label: String,
    pub class: String,
    /// "Class.attribute".
    pub attribute: String,
    pub iri: String,
    pub file: String,
    /// "literal" or "enum".
    pub kind: &'static str,
    pub before: String,
    pub after: String,
}

impl Store {
    /// Whether the value of `prop` can be changed: literals and enumeration
    /// values, except an empty element written `<a/>`, which has no place to
    /// put a value without rewriting the tag.
    pub fn editable(&self, prop: usize) -> bool {
        let Some(p) = self.props.get(prop) else { return false };
        if p.pred & REF != 0 {
            return p.pred & EXT != 0;
        }
        !(p.len == 0 && self.before(p.off, 2) == b"/>")
    }

    pub fn edit_state(&self) -> EditState {
        let e = &self.edits;
        EditState {
            changes: e.current.len() - e.structure.moved() + e.structure.count(),
            can_undo: e.at > 0 || e.structure.next(true, e.at),
            can_redo: e.at < e.history.len() || e.structure.next(false, e.at),
        }
    }

    /// The file's own value of `prop`, in the form `set` takes.
    pub fn file_value(&self, prop: usize) -> String {
        if self.props[prop].pred & REF != 0 {
            String::from_utf8_lossy(self.bytes(self.props[prop].off, self.props[prop].len)).into_owned()
        } else {
            self.original(prop).into_owned()
        }
    }

    /// Give properties new values as one step that undo takes back as a
    /// whole. A literal is given as text, an enumeration value as its IRI.
    /// Values that are what the property has already are left out; returns
    /// how many changed.
    pub fn set(&mut self, values: Vec<(u32, String)>) -> Result<usize, String> {
        let mut step = Vec::new();
        for (prop, value) in values {
            if !self.editable(prop as usize) {
                return Err("This value cannot be edited".into());
            }
            if self.props[prop as usize].pred & REF != 0 && (value.trim() != value || value.is_empty() || value.contains(['<', '>', '"', ' '])) {
                return Err(format!("\"{value}\" is not a value an enumeration can take"));
            }
            let before = self.edits.current.get(&prop).cloned();
            let after = (value != self.file_value(prop as usize)).then_some(value);
            if before != after && !step.iter().any(|c: &Change| c.prop == prop) {
                step.push(Change { prop, before, after });
            }
        }
        let changed = step.len();
        if changed > 0 {
            for c in &step {
                self.edits.put(c.prop, &c.after);
            }
            let at = self.edits.at;
            self.edits.history.truncate(at);
            self.edits.structure.forget_redo();
            self.edits.history.push(step);
            self.edits.at += 1;
            self.edits.touch();
        }
        Ok(changed)
    }

    /// Put properties back to what the files say, as a step of its own.
    pub fn revert(&mut self, props: &[u32]) -> usize {
        let values = props.iter().filter(|p| self.edits.current.contains_key(p)).map(|&p| (p, self.file_value(p as usize))).collect();
        self.set(values).unwrap_or(0)
    }

    /// Take back the last step; returns a property it touched, to show where.
    pub fn undo(&mut self) -> Option<u32> {
        if self.edits.at == 0 {
            return None;
        }
        self.edits.at -= 1;
        self.edits.touch();
        let step = self.edits.history[self.edits.at].clone();
        for c in &step {
            self.edits.put(c.prop, &c.before);
        }
        step.first().map(|c| c.prop)
    }

    pub fn redo(&mut self) -> Option<u32> {
        let step = self.edits.history.get(self.edits.at)?.clone();
        self.edits.at += 1;
        self.edits.touch();
        for c in &step {
            self.edits.put(c.prop, &c.after);
        }
        step.first().map(|c| c.prop)
    }

    /// The resource a property belongs to.
    pub fn res_of(&self, prop: usize) -> u32 {
        self.frag_res[self.frag_of(prop) as usize]
    }
}
