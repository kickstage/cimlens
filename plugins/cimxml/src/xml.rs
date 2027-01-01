//! An object as the files write it: its element from each file that has one,
//! byte for byte, with what changed since in place. What no file has is
//! shown as it would be written.

use crate::codec::rdfxml::Spaces;
use crate::codec::text::Text;
use crate::codec::write::{self, Mode};
use crate::names::file_name;
use crate::store::Store;
use serde::Serialize;

#[derive(Serialize)]
pub struct XmlOut {
    pub file: String,
    pub text: String,
}

/// The elements that describe `res`, one per file, in the order of the files.
pub fn object_xml(st: &Store, res: u32) -> Vec<XmlOut> {
    st.fragments(res).iter().filter_map(|&fi| element(st, fi)).collect()
}

/// Where the element of a fragment begins in its file, if it is the file's, and its bytes as the object stands now.
pub(crate) fn element_bytes(st: &Store, fi: u32) -> Option<(Option<usize>, Vec<u8>)> {
    Text::new(st, st.frags[fi as usize].graph as usize, Mode::Now)?.element(fi as usize)
}

fn element(st: &Store, fi: u32) -> Option<XmlOut> {
    let file = st.frags[fi as usize].graph as usize;
    let name = file_name(&st.graphs[file].name).to_string();
    let written = |text: &str| Some(XmlOut { file: name.clone(), text: text.trim_end().to_string() });
    if !st.graphs[file].is_text() {
        // Not read from a file: written as it would be.
        let mut text = String::new();
        let mut spaces = Spaces::default();
        write::fragment(st, fi as usize, Mode::Now, &mut |iri| spaces.name(iri), "", &mut text);
        return written(&text);
    }
    let (start, out) = element_bytes(st, fi)?;
    // Added to the file since: there is no indentation of its own to take off.
    let Some(start) = start else { return written(&String::from_utf8_lossy(&out)) };
    let data: &[u8] = &st.graphs[file].data;

    // The element keeps its inner indentation and loses what it stood indented by in the file.
    let indent = data[..start].iter().rev().take_while(|&&b| b == b' ' || b == b'\t').count();
    let text = String::from_utf8_lossy(&out);
    let text = text
        .lines()
        .enumerate()
        .map(|(i, line)| {
            let lead = line.len() - line.trim_start_matches([' ', '\t']).len();
            if i == 0 {
                line
            } else {
                &line[lead.min(indent)..]
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some(XmlOut { file: file_name(&st.graphs[file].name).to_string(), text })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{prop, store, EQ};

    const SSH: &str = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
	<cim:ACLineSegment rdf:about="#_l1"><cim:Equipment.inService>true</cim:Equipment.inService></cim:ACLineSegment>
	<cim:Breaker rdf:about="#_b1"/>
</rdf:RDF>"##;

    #[test]
    fn an_object_shows_as_its_files_write_it() {
        let mut st = store(&[("a.zip!m_EQ.xml", EQ), ("m_SSH.xml", SSH)]);
        st.set(vec![(prop(&st, "l1", ".name"), "C < D".to_string())]).unwrap();
        let line = object_xml(&st, st.lookup(b"l1").unwrap());
        assert_eq!(line.iter().map(|x| x.file.as_str()).collect::<Vec<_>>(), ["m_EQ.xml", "m_SSH.xml"]);
        assert_eq!(
            line[0].text,
            "<cim:ACLineSegment rdf:ID=\"_l1\">\n  <cim:IdentifiedObject.name>C &lt; D</cim:IdentifiedObject.name>\n  <cim:ACLineSegment.r>1.5</cim:ACLineSegment.r>\n  <cim:IdentifiedObject.description/>\n</cim:ACLineSegment>"
        );
        assert_eq!(line[1].text, "<cim:ACLineSegment rdf:about=\"#_l1\"><cim:Equipment.inService>true</cim:Equipment.inService></cim:ACLineSegment>");
        let breaker = object_xml(&st, st.lookup(b"b1").unwrap());
        assert_eq!(breaker[1].text, "<cim:Breaker rdf:about=\"#_b1\"/>");
        assert!(breaker[0].text.ends_with("</cim:Breaker>"));
    }
}
