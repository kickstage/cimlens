use super::object::{same_id, MRID};
use super::*;
use crate::input::{Buf, Source};

fn session() -> Session {
    let doc = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
        <md:FullModel rdf:about="urn:uuid:m1"/>
        <cim:GeographicalRegion rdf:ID="_g"><cim:IdentifiedObject.name>DE</cim:IdentifiedObject.name></cim:GeographicalRegion>
        <cim:SubGeographicalRegion rdf:ID="_sg"><cim:IdentifiedObject.name>East</cim:IdentifiedObject.name><cim:SubGeographicalRegion.Region rdf:resource="#_g"/></cim:SubGeographicalRegion>
        <cim:Substation rdf:ID="_s2"><cim:IdentifiedObject.name>beta</cim:IdentifiedObject.name><cim:Substation.Region rdf:resource="#_sg"/></cim:Substation>
        <cim:Substation rdf:ID="_s1"><cim:IdentifiedObject.name>Alpha</cim:IdentifiedObject.name><cim:Substation.Region rdf:resource="#_sg"/></cim:Substation>
        <cim:Breaker rdf:ID="_b"><cim:Switch.kind rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#Kind.x"/><cim:Equipment.EquipmentContainer rdf:resource="#_gone"/></cim:Breaker>
    </rdf:RDF>"##;
    let (store, _) = crate::input::build(vec![Source { name: "a/b.zip!model_EQ.xml".into(), data: Buf::Owned(doc.as_bytes().to_vec()) }]).unwrap();
    Session::new(store)
}

#[test]
fn palette_ranks_by_place_in_the_hierarchy() {
    let doc = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
        <cim:RatioTapChangerTable rdf:ID="_tab"><cim:IdentifiedObject.name>T1</cim:IdentifiedObject.name></cim:RatioTapChangerTable>
        <cim:RatioTapChanger rdf:ID="_rtc"><cim:IdentifiedObject.name>T1</cim:IdentifiedObject.name><cim:RatioTapChanger.TransformerEnd rdf:resource="#_end"/><cim:RatioTapChanger.RatioTapChangerTable rdf:resource="#_tab"/></cim:RatioTapChanger>
        <cim:PowerTransformerEnd rdf:ID="_end"><cim:IdentifiedObject.name>T1</cim:IdentifiedObject.name><cim:PowerTransformerEnd.PowerTransformer rdf:resource="#_pt"/></cim:PowerTransformerEnd>
        <cim:PowerTransformer rdf:ID="_pt"><cim:IdentifiedObject.name>T1</cim:IdentifiedObject.name><cim:Equipment.EquipmentContainer rdf:resource="#_s"/></cim:PowerTransformer>
        <cim:Substation rdf:ID="_s"><cim:IdentifiedObject.name>S</cim:IdentifiedObject.name></cim:Substation>
    </rdf:RDF>"##;
    let (store, _) = crate::input::build(vec![Source { name: "m_EQ.xml".into(), data: Buf::Owned(doc.as_bytes().to_vec()) }]).unwrap();
    let mut s = Session::new(store);
    s.search(ViewId::Quick, "t1", None, None, None);
    let classes: Vec<String> = s.rows(ViewId::Quick, 0, 10).rows.into_iter().map(|r| r.tag).collect();
    assert_eq!(classes[..4], ["PowerTransformer", "PowerTransformerEnd", "RatioTapChanger", "RatioTapChangerTable"]);
    assert!(classes[4..].iter().all(|tag| tag == "attribute"), "definitions follow the objects named as typed");
}

#[test]
fn validation_finds_each_kind_of_problem() {
    let doc = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
        <md:FullModel rdf:about="urn:uuid:m1"><md:Model.profile>http://entsoe.eu/CIM/EquipmentCore/3/1</md:Model.profile></md:FullModel>
        <cim:BaseVoltage rdf:ID="_bv"><cim:IdentifiedObject.name>380</cim:IdentifiedObject.name><cim:BaseVoltage.nominalVoltage>380</cim:BaseVoltage.nominalVoltage>
            <cim:Switch.normalOpen>true</cim:Switch.normalOpen><cim:BaseVoltage.colour>red</cim:BaseVoltage.colour></cim:BaseVoltage>
        <cim:ACLineSegment rdf:ID="_l"><cim:IdentifiedObject.name>L1</cim:IdentifiedObject.name>
            <cim:ACLineSegment.r>abc</cim:ACLineSegment.r><cim:ACLineSegment.x>1</cim:ACLineSegment.x><cim:ACLineSegment.x>2</cim:ACLineSegment.x>
            <cim:Equipment.EquipmentContainer rdf:resource="#_bv"/><cim:ConductingEquipment.BaseVoltage>380</cim:ConductingEquipment.BaseVoltage>
            <cim:ConductingEquipment.Terminals rdf:resource="#_t"/></cim:ACLineSegment>
        <cim:Terminal rdf:ID="_t"><cim:IdentifiedObject.name>T</cim:IdentifiedObject.name><cim:Terminal.ConductingEquipment rdf:resource="#_l"/>
            <cim:Terminal.phases rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#PhaseCode.XYZ"/><cim:Terminal.ConnectivityNode rdf:resource="#_gone"/>
            <cim:ACDCTerminal.connected>true</cim:ACDCTerminal.connected></cim:Terminal>
        <cim:Equipment rdf:ID="_e"><cim:IdentifiedObject.name>E</cim:IdentifiedObject.name></cim:Equipment>
        <cim:Gadget rdf:ID="_x"/>
    </rdf:RDF>"##;
    let (store, _) = crate::input::build(vec![Source { name: "broken_EQ_.xml".into(), data: Buf::Owned(doc.as_bytes().to_vec()) }]).unwrap();
    let mut s = Session::new(store);
    let v = s.validate();
    let found: Vec<(&str, usize)> = v.rules.iter().map(|r| (r.id.as_str(), r.count)).collect();
    assert_eq!(
        found,
        [
            ("dangling-reference", 1),
            // Whatever required attributes the fixture leaves out; ACLineSegment.bch is checked below.
            ("missing-required", found[1].1),
            ("invalid-value", 2),
            ("invalid-enum-value", 1),
            ("wrong-target-class", 1),
            ("attribute-on-wrong-class", 1),
            ("duplicate-attribute", 1),
            ("abstract-class", 1),
            ("wrong-profile", 1),
            ("association-wrong-side", 1),
            ("unknown-class", 1),
            ("unknown-attribute", 1),
        ]
    );
    assert!(found[1].1 >= 1);
    assert_eq!(v.errors + v.warnings, found.iter().map(|f| f.1).sum::<usize>());

    let line = s.store.lookup(b"l").unwrap();
    let messages: Vec<String> = s.object(line).unwrap().problems.iter().map(|p| format!("{}: {}", p.subject, p.message)).collect();
    assert!(messages.contains(&"ACLineSegment.r: \"abc\" is not a valid Resistance (Float)".to_string()), "{messages:?}");
    assert!(messages.contains(&"Equipment.EquipmentContainer: points to a BaseVoltage, expected a EquipmentContainer".to_string()), "{messages:?}");
    assert!(messages.contains(&"ACLineSegment.x: set 2 times in one description, at most one value allowed".to_string()), "{messages:?}");
    assert!(messages.contains(&"ACLineSegment.bch: required in EQ (1..1) but not set".to_string()), "{messages:?}");
    // Short circuit attributes are not due: the header declares the core part only.
    assert!(!messages.iter().any(|m| m.starts_with("ACLineSegment.r0")), "{messages:?}");

    let rules = s.rows(ViewId::Problems, 0, 50).rows;
    assert_eq!(rules.len(), 12);
    assert_eq!((rules[0].label.as_str(), rules[0].level, rules[0].kids), ("Reference to a missing object", Some("error"), 1));
    s.toggle(ViewId::Problems, 0);
    s.toggle(ViewId::Problems, 1);
    let rows = s.rows(ViewId::Problems, 0, 3).rows;
    assert_eq!((rows[1].label.as_str(), rows[2].label.as_str(), rows[2].res), ("Terminal.ConnectivityNode", "T", s.store.lookup(b"t")));
    assert_eq!(s.problems_filter("gadget", u16::MAX), 1);
    assert_eq!(s.problems_filter("", 2), 0);
}

#[test]
fn schema_meets_model() {
    let mut s = session();
    assert_eq!(s.summary().schema.as_deref(), Some("CGMES 2.4.15"));
    let breaker = s.store.lookup(b"b").unwrap();
    let o = s.object(breaker).unwrap();
    assert!(o.class_known && o.class_doc.contains("switching device"));
    assert!(o.missing.iter().any(|m| m.name == "IdentifiedObject.name" && m.required));
    assert!(o.missing.iter().all(|m| m.name != MRID) && o.implied_mrid.is_some());
    assert!(same_id(b"_AB-1", b"ab-1") && same_id(b"urn:uuid:ab-1", b"ab-1") && !same_id(b"ab-2", b"ab-1"));
    let known: Vec<(&str, bool)> = o.fragments[0].props.iter().map(|p| (p.name.as_str(), p.known)).collect();
    assert_eq!(known, [("Switch.kind", false), ("Equipment.EquipmentContainer", true)]);

    let def = s.define("http://iec.ch/TC57/2013/CIM-schema-cim16#Breaker").unwrap();
    assert_eq!((def.kind, def.instances), ("class", 1));
    assert_eq!(def.parents[0].name, "ProtectedSwitch");
    assert!(def.members.iter().any(|m| m.name == "open" && m.owner == "Switch" && m.profiles == ["SSH"]));

    // Beside the line of inheritance: who refers to its classes and whom they refer to.
    let analog = s.define("http://iec.ch/TC57/2013/CIM-schema-cim16#Analog").unwrap();
    let near: Vec<(&str, &str, bool, &str, &str)> = analog.related.iter().map(|r| (r.class.name.as_str(), r.at.rsplit('#').next().unwrap(), r.out, r.mult.as_str(), r.back.as_str())).collect();
    assert!(near.contains(&("AnalogValue", "Analog", false, "0..n", "1")), "{near:?}");
    assert!(near.contains(&("PowerSystemResource", "Measurement", true, "1..1", "0..n")), "{near:?}");

    assert!(s.schema_filter("", u16::MAX) > 3);
    assert_eq!(s.schema_filter("aclinesegment bch", u16::MAX), 1);
    assert_eq!(s.rows(ViewId::Schema, 0, 5).rows[0].label, "ACLineSegment.bch");

    s.search(ViewId::Quick, "rateds", None, None, None);
    let found = s.rows(ViewId::Quick, 0, 50).rows;
    assert!(found.len() > 1 && found.len() <= DEFINITIONS_SHOWN && found.iter().all(|r| r.label.ends_with(".ratedS") && r.def.is_some()), "attributes by name");
    s.search(ViewId::Quick, "breaker", None, None, None);
    assert_eq!(s.rows(ViewId::Quick, 0, 1).rows[0].def.as_deref(), Some("http://iec.ch/TC57/2013/CIM-schema-cim16#Breaker"));
    assert_eq!(s.search(ViewId::Quick, ":breaker", None, None, None).total, 1, "a class filter lists objects only");
    assert_eq!(s.search(ViewId::Search, "rateds", None, None, None).total, 0);
}

#[test]
fn profile_filter() {
    let mut s = session();
    // The test file names no profile in its header or name.
    assert_eq!(s.profiles().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["EQ"]);
    assert_eq!(s.search(ViewId::Search, "", None, None, Some(1)).total, s.store.resource_count());
    assert_eq!(s.search(ViewId::Search, "", None, None, Some(2)).total, 0);
}

fn labels(s: &Session, v: ViewId) -> Vec<String> {
    s.rows(v, 0, 100).rows.into_iter().map(|r| format!("{}{}", " ".repeat(r.depth as usize), r.label)).collect()
}

#[test]
fn hierarchy_expands_and_collapses() {
    let mut s = session();
    assert_eq!(labels(&s, ViewId::Hierarchy), ["DE"]);
    assert_eq!(s.toggle(ViewId::Hierarchy, 0), 2);
    assert_eq!(s.toggle(ViewId::Hierarchy, 1), 4);
    assert_eq!(labels(&s, ViewId::Hierarchy), ["DE", " East", "  Alpha", "  beta"]);
    assert_eq!(s.toggle(ViewId::Hierarchy, 3), 4, "leaf does not expand");
    assert_eq!(s.toggle(ViewId::Hierarchy, 0), 1);
    assert_eq!(s.toggle(ViewId::Hierarchy, 0), 2, "collapsing drops nested state");
}

#[test]
fn classes_models_search_and_detail() {
    let mut s = session();
    assert_eq!(labels(&s, ViewId::Classes), ["Breaker", "FullModel", "GeographicalRegion", "SubGeographicalRegion", "Substation"]);
    s.toggle(ViewId::Classes, 4);
    assert_eq!(labels(&s, ViewId::Classes)[5..], [" Alpha", " beta"]);
    assert_eq!(labels(&s, ViewId::Models), ["model_EQ.xml"]);
    let v = ViewId::Search;
    assert_eq!(s.search(v, " alp ", None, None, None).total, 1);
    assert_eq!(labels(&s, v), ["Alpha"]);
    assert_eq!(s.rows(v, 0, 1).rows[0].path, "DE / East");
    assert_eq!(s.search(v, "s a", None, None, None).total, 3, "terms are ANDed: sg/East, s1/Alpha, s2/beta");
    assert_eq!(s.search(v, "s alpha", None, None, None).total, 1);
    assert_eq!(s.search(v, "", Some("substation"), None, None).total, 2);
    assert_eq!(labels(&s, v), ["Alpha", "beta"]);
    assert_eq!(s.search(v, ":subst", None, None, None).total, 2);
    assert_eq!(s.search(v, ":region e", None, None, None).total, 2, "DE and East");
    assert_eq!(s.search(v, "urn:uuid:s1", None, None, None).total, 1);
    assert_eq!(s.search(v, "#_s1", None, None, None).total, 1);
    let g = s.store.lookup(b"g").unwrap();
    assert_eq!(s.search(v, "", None, Some(g), None).total, 3, "sub-region and both substations");
    assert_eq!(s.search(v, "beta", None, Some(g), None).total, 1);
    assert_eq!(s.search(v, "de", None, Some(g), None).total, 0, "the container itself is not inside");
    assert_eq!(s.search(v, "", Some("Substation"), Some(g), None).total, 2);
    assert_eq!(s.search(v, "", None, None, None).total, 0);
    assert_eq!(s.search(ViewId::Quick, "e", None, None, None).total, 3 + DEFINITIONS_SHOWN);
    assert_eq!(labels(&s, ViewId::Quick)[DEFINITIONS_SHOWN..], ["DE", "East", "beta"], "outermost first");
    assert_eq!(labels(&s, v).len(), 0, "the palette leaves the search list alone");
    assert!(s.classes().iter().any(|c| c.name == "Substation" && c.count == 2));
    assert_eq!(s.object(g).unwrap().contains, 1);

    let sg = s.store.lookup(b"sg").unwrap();
    let o = s.object(sg).unwrap();
    assert_eq!((o.label.as_str(), o.class.as_str()), ("East", "SubGeographicalRegion"));
    assert_eq!(o.fragments[0].props[1].kind, "ref");
    assert_eq!(o.fragments[0].props[1].value, "DE");
    assert_eq!(o.incoming.len(), 1);
    assert_eq!((o.incoming[0].name.as_str(), o.incoming[0].total), ("Substation.Region", 2));

    let b = s.object(s.store.lookup(b"b").unwrap()).unwrap();
    assert_eq!((b.fragments[0].props[0].kind, b.fragments[0].props[0].value.as_str()), ("enum", "Kind.x"));
    assert_eq!(b.fragments[0].props[1].kind, "dangling");
    assert_eq!(s.summary().dangling, 1);
    assert!(s.object(999).is_none());
    let s1 = s.store.lookup(b"s1").unwrap();
    let path: Vec<String> = s.object(s1).unwrap().path.into_iter().map(|p| p.label).collect();
    assert_eq!(path, ["DE", "East"]);
}

#[test]
fn reveal_expands_down_to_the_object() {
    let mut s = session();
    let s2 = s.store.lookup(b"s2").unwrap();
    assert_eq!(s.reveal(s2), Some(3));
    assert_eq!(labels(&s, ViewId::Hierarchy), ["DE", " East", "  Alpha", "  beta"]);
    assert_eq!(s.reveal(s2), Some(3), "already expanded");
    let g = s.store.lookup(b"g").unwrap();
    assert_eq!(s.reveal(g), Some(0));
    let b = s.store.lookup(b"b").unwrap();
    assert_eq!(s.reveal(b), None, "not in the containment tree");
}

#[test]
fn problems_are_a_table_that_follows_their_filter() {
    use crate::table::{Table, PROBLEMS};
    let doc = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
        <md:FullModel rdf:about="urn:uuid:m1"><md:Model.profile>http://entsoe.eu/CIM/EquipmentCore/3/1</md:Model.profile></md:FullModel>
        <cim:ACLineSegment rdf:ID="_l"><cim:IdentifiedObject.name>L1</cim:IdentifiedObject.name><cim:ACLineSegment.r>abc</cim:ACLineSegment.r></cim:ACLineSegment>
        <cim:Terminal rdf:ID="_t"><cim:IdentifiedObject.name>T</cim:IdentifiedObject.name><cim:Terminal.ConnectivityNode rdf:resource="#_gone"/></cim:Terminal>
    </rdf:RDF>"##;
    let (store, _) = crate::input::build(vec![Source { name: "broken_EQ_.xml".into(), data: Buf::Owned(doc.as_bytes().to_vec()) }]).unwrap();
    let mut s = Session::new(store);
    s.validate();
    let all = s.problems_filter("", u16::MAX);
    let table = Table::build(&s, PROBLEMS).unwrap();
    let info = table.info(&s);
    assert!(info.problems);
    assert_eq!(info.total, all);
    assert_eq!(info.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Object", "Class", "Level", "Rule", "About", "Message", "mRID"]);
    let rows = table.rows(&s, 0, all);
    assert!(
        rows.iter().any(|r| r.res.is_some() && r.cells[0].text == "L1" && r.cells[1].text == "ACLineSegment" && r.cells[4].text.ends_with("ACLineSegment.r") && r.cells[6].text.ends_with('l')),
        "{:?}",
        rows.iter().map(|r| r.cells.iter().map(|c| c.text.clone()).collect::<Vec<_>>()).collect::<Vec<_>>()
    );

    let left = s.problems_filter("Terminal", u16::MAX);
    assert!(left > 0 && left < all);
    let table = Table::build(&s, PROBLEMS).unwrap();
    assert_eq!(table.info(&s).total, left);
    assert!(table.rows(&s, 0, left).iter().all(|r| r.cells[1].text == "Terminal" || r.cells[4].text.contains("Terminal")));
    let mut csv = Vec::new();
    assert_eq!(table.csv(&s, &mut csv).unwrap(), left);
    assert!(String::from_utf8(csv).unwrap().lines().next().unwrap().ends_with("mRID,Object,Class,Level,Rule,About,Message"));
}

#[test]
fn findings_from_outside_join_the_problems_and_go_with_an_edit() {
    use crate::fixtures::{prop, store, EQ};
    let mut s = Session::new(store(&[("m_EQ.xml", EQ)]));
    let about = |rule: &str| RuleResult { set: "set".into(), rule: rule.into(), title: rule.into(), level: "warning", focus: "urn:uuid:l1".into(), message: "said".into(), ..Default::default() };
    let own = s.validate().errors + s.validate().warnings;
    // Each source replaces what it found before; the list shows what all of them found.
    assert_eq!(s.set_rule_results(&[about("a"), about("b")]).from_rules, 2);
    assert_eq!(s.set_findings("plugin/check", vec![about("c")]).from_rules, 3);
    assert_eq!(s.set_findings("plugin/check", Vec::new()).from_rules, 2);
    assert!(s.rows(ViewId::Problems, 0, 50).rows.len() >= 2);

    // An edit does away with all findings; the list is read meanwhile, and they come back without those from outside.
    let name = prop(&s.store, "l1", ".name");
    s.store.set(vec![(name, "other".into())]).unwrap();
    s.edited();
    assert_eq!(s.problems_filter("", u16::MAX), 0);
    assert!(s.rows(ViewId::Problems, 0, 50).rows.is_empty());
    let again = s.validate();
    assert_eq!((again.from_rules, again.errors + again.warnings), (0, own));
    assert_eq!(s.set_findings("plugin/check", vec![about("c")]).from_rules, 1);
}
