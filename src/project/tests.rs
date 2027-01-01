use super::*;

const CIM: &str = "http://iec.ch/TC57/CIM100#";
const NS: &str = "http://example.org/ext#";

fn project() -> Project {
    let mut p = Project::new("ext", "Our extension", NS, "ext").unwrap();
    p.apply(Op::PutClass {
        class: PClass {
            name: "CoolingKind".into(),
            kind: ENUMERATION.into(),
            values: vec![PValue { name: "ONAN".into(), doc: String::new() }, PValue { name: "ONAF".into(), doc: "Forced air.".into() }],
            ..Default::default()
        },
        was: None,
    })
    .unwrap();
    p.apply(Op::PutClass {
        class: PClass { name: "Gadget".into(), kind: CLASS.into(), parent: format!("{CIM}IdentifiedObject"), doc: "A thing of <ours> & theirs.".into(), ..Default::default() },
        was: None,
    })
    .unwrap();
    for (class, name, datatype, assoc, mult, profile) in [
        (format!("{CIM}PowerTransformer"), "coolingType", format!("{NS}CoolingKind"), false, "0..1", "EQ"),
        (format!("{CIM}PowerTransformer"), "assetOwner", format!("{CIM}String"), false, "1..1", "EQ"),
        (format!("{NS}Gadget"), "size", format!("{CIM}Float"), false, "0..1", "SSH"),
        (format!("{NS}Gadget"), "Substation", format!("{CIM}Substation"), true, "1..1", "EQ"),
    ] {
        p.apply(Op::PutAttr { attr: PAttr { class, name: name.into(), datatype, assoc, mult: mult.into(), profile: profile.into(), ..Default::default() }, was: None }).unwrap();
    }
    p.apply(Op::Override { iri: format!("{CIM}PowerTransformer.isPartOfGeneratorUnit"), mult: Some("1..1".into()) }).unwrap();
    p
}

fn merged(p: &Project) -> Schema {
    let base = crate::input::unzip("cgmes-3.0.zip", schema::bundled_zip("3.0").unwrap()).unwrap();
    let mut sc = Schema::from_parts("CGMES 3.0 + ext".into(), vec![], vec![(base, true), (p.sources(), true)]).unwrap();
    p.tighten(&mut sc);
    sc
}

#[test]
fn the_project_joins_the_schema_as_rdfs() {
    let p = project();
    let sc = merged(&p);
    let eq = schema::profile_bits("_EQ_");

    let gadget = &sc.classes[sc.class(&format!("{NS}Gadget")).unwrap() as usize];
    assert_eq!((gadget.kind, gadget.package.as_str(), gadget.doc.as_str()), (ClassKind::Concrete, "Our extension", "A thing of <ours> & theirs."));
    assert_eq!(sc.lineage(sc.class(&gadget.iri).unwrap()).len(), 2);
    // Declared in EQ, and in SSH where one of its attributes lives.
    assert_eq!(schema::profile_names(gadget.profiles), ["EQ", "SSH"]);

    let kind = &sc.classes[sc.class(&format!("{NS}CoolingKind")).unwrap() as usize];
    assert_eq!((kind.kind, kind.values.len()), (ClassKind::Enum, 2));

    let cooling = &sc.props[sc.prop(&format!("{NS}PowerTransformer.coolingType")).unwrap() as usize];
    assert_eq!(sc.classes[cooling.domain as usize].name, "PowerTransformer");
    assert_eq!((cooling.assoc, sc.type_of(cooling).0.as_str(), cooling.mult.as_str(), cooling.profiles), (false, "CoolingKind", "0..1", eq));

    let owner = &sc.props[sc.prop(&format!("{NS}PowerTransformer.assetOwner")).unwrap() as usize];
    assert_eq!((sc.type_of(owner).0.as_str(), owner.required_in()), ("String", eq));

    let station = &sc.props[sc.prop(&format!("{NS}Gadget.Substation")).unwrap() as usize];
    assert!(station.assoc && station.used);
    assert_eq!(sc.classes[station.range.unwrap() as usize].name, "Substation");

    let size = &sc.props[sc.prop(&format!("{NS}Gadget.size")).unwrap() as usize];
    assert_eq!(schema::profile_names(size.profiles), ["SSH"]);

    // The standard's attribute is optional; the project requires it.
    let unit = &sc.props[sc.prop(&format!("{CIM}PowerTransformer.isPartOfGeneratorUnit")).unwrap() as usize];
    assert_eq!((unit.mult.as_str(), unit.mult_text().as_str()), ("1..1", "1..1"));
    assert_ne!(unit.required_in(), 0);
}

#[test]
fn changes_are_checked_and_follow_a_renamed_class() {
    let mut p = project();
    let before = p.clone();
    assert!(p.apply(Op::PutAttr { attr: PAttr { class: format!("{NS}Gadget"), name: "size".into(), mult: "0..1".into(), ..Default::default() }, was: None }).is_err());
    assert!(p.apply(Op::PutAttr { attr: PAttr { class: format!("{NS}Gadget"), name: "bad name".into(), mult: "0..1".into(), ..Default::default() }, was: None }).is_err());
    assert!(p.apply(Op::PutAttr { attr: PAttr { class: format!("{NS}Gadget"), name: "x".into(), mult: "2..3".into(), ..Default::default() }, was: None }).is_err());
    assert!(p.apply(Op::Rename { title: "x".into(), namespace: "nonsense".into(), prefix: "x".into() }).is_err());
    assert_eq!(p, before);

    let gadget = p.class(&format!("{NS}Gadget")).unwrap().clone();
    p.apply(Op::PutClass { class: PClass { iri: String::new(), name: "Widget".into(), ..gadget }, was: Some(format!("{NS}Gadget")) }).unwrap();
    assert!(p.attr(&format!("{NS}Widget.size")).is_some() && p.attr(&format!("{NS}Gadget.size")).is_none());

    p.apply(Op::Drop { iri: format!("{NS}Widget") }).unwrap();
    assert!(p.attributes.iter().all(|a| a.class != format!("{NS}Widget")));
    p.apply(Op::Override { iri: format!("{CIM}PowerTransformer.isPartOfGeneratorUnit"), mult: None }).unwrap();
    assert!(p.overrides.is_empty());
}

#[test]
fn export_writes_rdfs_shacl_and_the_project() {
    let p = project();
    let sc = merged(&p);
    let files = p.export(Some(&sc));
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["ext_EQ.rdf", "ext_SSH.rdf", "ext_constraints.ttl", "ext.project.json"]);
    let eq = &files[0].1;
    // An enumeration is the range of its attribute, as the standard writes it.
    assert!(eq.contains("<rdfs:range rdf:resource=\"#CoolingKind\"/>"));
    assert!(eq.contains("<cims:dataType rdf:resource=\"http://iec.ch/TC57/CIM100#String\"/>"));
    let shacl = &files[2].1;
    assert!(shacl.contains("sh:targetClass <http://iec.ch/TC57/CIM100#PowerTransformer>"));
    assert!(shacl.contains(
        "sh:path <http://example.org/ext#PowerTransformer.assetOwner> ;\n    sh:name \"PowerTransformer.assetOwner\" ;\n    sh:minCount 1 ;\n    sh:maxCount 1 ;\n    sh:datatype xsd:string ;"
    ));
    assert!(shacl.contains("sh:in ( <http://example.org/ext#CoolingKind.ONAN> <http://example.org/ext#CoolingKind.ONAF> )"));
    assert!(shacl.contains("sh:path <http://iec.ch/TC57/CIM100#PowerTransformer.isPartOfGeneratorUnit> ;"));
    let back: Project = serde_json::from_str(&files[3].1).unwrap();
    assert_eq!(back, p);
}

const MODEL: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/CIM100#" xmlns:ext="http://example.org/ext#">
  <cim:Substation rdf:ID="_s1"><cim:IdentifiedObject.name>North</cim:IdentifiedObject.name></cim:Substation>
  <cim:PowerTransformer rdf:ID="_t1"><cim:IdentifiedObject.name>T1</cim:IdentifiedObject.name>
<ext:PowerTransformer.assetOwner>Us</ext:PowerTransformer.assetOwner>
<ext:PowerTransformer.coolingType rdf:resource="http://example.org/ext#CoolingKind.ONAF"/>
<ext:PowerTransformer.overloadFactor>1.25</ext:PowerTransformer.overloadFactor></cim:PowerTransformer>
  <cim:PowerTransformer rdf:ID="_t2"><cim:IdentifiedObject.name>T2</cim:IdentifiedObject.name>
<ext:PowerTransformer.coolingType rdf:resource="http://example.org/ext#CoolingKind.ONAN"/></cim:PowerTransformer>
  <ext:Gadget rdf:ID="_g1"><cim:IdentifiedObject.name>G</cim:IdentifiedObject.name>
<ext:Gadget.Substation rdf:resource="#_s1"/><ext:Gadget.count>3</ext:Gadget.count></ext:Gadget>
</rdf:RDF>"##;

#[test]
fn definitions_are_worked_out_from_the_model() {
    let (store, _) = crate::input::build(vec![Source { name: "model_EQ.xml".into(), data: Buf::Owned(MODEL.as_bytes().to_vec()) }]).unwrap();
    let mut session = crate::view::Session::with_schema(store, Schema::bundled("3.0"));
    session.validate();
    let (store, sc, problems) = (&session.store, session.schema.as_ref().unwrap(), session.problems().unwrap());

    let found = undefined(store, problems);
    let names: Vec<(&str, &str, usize)> = found.iter().map(|u| (u.kind, u.name.as_str(), u.uses)).collect();
    assert!(names.contains(&("class", "Gadget", 1)));
    assert!(names.contains(&("attribute", "PowerTransformer.coolingType", 2)));
    assert_eq!(found.len(), 6);

    let mut p = Project::new("ext", "Our extension", NS, "ext").unwrap();
    // One at a time, then the rest.
    assert_eq!(infer(&mut p, store, sc, problems, &[format!("{NS}PowerTransformer.assetOwner")]).unwrap(), 1);
    assert_eq!(infer(&mut p, store, sc, problems, &[]).unwrap(), 5);
    assert_eq!(infer(&mut p, store, sc, problems, &[]).unwrap(), 0);

    let attr = |name: &str| p.attributes.iter().find(|a| a.iri == format!("{NS}{name}")).unwrap();
    let owner = attr("PowerTransformer.assetOwner");
    assert_eq!(
        (owner.class.as_str(), owner.name.as_str(), owner.datatype.as_str(), owner.mult.as_str(), owner.profile.as_str()),
        ("http://iec.ch/TC57/CIM100#PowerTransformer", "assetOwner", "http://iec.ch/TC57/CIM100#String", "0..1", "EQ")
    );
    assert_eq!(attr("PowerTransformer.overloadFactor").datatype, format!("{CIM}Float"));
    assert_eq!(attr("Gadget.count").datatype, format!("{CIM}Integer"));
    let station = attr("Gadget.Substation");
    assert!(station.assoc && station.datatype == format!("{CIM}Substation") && station.class == format!("{NS}Gadget"));
    // The enumeration comes with the attribute that uses it, with the values the model has.
    let kind = p.class(&format!("{NS}CoolingKind")).unwrap();
    assert_eq!((kind.kind.as_str(), kind.values.iter().map(|v| v.name.as_str()).collect::<Vec<_>>()), (ENUMERATION, vec!["ONAF", "ONAN"]));
    assert_eq!(p.class(&format!("{NS}Gadget")).unwrap().parent, format!("{CIM}IdentifiedObject"));

    // Read against the standard plus the project, the model has nothing unknown left.
    let mut session = session;
    session.set_schema(Some(merged(&p)));
    session.validate();
    assert!(undefined(&session.store, session.problems().unwrap()).is_empty());
    assert!(session.findings_about(&p.iris()).is_empty());

    // The class page counts who sets what.
    let def = session.define(&format!("{CIM}PowerTransformer")).unwrap();
    let set = |name: &str| def.members.iter().find(|m| m.name == name).unwrap().set;
    assert_eq!((def.population, set("assetOwner"), set("coolingType"), set("name")), (2, 1, 2, 2));

    // Made required, the attribute is missed on the transformer that does not set it.
    let owner = p.attr(&format!("{NS}PowerTransformer.assetOwner")).unwrap().clone();
    p.apply(Op::PutAttr { attr: PAttr { mult: "1..1".into(), ..owner.clone() }, was: Some(owner.iri.clone()) }).unwrap();
    session.set_schema(Some(merged(&p)));
    let about = session.findings_about(&p.iris());
    assert_eq!(about.len(), 1);
    assert_eq!((about[0].level, about[0].subject.as_str(), about[0].iri.as_str(), about[0].count), ("error", "PowerTransformer.assetOwner", owner.iri.as_str(), 1));
}
