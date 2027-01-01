//! The store, changed and asked through models read from CIMXML: what these tests check is the model's,
//! and what they are written in is this crate's.

use cimlens_cimxml::fixtures::{prop, store, EQ};
use cimlens_cimxml::input::{self, Buf, Source};
use cimlens_model::build::{Built, GraphBuilder};
use cimlens_model::edit::EditState;
use cimlens_model::source::{DataSource, Loaded, Param, Registry, Values};
use cimlens_model::store::Store;
use cimlens_plugin::File;

fn src(name: &str, body: &str) -> Source {
    let doc = format!("<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:cim=\"http://iec.ch/TC57/2013/CIM-schema-cim16#\">{body}</rdf:RDF>");
    Source { name: name.into(), data: Buf::Owned(doc.into_bytes()) }
}

#[test]
fn profiles_merge_and_references_resolve() {
    let eq = src(
        "eq",
        r##"<cim:Substation rdf:ID="_s1"><cim:IdentifiedObject.name>Nord &amp; S&#252;d</cim:IdentifiedObject.name></cim:Substation>
            <cim:VoltageLevel rdf:ID="_v1"><cim:VoltageLevel.Substation rdf:resource="#_s1"/></cim:VoltageLevel>
            <cim:VoltageLevel rdf:ID="_v2"><cim:VoltageLevel.Substation rdf:resource="#_missing"/></cim:VoltageLevel>"##,
    );
    let ssh = src("ssh", r##"<cim:Substation rdf:about="urn:uuid:s1"><cim:IdentifiedObject.description>x</cim:IdentifiedObject.description></cim:Substation>"##);
    let (store, _) = input::build(vec![eq, ssh]).unwrap();
    assert_eq!(store.resource_count(), 3);
    let s1 = store.lookup(b"s1").unwrap();
    assert_eq!(store.fragments(s1).len(), 2);
    assert_eq!(store.incoming(s1).len(), 1);
    assert_eq!(store.dangling(), 1);
    assert_eq!(store.literal(s1, "#IdentifiedObject.name").unwrap(), "Nord & Süd");
    assert_eq!(store.search("NORD", 10), (1, vec![s1]));
    assert_eq!(store.search("v", 10).0, 2);
    assert_eq!(store.search("nothing", 10).0, 0);
}

#[test]
fn edits_show_everywhere_and_can_be_taken_back() {
    let mut st = store(&[("m_EQ.xml", EQ)]);
    let (name, r) = (prop(&st, "l1", ".name"), prop(&st, "l1", ".r"));
    assert_eq!(st.edit_state(), EditState { changes: 0, can_undo: false, can_redo: false });

    assert_eq!(st.set(vec![(r, "2.5".into())]), Ok(1));
    assert_eq!(st.set(vec![(name, "C < D".into()), (r, "3".into())]), Ok(2));
    assert_eq!((st.value(r as usize).as_ref(), st.value(name as usize).as_ref()), ("3", "C < D"));
    assert_eq!(st.literal(st.lookup(b"l1").unwrap(), ".name").unwrap(), "C < D");
    assert_eq!(st.set(vec![(r, "3".into())]), Ok(0), "the value it has already is no step");
    assert_eq!(st.edits.revision(), 2, "each step counts, what changes nothing does not");

    assert!(st.undo().is_some());
    assert_eq!((st.value(r as usize).as_ref(), st.value(name as usize).as_ref()), ("2.5", "A & B"));
    assert_eq!(st.edit_state(), EditState { changes: 1, can_undo: true, can_redo: true });
    assert!(st.redo().is_some() && st.redo().is_none());
    assert_eq!(st.value(r as usize), "3");

    // Typing the file's value back leaves nothing changed; a new step drops what could be redone.
    st.undo();
    assert_eq!(st.set(vec![(r, "1.5".into())]), Ok(1));
    assert_eq!(st.edit_state(), EditState { changes: 0, can_undo: true, can_redo: false });
    st.undo();
    assert_eq!(st.revert(&[r, name]), 1);
    assert_eq!(st.value(r as usize), "1.5");
}

#[test]
fn only_values_with_a_place_in_the_file_can_be_edited() {
    let mut st = store(&[("m_EQ.xml", EQ)]);
    let kind = prop(&st, "b1", ".kind");
    assert!(st.editable(kind as usize));
    assert!(!st.editable(prop(&st, "b1", ".EquipmentContainer") as usize), "a reference to an object");
    assert!(!st.editable(prop(&st, "l1", ".description") as usize), "an empty element");
    assert!(st.set(vec![(kind, "not an iri".into())]).is_err());
    assert_eq!(st.set(vec![(kind, "http://iec.ch/TC57/2013/CIM-schema-cim16#Kind.closed".into())]), Ok(1));
    assert_eq!(st.text(kind as usize), b"http://iec.ch/TC57/2013/CIM-schema-cim16#Kind.closed");
}

const SSH: &str = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
<cim:Breaker rdf:about="#_b1"><cim:Switch.open>true</cim:Switch.open></cim:Breaker>
</rdf:RDF>"##;
const CIM: &str = "http://iec.ch/TC57/2013/CIM-schema-cim16#";

fn built() -> Built {
    let mut b = GraphBuilder::new("made_EQ.xml");
    let (breaker, level, name, container, kind) = (
        b.sym(&format!("{CIM}Breaker")),
        b.sym(&format!("{CIM}VoltageLevel")),
        b.sym(&format!("{CIM}IdentifiedObject.name")),
        b.sym(&format!("{CIM}Equipment.EquipmentContainer")),
        b.sym(&format!("{CIM}Breaker.kind")),
    );
    b.object(level, "v1");
    b.literal(name, "110 kV <A & B>");
    b.object(breaker, "b1");
    b.literal(name, "Q1");
    b.reference(container, "v1");
    b.resource(kind, &format!("{CIM}Kind.x"));
    b.finish()
}

#[test]
fn a_built_graph_and_a_file_are_one_model() {
    let file = Source { name: "m_SSH.xml".into(), data: Buf::Owned(SSH.as_bytes().to_vec()) };
    let (store, _) = Store::build_from(vec![built().into(), input::text(file)]).unwrap();
    let (b1, v1) = (store.lookup(b"b1").unwrap(), store.lookup(b"v1").unwrap());
    // The breaker is described by both: the built graph and the file.
    assert_eq!(store.fragments(b1).len(), 2);
    assert_eq!(store.literal(b1, "#Switch.open").as_deref(), Some("true"));
    assert_eq!(store.literal(v1, "#IdentifiedObject.name").as_deref(), Some("110 kV <A & B>"));
    assert_eq!(store.incoming(v1).len(), 1);
    assert_eq!(store.dangling(), 0);
    assert_eq!(store.search("q1", 10).0, 1);
    assert_eq!((store.graphs[0].is_text(), store.graphs[1].is_text()), (false, true));
    // The same class in both is one symbol.
    assert_eq!(store.syms.iter().filter(|s| s.ends_with("#Breaker")).count(), 1);
}

const LEVELS: &str = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
<cim:Substation rdf:ID="_s1"><cim:IdentifiedObject.name>North</cim:IdentifiedObject.name></cim:Substation>
<cim:VoltageLevel rdf:ID="_v1"><cim:VoltageLevel.Substation rdf:resource="#_s1"/></cim:VoltageLevel>
</rdf:RDF>"##;

struct Fake;

impl DataSource for Fake {
    fn id(&self) -> &str {
        "fake"
    }
    fn title(&self) -> &str {
        "Fake"
    }
    fn params(&self) -> Vec<Param> {
        vec![Param::text("host", "Host", "localhost"), Param::secret("password", "Password")]
    }
    fn load(&self, values: &Values, progress: &dyn Fn(&str)) -> Result<Loaded, String> {
        progress("reading");
        Ok(Loaded { graphs: vec![File::text("fake_EQ.xml", LEVELS).into()], title: values["host"].clone(), notes: Vec::new() })
    }
}

#[test]
fn a_source_feeds_the_store() {
    let registry = Registry::new(vec![Box::new(Fake)]);
    assert_eq!(registry.list().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["fake"]);
    let values: Values = [("host".to_string(), "db".to_string()), ("password".to_string(), "x".to_string())].into();
    let steps = std::sync::Mutex::new(Vec::new());
    let loaded = registry.load("fake", &values, &|s| steps.lock().unwrap().push(s.to_string())).unwrap();
    assert_eq!((loaded.title.as_str(), steps.lock().unwrap().as_slice()), ("db", ["reading".to_string()].as_slice()));
    let (store, _) = Store::build_from(loaded.graphs.into_iter().map(input::part).collect()).unwrap();
    let level = store.lookup(b"v1").unwrap();
    assert_eq!(store.incoming(store.lookup(b"s1").unwrap()).len(), 1);
    assert!(store.syms[store.class(level) as usize].ends_with("#VoltageLevel"));
}

#[test]
fn required_values_and_secrets() {
    let registry = Registry::new(vec![Box::new(Fake)]);
    assert_eq!(registry.load("fake", &Values::new(), &|_| {}).err().unwrap(), "Host is missing");
    assert!(registry.load("none", &Values::new(), &|_| {}).err().unwrap().starts_with("There is no data source \"none\""));
    let values: Values = [("host".to_string(), "db".to_string()), ("password".to_string(), "x".to_string())].into();
    assert_eq!(registry.storable("fake", &values).into_iter().collect::<Vec<_>>(), [("host".to_string(), "db".to_string())]);
}
