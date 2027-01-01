//! Writing objects as CIMXML from what the store knows of them: class,
//! identifier, and each property with its value.

use super::rdfxml::{about, escape, Spaces, RDF};
use crate::parse::{Frag, Prop, EXT, REF, SYM_MASK};
use crate::store::{IdForm, Store};
use std::fmt::Write;

/// Which value of a property is written.
#[derive(Clone, Copy, PartialEq)]
#[doc(hidden)]
pub enum Mode {
    /// The one it has now.
    Now,
    /// The one it was loaded or added with, except that a reference names what it was pointed at.
    Placed,
    /// The one it was noted down with.
    Noted,
}

/// How a reference names the object `id`: the way the object's own graph names it.
pub fn refer(st: &Store, id: &str) -> String {
    let form = st.lookup(id.as_bytes()).map_or(IdForm::Underscore, |r| st.id_style(&st.frags[st.fragments(r)[0] as usize]).1);
    let lead = match form {
        IdForm::Urn => "urn:uuid:",
        IdForm::Underscore => "#_",
        IdForm::Plain => "#",
    };
    format!("{lead}{id}")
}

/// The property `p` as an element; `pi` is its number where it is one of the model's.
pub(crate) fn child(st: &Store, p: &Prop, pi: usize, mode: Mode, names: &mut dyn FnMut(&str) -> String, resource: &str, out: &mut String) {
    let name = names(&st.syms[(p.pred & SYM_MASK) as usize]);
    let _ = write!(out, "<{name}");
    let moved = if mode == Mode::Noted { None } else { st.edits.current(pi) };
    let plain = || if mode == Mode::Now { st.value(pi) } else { st.raw(p) };
    if p.pred & REF == 0 {
        out.push('>');
        escape(&plain(), false, out);
        let _ = write!(out, "</{name}>");
        return;
    }
    let value = if p.pred & EXT != 0 {
        plain().into_owned()
    } else {
        match moved {
            Some(id) => refer(st, id),
            None if st.in_text(p.off) => about(st, p.off, p.len),
            None => refer(st, &String::from_utf8_lossy(st.bytes(p.off, p.len))),
        }
    };
    let _ = write!(out, " {resource}=\"");
    escape(&value, true, out);
    out.push_str("\"/>");
}

/// The element of a fragment with these properties, the first of them number `first`,
/// indented by `indent` and with a line break after it. `rdf` is the prefix of RDF's own names.
#[allow(clippy::too_many_arguments)]
pub(crate) fn element(st: &Store, f: &Frag, props: &[Prop], first: usize, mode: Mode, names: &mut dyn FnMut(&str) -> String, rdf: &str, indent: &str, out: &mut String) {
    let class = names(&st.syms[f.class as usize]);
    let _ = write!(out, "{indent}<{class}");
    if f.id_len > 0 {
        let (full, form) = st.id_style(f);
        let lead = match (full, form) {
            (true, IdForm::Urn) => "urn:uuid:",
            (true, IdForm::Underscore) => "#_",
            (true, IdForm::Plain) => "#",
            (false, IdForm::Plain) => "",
            (false, _) => "_",
        };
        let _ = write!(out, " {rdf}:{}=\"{lead}", if full { "about" } else { "ID" });
        escape(&String::from_utf8_lossy(st.bytes(f.id_off, f.id_len)), true, out);
        out.push('"');
    }
    if props.is_empty() {
        out.push_str("/>\n");
        return;
    }
    out.push_str(">\n");
    let resource = format!("{rdf}:resource");
    for (i, p) in props.iter().enumerate() {
        let _ = write!(out, "{indent}  ");
        child(st, p, first + i, mode, names, &resource, out);
        out.push('\n');
    }
    let _ = writeln!(out, "{indent}</{class}>");
}

/// The fragment `fi` as it stands now.
pub(crate) fn fragment(st: &Store, fi: usize, mode: Mode, names: &mut dyn FnMut(&str) -> String, indent: &str, out: &mut String) {
    let range = st.frag_props(fi as u32);
    element(st, &st.frags[fi], &st.props[range.clone()], range.start, mode, names, "rdf", indent, out);
}

/// Elements as a document that declares the namespaces they use.
pub(crate) fn document(body: &str, spaces: &Spaces) -> Vec<u8> {
    let mut out = String::with_capacity(body.len() + 512);
    let _ = write!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rdf:RDF xmlns:rdf=\"{RDF}\"");
    for (prefix, space) in &spaces.0 {
        let _ = write!(out, " xmlns:{prefix}=\"");
        escape(space, true, &mut out);
        out.push('"');
    }
    out.push_str(">\n");
    out.push_str(body);
    out.push_str("</rdf:RDF>\n");
    out.into_bytes()
}

/// The fragments of a graph whose object `keep` lets through, as a CIMXML document.
pub fn graph(st: &Store, graph: usize, keep: &dyn Fn(u32) -> bool) -> Vec<u8> {
    let mut spaces = Spaces::default();
    let mut body = String::new();
    for fi in st.graph_frags(graph) {
        if keep(st.frag_res[fi]) {
            let mut names = |iri: &str| {
                // A namespace that came in with an attribute goes under the prefix asked for then.
                let space = super::rdfxml::split(iri).0;
                if let Some(asked) = st.edits.structure.prefix(graph, space).filter(|a| !spaces.0.iter().any(|(p, s)| p == a || s == space)) {
                    spaces.0.push((asked.to_string(), space.to_string()));
                }
                spaces.name(iri)
            };
            fragment(st, fi, Mode::Now, &mut names, "  ", &mut body);
        }
    }
    document(&body, &spaces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Buf, Source};
    use cimlens_model::build::{GraphBuilder, Input};

    const CIM: &str = "http://iec.ch/TC57/2013/CIM-schema-cim16#";
    const MD: &str = "http://iec.ch/TC57/61970-552/ModelDescription/1#";

    fn built() -> Input {
        let mut b = GraphBuilder::new("made_EQ.xml");
        let (model, profile, depends) = (b.sym(&format!("{MD}FullModel")), b.sym(&format!("{MD}Model.profile")), b.sym(&format!("{MD}Model.DependentOn")));
        let (breaker, level, name, container, kind) = (
            b.sym(&format!("{CIM}Breaker")),
            b.sym(&format!("{CIM}VoltageLevel")),
            b.sym(&format!("{CIM}IdentifiedObject.name")),
            b.sym(&format!("{CIM}Equipment.EquipmentContainer")),
            b.sym("http://example.org/rm#Breaker.kind"),
        );
        b.object(model, "m1");
        b.literal(profile, "http://entsoe.eu/CIM/EquipmentCore/3/1");
        b.reference(depends, "m1");
        b.object(level, "v1");
        b.literal(name, "110 kV <A & B>");
        b.object(breaker, "b1");
        b.literal(name, "Q1");
        b.reference(container, "v1");
        b.resource(kind, &format!("{CIM}Kind.x"));
        b.object(level, "v2");
        b.finish().into()
    }

    /// Every statement of the model, by object: class, then predicate and value.
    fn statements(st: &Store) -> Vec<String> {
        let mut all = Vec::new();
        for (fi, f) in st.frags.iter().enumerate() {
            let id = String::from_utf8_lossy(st.bytes(f.id_off, f.id_len)).into_owned();
            all.push(format!("{id} a {}", st.syms[f.class as usize]));
            for pi in st.frag_props(fi as u32) {
                let p = &st.props[pi];
                all.push(format!("{id} {} {} {:?}", st.syms[(p.pred & SYM_MASK) as usize], st.value(pi), (p.pred & REF != 0, p.pred & EXT != 0, st.targets[pi] != crate::parse::NONE)));
            }
        }
        all.sort();
        all
    }

    #[test]
    fn written_and_read_again_it_is_the_same_model() {
        let (made, _) = Store::build_from(vec![built()]).unwrap();
        let text = String::from_utf8(graph(&made, 0, &|_| true)).unwrap();
        assert!(text.contains("<md:FullModel rdf:about=\"urn:uuid:m1\">"));
        assert!(text.contains("<md:Model.DependentOn rdf:resource=\"urn:uuid:m1\"/>"));
        assert!(text.contains("<cim:IdentifiedObject.name>110 kV &lt;A &amp; B&gt;</cim:IdentifiedObject.name>"));
        assert!(text.contains("<cim:Equipment.EquipmentContainer rdf:resource=\"#_v1\"/>"));
        assert!(text.contains(&format!("<ns2:Breaker.kind rdf:resource=\"{CIM}Kind.x\"/>")));
        assert!(text.contains("  <cim:VoltageLevel rdf:ID=\"_v2\"/>\n"));
        let (read, _) = crate::input::build(vec![Source { name: "made_EQ.xml".into(), data: Buf::Owned(text.into_bytes()) }]).unwrap();
        assert_eq!(statements(&made), statements(&read));
    }

    #[test]
    fn only_what_is_kept() {
        let (made, _) = Store::build_from(vec![built()]).unwrap();
        let b1 = made.lookup(b"b1").unwrap();
        let text = String::from_utf8(graph(&made, 0, &|res| res == b1)).unwrap();
        assert_eq!(text.matches("rdf:ID=").count(), 1);
    }
}
