//! A small model for tests, and ways to get at it.

use crate::input::{Buf, Source};
use crate::parse::SYM_MASK;
use crate::store::Store;

pub fn store(files: &[(&str, &str)]) -> Store {
    let sources = files.iter().map(|(name, doc)| Source { name: name.to_string(), data: Buf::Owned(doc.as_bytes().to_vec()) }).collect();
    crate::input::build(sources).unwrap().0
}

pub const EQ: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
  <md:FullModel rdf:about="urn:uuid:m1">
    <md:Model.scenarioTime>2026-01-01T00:00:00Z</md:Model.scenarioTime>
    <md:Model.modelingAuthoritySet>http://tso.example/</md:Model.modelingAuthoritySet>
    <md:Model.profile>http://entsoe.eu/CIM/EquipmentCore/3/1</md:Model.profile>
  </md:FullModel>
  <cim:ACLineSegment rdf:ID="_l1">
    <cim:IdentifiedObject.name>A &amp; B</cim:IdentifiedObject.name>
    <cim:ACLineSegment.r>1.5</cim:ACLineSegment.r>
    <cim:IdentifiedObject.description/>
  </cim:ACLineSegment>
  <cim:Breaker rdf:ID="_b1">
    <cim:Switch.kind rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#Kind.open"/>
    <cim:Equipment.EquipmentContainer rdf:resource="#_l1"/>
  </cim:Breaker>
</rdf:RDF>"##;

/// Index of the property of `id` whose name ends with `suffix`.
pub fn prop(st: &Store, id: &str, suffix: &str) -> u32 {
    let res = st.lookup(id.as_bytes()).unwrap();
    let fi = st.fragments(res)[0];
    st.frag_props(fi).find(|&pi| st.syms[(st.props[pi].pred & SYM_MASK) as usize].ends_with(suffix)).unwrap() as u32
}
