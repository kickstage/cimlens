//! Two models side by side: what one has that the other lacks, and where
//! they say different things about the same object.
//!
//! Objects are matched by identifier, whichever file of either model they
//! are in, so a value that moved from one profile to another is no change.
//! The loaded model is the one compared from ("this model"); the difference
//! model written from a comparison turns it into the other.

use crate::diff::{document, FileOut};
use cimlens_cimxml::codec::rdfxml::{about, escape, statement, Spaces};
use cimlens_model::names::local;
use cimlens_model::parse::{EXT, NONE, REF, SYM_MASK};
use cimlens_model::store::Store;
use serde::Serialize;
use std::collections::HashMap;
use std::ops::Range;

const NAME: &str = "IdentifiedObject.name";

/// An object both models have, with the statements only one of them makes: property indexes into each store.
struct Changed {
    here: u32,
    there: u32,
    gone: Vec<u32>,
    new: Vec<u32>,
}

pub struct Comparison {
    /// The model compared with.
    pub other: Store,
    pub name: String,
    /// Only in the other model: its resources.
    added: Vec<u32>,
    /// Only in this model: its resources.
    removed: Vec<u32>,
    changed: Vec<Changed>,
}

#[derive(Serialize, Default, Clone)]
pub struct ClassCount {
    pub class: String,
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
}

#[derive(Serialize)]
pub struct CompareOut {
    pub name: String,
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    /// Attribute values that differ on objects both models have.
    pub values: usize,
    pub classes: Vec<ClassCount>,
}

#[derive(Serialize)]
pub struct ValueOut {
    pub attribute: String,
    /// `None` where the model does not set the attribute.
    pub here: Option<String>,
    pub there: Option<String>,
}

#[derive(Serialize)]
pub struct DiffRow {
    pub id: String,
    pub label: String,
    pub class: String,
    /// The object in this model, where it has it.
    pub res: Option<u32>,
    pub values: Vec<ValueOut>,
}

#[derive(Serialize)]
pub struct DiffRows {
    pub total: usize,
    pub rows: Vec<DiffRow>,
}

fn class_of(st: &Store, res: u32) -> &str {
    local(&st.syms[st.class(res) as usize])
}

fn label(st: &Store, res: u32) -> String {
    st.literal(res, NAME).map(|n| n.into_owned()).unwrap_or_else(|| String::from_utf8_lossy(st.id(res)).into_owned())
}

/// What a value reads as: a reference by the name of what it points to.
fn shown(st: &Store, pi: usize) -> String {
    let p = &st.props[pi];
    if p.pred & REF == 0 {
        st.value(pi).into_owned()
    } else if p.pred & EXT != 0 {
        local(&String::from_utf8_lossy(st.text(pi))).to_string()
    } else if st.targets[pi] != NONE {
        label(st, st.targets[pi])
    } else {
        String::from_utf8_lossy(st.text(pi)).into_owned()
    }
}

/// The statements about one object, in an order that is the same for both models: (attribute, value, property).
fn statements<'a>(st: &'a Store, res: u32, key: &impl Fn(u32) -> u32, out: &mut Vec<(u32, std::borrow::Cow<'a, [u8]>, u32)>) {
    out.clear();
    for &fi in st.fragments(res) {
        for pi in st.frag_props(fi) {
            let p = &st.props[pi];
            let value = if p.pred & REF != 0 {
                std::borrow::Cow::Borrowed(st.text(pi))
            } else {
                match st.value(pi) {
                    std::borrow::Cow::Borrowed(s) => std::borrow::Cow::Borrowed(s.as_bytes()),
                    std::borrow::Cow::Owned(s) => std::borrow::Cow::Owned(s.into_bytes()),
                }
            };
            out.push((key(p.pred & SYM_MASK), value, pi as u32));
        }
    }
    out.sort_unstable_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
}

impl Comparison {
    pub fn new(base: &Store, other: Store, name: String) -> Comparison {
        // Attributes go by their IRI; the other model's symbols are renumbered to this model's where it has them.
        let known: HashMap<&str, u32> = base.syms.iter().enumerate().map(|(i, s)| (s.as_str(), i as u32)).collect();
        let renumber: Vec<u32> = other.syms.iter().enumerate().map(|(i, s)| known.get(s.as_str()).copied().unwrap_or(base.syms.len() as u32 + i as u32)).collect();

        let mut removed = Vec::new();
        let mut changed = Vec::new();
        let mut met = vec![false; other.resource_count()];
        let (mut ours, mut theirs) = (Vec::new(), Vec::new());
        for here in 0..base.resource_count() as u32 {
            let Some(there) = other.lookup(base.id(here)) else {
                removed.push(here);
                continue;
            };
            met[there as usize] = true;
            statements(base, here, &|s| s, &mut ours);
            statements(&other, there, &|s| renumber[s as usize], &mut theirs);
            let (mut gone, mut new) = (Vec::new(), Vec::new());
            let (mut i, mut j) = (0, 0);
            while i < ours.len() || j < theirs.len() {
                let order = match (ours.get(i), theirs.get(j)) {
                    (Some(a), Some(b)) => (a.0, &a.1).cmp(&(b.0, &b.1)),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    _ => std::cmp::Ordering::Greater,
                };
                match order {
                    std::cmp::Ordering::Less => {
                        gone.push(ours[i].2);
                        i += 1;
                    }
                    std::cmp::Ordering::Greater => {
                        new.push(theirs[j].2);
                        j += 1;
                    }
                    std::cmp::Ordering::Equal => {
                        i += 1;
                        j += 1;
                    }
                }
            }
            if !gone.is_empty() || !new.is_empty() {
                gone.sort_unstable();
                new.sort_unstable();
                changed.push(Changed { here, there, gone, new });
            }
        }
        let mut added: Vec<u32> = (0..other.resource_count() as u32).filter(|&r| !met[r as usize]).collect();

        // Each list by class, then by name, so that a class is a stretch of it.
        let by = |st: &Store, r: u32| (class_of(st, r).to_string(), label(st, r).to_lowercase());
        added.sort_by_cached_key(|&r| by(&other, r));
        removed.sort_by_cached_key(|&r| by(base, r));
        changed.sort_by_cached_key(|c| by(base, c.here));
        Comparison { other, name, added, removed, changed }
    }

    pub fn summary(&self, base: &Store) -> CompareOut {
        let mut classes: HashMap<String, ClassCount> = HashMap::new();
        let mut count = |class: &str, which: fn(&mut ClassCount) -> &mut usize| {
            if !classes.contains_key(class) {
                classes.insert(class.to_string(), ClassCount { class: class.to_string(), ..Default::default() });
            }
            *which(classes.get_mut(class).unwrap()) += 1;
        };
        self.added.iter().for_each(|&r| count(class_of(&self.other, r), |c| &mut c.added));
        self.removed.iter().for_each(|&r| count(class_of(base, r), |c| &mut c.removed));
        self.changed.iter().for_each(|c| count(class_of(base, c.here), |c| &mut c.changed));
        let mut classes: Vec<ClassCount> = classes.into_values().collect();
        classes.sort_by(|a, b| a.class.cmp(&b.class));
        CompareOut {
            name: self.name.clone(),
            added: self.added.len(),
            removed: self.removed.len(),
            changed: self.changed.len(),
            values: self.changed.iter().map(|c| self.values(base, c).len()).sum(),
            classes,
        }
    }

    /// The attributes a changed object differs in, each with what the two models say.
    fn values(&self, base: &Store, c: &Changed) -> Vec<ValueOut> {
        let mut out: Vec<ValueOut> = Vec::new();
        let mut put = |st: &Store, pi: u32, here: bool| {
            let attribute = local(&st.syms[(st.props[pi as usize].pred & SYM_MASK) as usize]);
            let value = shown(st, pi as usize);
            let at = out.iter().position(|v| v.attribute == attribute).unwrap_or_else(|| {
                out.push(ValueOut { attribute: attribute.to_string(), here: None, there: None });
                out.len() - 1
            });
            let slot = if here { &mut out[at].here } else { &mut out[at].there };
            *slot = Some(match slot.take() {
                Some(before) => format!("{before}, {value}"),
                None => value,
            });
        };
        for &pi in &c.gone {
            put(base, pi, true);
        }
        for &pi in &c.new {
            put(&self.other, pi, false);
        }
        out
    }

    /// The stretch of a list, sorted by class, that one class takes up.
    fn stretch<'a, T>(list: &[T], class: Option<&str>, of: impl Fn(&T) -> &'a str) -> Range<usize> {
        let Some(class) = class else { return 0..list.len() };
        let start = list.partition_point(|x| of(x) < class);
        start..start + list[start..].partition_point(|x| of(x) == class)
    }

    /// `kind` is "added" (only in the other model), "removed" (only in this one) or "changed".
    pub fn rows(&self, base: &Store, kind: &str, class: Option<&str>, offset: usize, limit: usize) -> DiffRows {
        let page = |range: Range<usize>| (range.start + offset).min(range.end)..(range.start + offset.saturating_add(limit)).min(range.end);
        let row = |st: &Store, r: u32, res: Option<u32>, values: Vec<ValueOut>| DiffRow {
            id: String::from_utf8_lossy(st.id(r)).into_owned(),
            label: label(st, r),
            class: class_of(st, r).to_string(),
            res,
            values,
        };
        match kind {
            "added" => {
                let all = Self::stretch(&self.added, class, |&r| class_of(&self.other, r));
                DiffRows { total: all.len(), rows: self.added[page(all)].iter().map(|&r| row(&self.other, r, None, Vec::new())).collect() }
            }
            "removed" => {
                let all = Self::stretch(&self.removed, class, |&r| class_of(base, r));
                DiffRows { total: all.len(), rows: self.removed[page(all)].iter().map(|&r| row(base, r, Some(r), Vec::new())).collect() }
            }
            _ => {
                let all = Self::stretch(&self.changed, class, |c| class_of(base, c.here));
                DiffRows { total: all.len(), rows: self.changed[page(all)].iter().map(|c| row(base, c.here, Some(c.here), self.values(base, c))).collect() }
            }
        }
    }

    /// The comparison as a difference model (IEC 61970-552) that turns this model into the other.
    pub fn difference(&self, base: &Store, created: &str, id: &str) -> FileOut {
        let mut header = format!("    <md:Model.created>{created}</md:Model.created>\n    <md:Model.description>");
        escape(&format!("From the loaded model to {}, written by CIMlens", self.name), false, &mut header);
        header.push_str("</md:Model.description>\n");
        self.difference_as(base, &header, id, "comparison_DIFF.xml")
    }

    /// The same under a header and a file name of the caller's.
    pub fn difference_as(&self, base: &Store, header: &str, id: &str, name: &str) -> FileOut {
        let mut spaces = Spaces(Vec::new());
        let value = |st: &Store, pi: usize| {
            let p = &st.props[pi];
            if p.pred & REF == 0 {
                st.value(pi).into_owned()
            } else if p.pred & EXT != 0 {
                String::from_utf8_lossy(st.text(pi)).into_owned()
            } else {
                about(st, p.off, p.len)
            }
        };
        let mut describe = |st: &Store, res: u32, props: Option<&[u32]>, out: &mut String| {
            let f = &st.frags[st.fragments(res)[0] as usize];
            out.push_str("      <rdf:Description rdf:about=\"");
            escape(&about(st, f.id_off, f.id_len), true, out);
            out.push_str("\">\n");
            match props {
                Some(props) => props.iter().for_each(|&pi| statement(st, pi as usize, &value(st, pi as usize), &mut spaces, out)),
                // A whole object: what it is, and everything every file says about it.
                None => {
                    out.push_str("        <rdf:type rdf:resource=\"");
                    escape(&st.syms[st.class(res) as usize], true, out);
                    out.push_str("\"/>\n");
                    for &fi in st.fragments(res) {
                        st.frag_props(fi).for_each(|pi| statement(st, pi, &value(st, pi), &mut spaces, out));
                    }
                }
            }
            out.push_str("      </rdf:Description>\n");
        };
        let (mut reverse, mut forward) = (String::new(), String::new());
        for &r in &self.removed {
            describe(base, r, None, &mut reverse);
        }
        for &r in &self.added {
            describe(&self.other, r, None, &mut forward);
        }
        for c in &self.changed {
            if !c.gone.is_empty() {
                describe(base, c.here, Some(&c.gone), &mut reverse);
            }
            if !c.new.is_empty() {
                describe(&self.other, c.there, Some(&c.new), &mut forward);
            }
        }

        let text = document(&spaces, id, header, &reverse, &forward);
        FileOut { name: name.to_string(), source: self.name.clone(), text }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cimlens_cimxml::fixtures::store;

    const HEAD: &str = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">"##;

    fn doc(body: &str) -> String {
        format!("{HEAD}{body}</rdf:RDF>")
    }

    #[test]
    fn two_models_are_told_apart_by_object_and_value() {
        let eq = doc(r##"
  <cim:Substation rdf:ID="_s1"><cim:IdentifiedObject.name>North</cim:IdentifiedObject.name></cim:Substation>
  <cim:Substation rdf:ID="_s2"><cim:IdentifiedObject.name>South</cim:IdentifiedObject.name></cim:Substation>
  <cim:Breaker rdf:ID="_b1">
    <cim:IdentifiedObject.name>B1</cim:IdentifiedObject.name>
    <cim:Equipment.EquipmentContainer rdf:resource="#_s1"/>
  </cim:Breaker>
  <cim:Breaker rdf:ID="_b2"><cim:IdentifiedObject.name>B2</cim:IdentifiedObject.name></cim:Breaker>"##);
        let ssh = doc(r##"<cim:Breaker rdf:about="#_b1"><cim:Switch.open>false</cim:Switch.open></cim:Breaker>"##);
        // The same breaker in one file, open, moved to the other substation and renamed; one breaker gone, a line new.
        let all = doc(r##"
  <cim:Substation rdf:ID="_s1"><cim:IdentifiedObject.name>North</cim:IdentifiedObject.name></cim:Substation>
  <cim:Substation rdf:ID="_s2"><cim:IdentifiedObject.name>South</cim:IdentifiedObject.name></cim:Substation>
  <cim:Breaker rdf:ID="_b1">
    <cim:Switch.open>true</cim:Switch.open>
    <cim:Equipment.EquipmentContainer rdf:resource="#_s2"/>
    <cim:IdentifiedObject.name>B1</cim:IdentifiedObject.name>
    <cim:Switch.retained>false</cim:Switch.retained>
  </cim:Breaker>
  <cim:ACLineSegment rdf:ID="_l1"><cim:IdentifiedObject.name>L1</cim:IdentifiedObject.name></cim:ACLineSegment>"##);
        let base = store(&[("a_EQ.xml", &eq), ("a_SSH.xml", &ssh)]);
        let c = Comparison::new(&base, store(&[("b.xml", &all)]), "b.xml".into());

        let s = c.summary(&base);
        assert_eq!((s.added, s.removed, s.changed, s.values), (1, 1, 1, 3));
        let counts: Vec<_> = s.classes.iter().map(|k| (k.class.as_str(), k.added, k.removed, k.changed)).collect();
        assert_eq!(counts, [("ACLineSegment", 1, 0, 0), ("Breaker", 0, 1, 1)]);

        let rows = c.rows(&base, "changed", Some("Breaker"), 0, 10);
        assert_eq!((rows.total, rows.rows[0].label.as_str(), rows.rows[0].res), (1, "B1", base.lookup(b"b1")));
        let values: Vec<_> = rows.rows[0].values.iter().map(|v| (v.attribute.as_str(), v.here.as_deref(), v.there.as_deref())).collect();
        assert_eq!(values, [("Equipment.EquipmentContainer", Some("North"), Some("South")), ("Switch.open", Some("false"), Some("true")), ("Switch.retained", None, Some("false"))]);
        assert_eq!(c.rows(&base, "removed", None, 0, 10).rows[0].label, "B2");
        assert_eq!(c.rows(&base, "added", Some("Breaker"), 0, 10).total, 0);
        assert_eq!(c.rows(&base, "added", None, 0, 10).rows[0].id, "l1");

        // The difference reads back as what tells the models apart.
        let text = c.difference(&base, "2026-01-01T00:00:00Z", "d1").text;
        let d = crate::diff::parse(&text).unwrap();
        let about = |stmts: &[crate::diff::Stmt], subject: &str| stmts.iter().filter(|s| s.subject == subject).map(|s| local(&s.pred).to_string()).collect::<Vec<_>>();
        assert_eq!(about(&d.reverse, "b2"), ["type", "IdentifiedObject.name"]);
        assert_eq!(about(&d.forward, "l1"), ["type", "IdentifiedObject.name"]);
        assert_eq!(about(&d.reverse, "b1"), ["Equipment.EquipmentContainer", "Switch.open"]);
        assert_eq!(about(&d.forward, "b1"), ["Switch.open", "Equipment.EquipmentContainer", "Switch.retained"]);

        // A model does not differ from itself.
        let same = Comparison::new(&base, store(&[("a_EQ.xml", &eq), ("a_SSH.xml", &ssh)]), "a".into()).summary(&base);
        assert_eq!((same.added, same.removed, same.changed), (0, 0, 0));
    }
}
