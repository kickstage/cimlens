//! Writes a loaded model as plain RDF (N-Triples), the form rule engines and
//! other RDF tools take.
//!
//! CIMXML gives every value as untyped text. Rule sets compare numbers and
//! check datatypes, so literals are typed here from the schema, the way the
//! standard's own datatype mapping does.

use crate::parse::{EXT, NONE, REF, SYM_MASK};
use crate::schema::{ClassKind, Schema};
use crate::store::Store;
use std::io::{self, Write};

pub const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// XSD datatype for a CIM primitive; `None` leaves the literal a plain string.
pub fn xsd(primitive: &str) -> Option<&'static str> {
    Some(match primitive {
        "Float" => "float",
        "Decimal" => "decimal",
        "Integer" => "integer",
        "Boolean" => "boolean",
        "DateTime" => "dateTime",
        "Date" => "date",
        "MonthDay" => "gMonthDay",
        _ => return None,
    })
}

/// Per model symbol: the XSD datatype its literals get.
pub fn literal_types(store: &Store, schema: Option<&Schema>) -> Vec<Option<&'static str>> {
    store
        .syms
        .iter()
        .map(|iri| {
            let sc = schema?;
            let prop = &sc.props[sc.prop(iri)? as usize];
            let class = &sc.classes[prop.datatype? as usize];
            match class.kind {
                ClassKind::Datatype => xsd(&class.primitive),
                ClassKind::Primitive => xsd(&class.name),
                _ => None,
            }
        })
        .collect()
}

fn escape(text: &str, out: &mut Vec<u8>) {
    for c in text.chars() {
        match c {
            '\\' => out.extend_from_slice(b"\\\\"),
            '"' => out.extend_from_slice(b"\\\""),
            '\n' => out.extend_from_slice(b"\\n"),
            '\r' => out.extend_from_slice(b"\\r"),
            c => out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
}

/// IRIs may not hold these; ids are taken from files, so make sure.
fn iri(text: &str, out: &mut Vec<u8>) {
    for c in text.chars() {
        if matches!(c, '<' | '>' | '"' | '{' | '}' | '|' | '^' | '`' | '\\') || c <= ' ' {
            out.extend_from_slice(format!("%{:02X}", c as u32).as_bytes());
        } else {
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
}

/// Objects are named `urn:uuid:<id>`, whatever form the files used.
fn object_iri(id: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(b"<urn:uuid:");
    iri(&String::from_utf8_lossy(id), out);
    out.push(b'>');
}

/// Write every statement of the model; returns how many.
pub fn ntriples(store: &Store, schema: Option<&Schema>, out: &mut impl Write) -> io::Result<usize> {
    ntriples_of(store, schema, &[], &|_| true, out)
}

/// The XSD datatypes literals can be given.
const XSD_TYPES: [&str; 12] = ["float", "double", "decimal", "integer", "int", "boolean", "dateTime", "date", "gMonthDay", "anyURI", "duration", "time"];

/// `iri` as one of the XSD datatypes literals are written with.
pub fn xsd_type(iri: &str) -> Option<&'static str> {
    let name = iri.strip_prefix(XSD)?;
    XSD_TYPES.iter().copied().find(|t| *t == name)
}

/// Write the statements of the descriptions (fragments) `keep` accepts, for
/// example those of one profile's files. `more_types` gives datatypes for
/// attributes the schema gives none (attribute IRI, XSD datatype IRI), such
/// as those of the model header.
pub fn ntriples_of(store: &Store, schema: Option<&Schema>, more_types: &[(String, String)], keep: &dyn Fn(u32) -> bool, out: &mut impl Write) -> io::Result<usize> {
    let mut types = literal_types(store, schema);
    for (sym, iri) in store.syms.iter().enumerate() {
        if types[sym].is_none() {
            types[sym] = more_types.iter().find(|(attribute, _)| attribute == iri).and_then(|(_, datatype)| xsd_type(datatype));
        }
    }
    let mut line = Vec::with_capacity(512);
    let mut count = 0;
    for res in 0..store.resource_count() as u32 {
        let mut subject = Vec::with_capacity(64);
        object_iri(store.id(res), &mut subject);
        let mut classes: Vec<u32> = store.fragments(res).iter().filter(|&&f| keep(f)).map(|&f| store.frags[f as usize].class).collect();
        if classes.is_empty() {
            continue;
        }
        classes.sort_unstable();
        classes.dedup();
        for class in classes {
            line.clear();
            line.extend_from_slice(&subject);
            line.extend_from_slice(format!(" <{RDF_TYPE}> <").as_bytes());
            iri(&store.syms[class as usize], &mut line);
            line.extend_from_slice(b"> .\n");
            out.write_all(&line)?;
            count += 1;
        }
        for &fi in store.fragments(res).iter().filter(|&&f| keep(f)) {
            for pi in store.frag_props(fi) {
                let p = &store.props[pi];
                let sym = (p.pred & SYM_MASK) as usize;
                line.clear();
                line.extend_from_slice(&subject);
                line.extend_from_slice(b" <");
                iri(&store.syms[sym], &mut line);
                line.extend_from_slice(b"> ");
                if p.pred & REF == 0 {
                    line.push(b'"');
                    let value = store.value(pi);
                    // Typed values are compared as numbers and dates; stray whitespace would make them invalid.
                    escape(if types[sym].is_some() { value.trim() } else { &value }, &mut line);
                    line.push(b'"');
                    if let Some(t) = types[sym] {
                        line.extend_from_slice(format!("^^<{XSD}{t}>").as_bytes());
                    }
                } else if p.pred & EXT != 0 {
                    line.push(b'<');
                    iri(&String::from_utf8_lossy(store.text(pi)), &mut line);
                    line.push(b'>');
                } else if store.targets[pi] != NONE {
                    // The file may write the reference differently from the object's own id.
                    object_iri(store.id(store.targets[pi]), &mut line);
                } else {
                    object_iri(store.bytes(p.off, p.len), &mut line);
                }
                line.extend_from_slice(b" .\n");
                out.write_all(&line)?;
                count += 1;
            }
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Buf, Source};

    #[test]
    fn typed_literals_and_stable_names() {
        let doc = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
            <cim:ACLineSegment rdf:ID="_l1"><cim:IdentifiedObject.name>A "quoted" name</cim:IdentifiedObject.name>
                <cim:ACLineSegment.r> 1.5 </cim:ACLineSegment.r><cim:Equipment.aggregate>false</cim:Equipment.aggregate>
                <cim:ConductingEquipment.BaseVoltage rdf:resource="#_bv"/></cim:ACLineSegment>
            <cim:Terminal rdf:about="#_t"><cim:Terminal.phases rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#PhaseCode.ABC"/></cim:Terminal>
        </rdf:RDF>"##;
        let (store, _) = crate::input::build(vec![Source { name: "x_EQ_.xml".into(), data: Buf::Owned(doc.as_bytes().to_vec()) }]).unwrap();
        let schema = Schema::detect(&store.syms);
        let mut out = Vec::new();
        let n = ntriples(&store, schema.as_ref(), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        let cim = "http://iec.ch/TC57/2013/CIM-schema-cim16#";
        assert_eq!(n, 7);
        for expected in [
            format!("<urn:uuid:l1> <{RDF_TYPE}> <{cim}ACLineSegment> ."),
            format!("<urn:uuid:l1> <{cim}IdentifiedObject.name> \"A \\\"quoted\\\" name\" ."),
            format!("<urn:uuid:l1> <{cim}ACLineSegment.r> \"1.5\"^^<{XSD}float> ."),
            format!("<urn:uuid:l1> <{cim}Equipment.aggregate> \"false\"^^<{XSD}boolean> ."),
            format!("<urn:uuid:l1> <{cim}ConductingEquipment.BaseVoltage> <urn:uuid:bv> ."),
            format!("<urn:uuid:t> <{cim}Terminal.phases> <{cim}PhaseCode.ABC> ."),
        ] {
            assert!(text.lines().any(|l| l == expected), "missing: {expected}\n{text}");
        }
    }
}
