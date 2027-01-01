//! The pieces every RDF/XML document written here is made of: escaped text,
//! prefixes for namespaces, and a statement about an object.

use crate::parse::{REF, SYM_MASK};
use crate::store::{IdForm, Store};

pub const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub const MD: &str = "http://iec.ch/TC57/61970-552/ModelDescription/1#";

pub fn escape(text: &str, quotes: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if quotes => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

pub fn split(iri: &str) -> (&str, &str) {
    let at = iri.rfind(['#', '/']).map_or(0, |i| i + 1);
    iri.split_at(at)
}

/// Prefixes for the namespaces a document uses, the customary ones where there is one.
#[derive(Default)]
pub struct Spaces(pub Vec<(String, String)>);

impl Spaces {
    pub fn name(&mut self, iri: &str) -> String {
        let (space, local) = split(iri);
        let prefix = match self.0.iter().find(|(_, s)| s == space) {
            Some((p, _)) => p.clone(),
            None => {
                let known = if space == MD {
                    "md"
                } else if space.contains("CIM-schema-cim") || space.ends_with("/CIM100#") {
                    "cim"
                } else if space.contains("entsoe.eu/CIM/SchemaExtension") {
                    "entsoe"
                } else if space.contains("/CGMES/") {
                    "eu"
                } else {
                    ""
                };
                let taken = |p: &str| self.0.iter().any(|(q, _)| q == p);
                let prefix = if !known.is_empty() && !taken(known) { known.to_string() } else { format!("ns{}", self.0.len()) };
                self.0.push((prefix.clone(), space.to_string()));
                prefix
            }
        };
        format!("{prefix}:{local}")
    }
}

/// How the file wrote the identifier a reference or `rdf:about` at `off` holds, as an `rdf:about` value.
pub fn about(store: &Store, off: u64, len: u32) -> String {
    let id = String::from_utf8_lossy(store.bytes(off, len));
    match store.id_form_at(off) {
        IdForm::Urn => format!("urn:uuid:{id}"),
        IdForm::Underscore => format!("#_{id}"),
        IdForm::Plain => format!("#{id}"),
    }
}

pub fn statement(store: &Store, prop: usize, value: &str, spaces: &mut Spaces, out: &mut String) {
    let p = &store.props[prop];
    let name = spaces.name(&store.syms[(p.pred & SYM_MASK) as usize]);
    if p.pred & REF != 0 {
        out.push_str(&format!("        <{name} rdf:resource=\""));
        escape(value, true, out);
        out.push_str("\"/>\n");
    } else {
        out.push_str(&format!("        <{name}>"));
        escape(value, false, out);
        out.push_str(&format!("</{name}>\n"));
    }
}
