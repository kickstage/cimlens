//! Difference models (IEC 61970-552) and edited files.
//!
//! A difference model says how to get from one model to another: the
//! statements to take away (`dm:reverseDifferences`) and the ones to add
//! (`dm:forwardDifferences`). Edits made here are written that way, one
//! document per file that changed, or as the files themselves with the new
//! values in place. A difference model from elsewhere can be applied to the
//! loaded model as far as it changes values the model has; what it adds or
//! removes besides is reported and left out.

use cimlens_cimxml::codec::rdfxml::{about, escape, statement, Spaces, RDF};
use cimlens_cimxml::parse::decode;
use cimlens_model::names::{bare, file_name, local};
use cimlens_model::parse::{EXT, REF, SYM_MASK};
use cimlens_model::store::Store;
use serde::Serialize;
use std::fmt::Write as _;

pub use cimlens_cimxml::codec::rdfxml::MD;
pub const DM: &str = "http://iec.ch/TC57/61970-552/DifferenceModel/1#";

// What a difference is made of is defined with what plugins are written against: they answer with one.
pub use cimlens_plugin::{Difference, Stmt, Value};

/// A document ready to be written.
#[derive(Serialize)]
pub struct FileOut {
    pub name: String,
    /// The loaded file it belongs to.
    pub source: String,
    pub text: String,
}

/// What applying a difference model did.
#[derive(Serialize, Debug, Default)]
pub struct ImportReport {
    /// Statements in the forward differences.
    pub statements: usize,
    pub applied: usize,
    /// Statements the model satisfies already.
    pub unchanged: usize,
    /// Applied although the model did not have the value the difference expects to replace.
    pub conflicts: Vec<String>,
    /// Left out, with the reason; the first `SHOWN` of `skipped_total`.
    pub skipped: Vec<String>,
    pub skipped_total: usize,
}

const SHOWN: usize = 200;

// ---------------------------------------------------------------- reading

struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, String)>,
    close: bool,
    empty: bool,
    /// Just past the `>`.
    end: usize,
}

/// The next element tag at or after `from`; comments, processing instructions and CDATA are passed over.
fn next_tag(s: &str, mut from: usize) -> Result<Option<Tag<'_>>, String> {
    loop {
        let Some(lt) = s[from..].find('<').map(|i| from + i) else { return Ok(None) };
        let rest = &s[lt..];
        for (open, close) in [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>"), ("<!", ">")] {
            if rest.starts_with(open) {
                from = lt + rest.find(close).ok_or("unterminated markup")? + close.len();
                break;
            }
        }
        if from > lt {
            continue;
        }
        let close = rest.starts_with("</");
        let body_start = lt + if close { 2 } else { 1 };
        // A `>` inside an attribute value does not end the tag.
        let mut quote = None;
        let mut gt = None;
        for (i, c) in s[body_start..].char_indices() {
            match (quote, c) {
                (None, '"' | '\'') => quote = Some(c),
                (Some(q), c) if q == c => quote = None,
                (None, '>') => {
                    gt = Some(body_start + i);
                    break;
                }
                _ => {}
            }
        }
        let gt = gt.ok_or("unterminated tag")?;
        let empty = s[..gt].ends_with('/');
        let body = &s[body_start..gt - empty as usize];
        let name_end = body.find(char::is_whitespace).unwrap_or(body.len());
        let mut attrs = Vec::new();
        let mut rest = body[name_end..].trim_start();
        while let Some(eq) = rest.find('=') {
            let key = rest[..eq].trim();
            let after = rest[eq + 1..].trim_start();
            let Some(q) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else { return Err(format!("attribute {key} without a quoted value")) };
            let len = after[1..].find(q).ok_or("unterminated attribute value")?;
            attrs.push((key, decode(&after[1..1 + len])));
            rest = after[len + 2..].trim_start();
        }
        return Ok(Some(Tag { name: &body[..name_end], attrs, close, empty, end: gt + 1 }));
    }
}

/// Read the forward and reverse differences of a difference model document.
pub fn parse(xml: &str) -> Result<Difference, String> {
    let mut spaces: Vec<(String, String)> = Vec::new();
    let resolve = |spaces: &[(String, String)], name: &str| -> String {
        let (prefix, local) = name.split_once(':').unwrap_or(("", name));
        let space = spaces.iter().rev().find(|(p, _)| p == prefix).map_or("", |(_, iri)| iri.as_str());
        format!("{space}{local}")
    };
    let attr = |tag: &Tag, local: &str| tag.attrs.iter().find(|(k, _)| k.rsplit(':').next() == Some(local)).map(|(_, v)| v.clone());

    let mut out = Difference::default();
    // 0: outside; 1: forward; 2: reverse.
    let mut section = 0;
    let mut found = false;
    let mut subject: Option<String> = None;
    let mut pos = 0;
    while let Some(tag) = next_tag(xml, pos)? {
        pos = tag.end;
        for (k, v) in &tag.attrs {
            if let Some(prefix) = k.strip_prefix("xmlns:") {
                spaces.push((prefix.to_string(), v.clone()));
            } else if *k == "xmlns" {
                spaces.push((String::new(), v.clone()));
            }
        }
        let local_name = tag.name.rsplit(':').next().unwrap_or(tag.name);
        if matches!(local_name, "forwardDifferences" | "reverseDifferences") && subject.is_none() {
            found = true;
            section = if tag.close || tag.empty {
                0
            } else if local_name == "forwardDifferences" {
                1
            } else {
                2
            };
            continue;
        }
        if section == 0 {
            continue;
        }
        let list = if section == 1 { &mut out.forward } else { &mut out.reverse };
        match &subject {
            None if tag.close => return Err(format!("unexpected </{}>", tag.name)),
            None => {
                let id = attr(&tag, "about").or_else(|| attr(&tag, "ID")).ok_or_else(|| format!("<{}> names no object", tag.name))?;
                let id = bare(&id).to_string();
                let class = resolve(&spaces, tag.name);
                if class != format!("{RDF}Description") {
                    list.push(Stmt { subject: id.clone(), pred: format!("{RDF}type"), value: Value::Resource(class) });
                }
                if !tag.empty {
                    subject = Some(id);
                }
            }
            Some(_) if tag.close => subject = None,
            Some(id) => {
                let pred = resolve(&spaces, tag.name);
                let value = if let Some(resource) = attr(&tag, "resource") {
                    Value::Resource(resource)
                } else if tag.empty {
                    Value::Literal(String::new())
                } else {
                    let close = format!("</{}", tag.name);
                    let len = xml[pos..].find(&close).ok_or_else(|| format!("<{}> is not closed", tag.name))?;
                    let text = decode(&xml[pos..pos + len]);
                    pos += len;
                    Value::Literal(text)
                };
                list.push(Stmt { subject: id.clone(), pred, value });
                if !tag.empty {
                    // The property's own end tag.
                    pos = next_tag(xml, pos)?.ok_or("unexpected end of document")?.end;
                }
            }
        }
    }
    if !found {
        return Err("This is not a difference model: it has neither forward nor reverse differences".into());
    }
    Ok(out)
}

/// Apply the value changes of a difference to the loaded model, as one step.
pub fn apply(store: &mut Store, diff: &Difference) -> Result<ImportReport, String> {
    let mut report = ImportReport { statements: diff.forward.len(), ..Default::default() };
    let skip = |report: &mut ImportReport, why: String| {
        report.skipped_total += 1;
        if report.skipped.len() < SHOWN {
            report.skipped.push(why);
        }
    };
    let type_iri = format!("{RDF}type");
    let mut values = Vec::new();
    for s in &diff.forward {
        let attribute = local(&s.pred);
        if s.pred == type_iri {
            skip(&mut report, format!("{}: adding objects is not supported", s.subject));
            continue;
        }
        let Some(res) = store.lookup(s.subject.as_bytes()) else {
            skip(&mut report, format!("{} {attribute}: the object is not in the loaded model", s.subject));
            continue;
        };
        let found: Vec<usize> = store.fragments(res).iter().flat_map(|&fi| store.frag_props(fi)).filter(|&pi| store.syms[(store.props[pi].pred & SYM_MASK) as usize] == s.pred).collect();
        let [pi] = found[..] else {
            let why = if found.is_empty() { "is not set in the loaded model, and adding attributes is not supported" } else { "is set more than once" };
            skip(&mut report, format!("{} {attribute}: {why}", s.subject));
            continue;
        };
        let pred = store.props[pi].pred;
        let now = if pred & REF != 0 { String::from_utf8_lossy(store.text(pi)).into_owned() } else { store.value(pi).into_owned() };
        let new = match &s.value {
            Value::Literal(v) if pred & REF == 0 => v.clone(),
            Value::Resource(v) if pred & REF != 0 && pred & EXT != 0 => v.clone(),
            Value::Resource(v) if pred & REF != 0 => {
                if bare(v) == now {
                    report.unchanged += 1;
                } else {
                    skip(&mut report, format!("{} {attribute}: changing a reference to another object is not supported", s.subject));
                }
                continue;
            }
            _ => {
                skip(
                    &mut report,
                    format!(
                        "{} {attribute}: the difference gives a {} where the model has a {}",
                        s.subject,
                        if pred & REF == 0 { "reference" } else { "text value" },
                        if pred & REF == 0 { "text value" } else { "reference" }
                    ),
                );
                continue;
            }
        };
        if new == now {
            report.unchanged += 1;
            continue;
        }
        if !store.editable(pi) {
            skip(&mut report, format!("{} {attribute}: an empty element cannot be given a value yet", s.subject));
            continue;
        }
        let expected = diff.reverse.iter().find(|r| r.subject == s.subject && r.pred == s.pred).map(|r| match &r.value {
            Value::Literal(v) | Value::Resource(v) => v,
        });
        if let Some(old) = expected.filter(|old| **old != now) {
            report.conflicts.push(format!("{} {attribute}: the difference replaces \"{old}\", the model had \"{now}\"", s.subject));
        }
        values.push((pi as u32, new));
    }
    for r in &diff.reverse {
        if !diff.forward.iter().any(|s| s.subject == r.subject && s.pred == r.pred) {
            let what = if r.pred == type_iri { "removing objects is not supported".to_string() } else { format!("{}: removing attributes is not supported", local(&r.pred)) };
            skip(&mut report, format!("{} {what}", r.subject));
        }
    }
    report.applied = store.set(values)?;
    Ok(report)
}

// ---------------------------------------------------------------- writing

/// The header of a difference model for one loaded file: what the file's own header says carries over,
/// and the difference supersedes that model.
pub fn header(store: &Store, file: usize, created: &str) -> String {
    let source = file_name(&store.graphs[file].name);
    let mut header = String::new();
    let _ = writeln!(header, "    <md:Model.created>{created}</md:Model.created>");
    let model = store.frags.iter().enumerate().find(|(_, f)| f.graph as usize == file && store.syms[f.class as usize].ends_with("Model"));
    if let Some((fi, f)) = model {
        for pi in store.frag_props(fi as u32) {
            let p = &store.props[pi];
            let name = local(&store.syms[(p.pred & SYM_MASK) as usize]);
            if p.pred & REF != 0 && name == "Model.DependentOn" {
                let _ = writeln!(header, "    <md:Model.DependentOn rdf:resource=\"{}\"/>", about(store, p.off, p.len));
            } else if p.pred & REF == 0 && matches!(name, "Model.scenarioTime" | "Model.modelingAuthoritySet" | "Model.profile" | "Model.version") {
                header.push_str(&format!("    <md:{name}>"));
                escape(&store.original(pi), false, &mut header);
                let _ = writeln!(header, "</md:{name}>");
            }
        }
        let _ = writeln!(header, "    <md:Model.Supersedes rdf:resource=\"{}\"/>", cimlens_cimxml::codec::write::refer(store, &String::from_utf8_lossy(store.bytes(f.id_off, f.id_len))));
    }
    let _ = writeln!(header, "    <md:Model.description>Changes to {source}, written by CIMlens</md:Model.description>");
    header
}

/// A difference model document: its header, and the statements to take away and to add.
/// `spaces` are the namespaces the statements were written with.
pub fn document(spaces: &Spaces, id: &str, header: &str, reverse: &str, forward: &str) -> String {
    let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rdf:RDF");
    let _ = write!(text, " xmlns:rdf=\"{RDF}\" xmlns:md=\"{MD}\" xmlns:dm=\"{DM}\"");
    for (prefix, space) in &spaces.0 {
        if prefix != "md" {
            let _ = write!(text, " xmlns:{prefix}=\"{space}\"");
        }
    }
    let _ = write!(text, ">\n  <dm:DifferenceModel rdf:about=\"urn:uuid:{id}\">\n{header}");
    let _ = write!(text, "    <dm:reverseDifferences rdf:parseType=\"Statements\">\n{reverse}    </dm:reverseDifferences>\n");
    let _ = write!(text, "    <dm:forwardDifferences rdf:parseType=\"Statements\">\n{forward}    </dm:forwardDifferences>\n");
    text.push_str("  </dm:DifferenceModel>\n</rdf:RDF>\n");
    text
}

/// The edited values as difference models: one per loaded file that has some.
/// `created` and `id` give each its `Model.created` and identifier. A file that
/// objects were added to or removed from is left out: it is compared as a whole,
/// which is the caller's to do.
pub fn difference_models(store: &Store, created: &str, mut id: impl FnMut() -> String) -> Vec<FileOut> {
    let props = store.edits.props();
    let mut out = Vec::new();
    for group in props.chunk_by(|a, b| store.prop_graph(*a as usize) == store.prop_graph(*b as usize)) {
        let file = store.prop_graph(group[0] as usize);
        if store.edits.structure.touched(file) {
            continue;
        }
        let source = file_name(&store.graphs[file].name);
        let mut spaces = Spaces::default();
        let file_value = |prop: usize| {
            if store.props[prop].pred & REF != 0 {
                String::from_utf8_lossy(store.bytes(store.props[prop].off, store.props[prop].len)).into_owned()
            } else {
                store.original(prop).into_owned()
            }
        };

        let mut sections = [String::new(), String::new()];
        for frag in group.chunk_by(|a, b| store.frag_of(*a as usize) == store.frag_of(*b as usize)) {
            let f = &store.frags[store.frag_of(frag[0] as usize) as usize];
            let subject = cimlens_cimxml::codec::write::refer(store, &String::from_utf8_lossy(store.bytes(f.id_off, f.id_len)));
            for (forward, section) in sections.iter_mut().enumerate() {
                section.push_str("      <rdf:Description rdf:about=\"");
                escape(&subject, true, section);
                section.push_str("\">\n");
                for &prop in frag {
                    let value = if forward == 1 { store.value(prop as usize).into_owned() } else { file_value(prop as usize) };
                    statement(store, prop as usize, &value, &mut spaces, section);
                }
                section.push_str("      </rdf:Description>\n");
            }
        }

        let header = header(store, file, created);

        let [reverse, forward] = &sections;
        let text = document(&spaces, &id(), &header, reverse, forward);

        let stem = source.rsplit_once('.').map_or(source, |(stem, _)| stem);
        out.push(FileOut { name: format!("{stem}_DIFF.xml"), source: source.to_string(), text });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cimlens_cimxml::codec::edited_files;
    use cimlens_cimxml::fixtures::{prop, store, EQ};

    const KIND: &str = "http://iec.ch/TC57/2013/CIM-schema-cim16#Kind.closed";

    fn edited() -> Store {
        let mut st = store(&[("a/b.zip!m_EQ.xml", EQ)]);
        let values = vec![(prop(&st, "l1", ".name"), "C < D".to_string()), (prop(&st, "l1", ".r"), "2.5".to_string()), (prop(&st, "b1", ".kind"), KIND.to_string())];
        st.set(values).unwrap();
        st
    }

    #[test]
    fn edits_are_written_as_a_difference_model_that_reads_back() {
        let st = edited();
        let files = difference_models(&st, "2026-02-03T04:05:06Z", || "d1".to_string());
        assert_eq!(files.len(), 1);
        let (name, text) = (&files[0].name, &files[0].text);
        assert_eq!(name, "m_EQ_DIFF.xml");
        for part in [
            "<dm:DifferenceModel rdf:about=\"urn:uuid:d1\">",
            "<md:Model.created>2026-02-03T04:05:06Z</md:Model.created>",
            "<md:Model.Supersedes rdf:resource=\"urn:uuid:m1\"/>",
            "<md:Model.profile>http://entsoe.eu/CIM/EquipmentCore/3/1</md:Model.profile>",
            "xmlns:cim=\"http://iec.ch/TC57/2013/CIM-schema-cim16#\"",
            "<rdf:Description rdf:about=\"#_l1\">",
        ] {
            assert!(text.contains(part), "{part} in\n{text}");
        }

        let d = parse(text).unwrap();
        let cim = "http://iec.ch/TC57/2013/CIM-schema-cim16#";
        let stmt = |s: &str, p: &str, v: Value| Stmt { subject: s.into(), pred: format!("{cim}{p}"), value: v };
        assert_eq!(
            d.forward,
            [stmt("l1", "IdentifiedObject.name", Value::Literal("C < D".into())), stmt("l1", "ACLineSegment.r", Value::Literal("2.5".into())), stmt("b1", "Switch.kind", Value::Resource(KIND.into()))]
        );
        assert_eq!(d.reverse[0], stmt("l1", "IdentifiedObject.name", Value::Literal("A & B".into())));
        assert_eq!(d.reverse.len(), 3);

        // Applied to the untouched model it gives the edited one, as a single step.
        let mut fresh = store(&[("m_EQ.xml", EQ)]);
        let report = apply(&mut fresh, &d).unwrap();
        assert_eq!((report.applied, report.unchanged, report.skipped_total, report.conflicts.len()), (3, 0, 0, 0));
        assert_eq!(edited_files(&fresh)[0].1, edited_files(&st)[0].1);
        fresh.undo();
        assert_eq!(fresh.edit_state().changes, 0);
        // Applied again to the edited model there is nothing left to do.
        let mut st = st;
        assert_eq!(apply(&mut st, &d).unwrap().unchanged, 3);
    }

    #[test]
    fn edited_files_differ_only_in_the_values() {
        let st = edited();
        let files = edited_files(&st);
        assert_eq!(files[0].0, "m_EQ.xml");
        let expect = EQ.replace("A &amp; B", "C &lt; D").replace(">1.5<", ">2.5<").replace("Kind.open", "Kind.closed");
        assert_eq!(String::from_utf8_lossy(&files[0].1), expect);
        // The written file loads and holds the new values.
        let again = store(&[("m_EQ.xml", &expect)]);
        assert_eq!(again.value(prop(&again, "l1", ".name") as usize), "C < D");
        assert!(edited_files(&again).is_empty());
    }

    #[test]
    fn what_a_difference_adds_or_removes_is_reported() {
        let doc = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#" xmlns:dm="http://iec.ch/TC57/61970-552/DifferenceModel/1#">
          <dm:DifferenceModel rdf:about="urn:uuid:x">
            <dm:forwardDifferences rdf:parseType="Statements">
              <cim:Breaker rdf:about="#_new"><cim:IdentifiedObject.name>N</cim:IdentifiedObject.name></cim:Breaker>
              <rdf:Description rdf:about="#_l1">
                <cim:ACLineSegment.r>9</cim:ACLineSegment.r>
                <cim:ACLineSegment.x>1</cim:ACLineSegment.x>
              </rdf:Description>
              <rdf:Description rdf:about="#_b1"><cim:Equipment.EquipmentContainer rdf:resource="#_l1"/><cim:Equipment.EquipmentContainer rdf:resource="#_other"/></rdf:Description>
            </dm:forwardDifferences>
            <dm:reverseDifferences rdf:parseType="Statements">
              <rdf:Description rdf:about="#_l1"><cim:ACLineSegment.r>7</cim:ACLineSegment.r><cim:IdentifiedObject.name>A &amp; B</cim:IdentifiedObject.name></rdf:Description>
            </dm:reverseDifferences>
          </dm:DifferenceModel>
        </rdf:RDF>"##;
        let mut st = store(&[("m_EQ.xml", EQ)]);
        let report = apply(&mut st, &parse(doc).unwrap()).unwrap();
        assert_eq!((report.statements, report.applied, report.unchanged, report.skipped_total), (6, 1, 1, 5), "{report:?}");
        assert_eq!(report.conflicts, ["l1 ACLineSegment.r: the difference replaces \"7\", the model had \"1.5\""]);
        assert_eq!(st.value(prop(&st, "l1", ".r") as usize), "9");
        assert!(parse("<rdf:RDF><cim:Breaker rdf:ID=\"_a\"/></rdf:RDF>").is_err(), "a full model is not a difference");
    }
}
