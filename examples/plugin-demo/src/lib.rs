//! An example of a CIMlens plugin, with one of each thing a plugin can bring:
//! an export, a check, two commands, and an answer for a user interface of
//! its own (`app/examples/demo.tsx`).
//!
//! A build of CIMlens has it by starting with it:
//! `cimlens_app::run(context, vec![Box::new(cimlens_plugin_demo::Demo)])`.
//! The `demo` feature of `cimlens-app` does just that.

use cimlens_plugin::{Check, Command, Context, Difference, Exporter, File, Finding, Host, Level, Menu, Needs, Outcome, Param, Plugin, Stmt, Table, Value as Said, Values};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const NAME: &str = "IdentifiedObject.name";

pub struct Demo;

// Built for wasm32-wasip2, the crate is a plugin to install; `export_plugin!` is all that takes.
#[cfg(target_family = "wasm")]
cimlens_plugin::export_plugin!(Demo);

impl Plugin for Demo {
    fn id(&self) -> &str {
        "demo"
    }

    fn title(&self) -> &str {
        "Demo"
    }

    fn register(&self, host: &mut Host) {
        host.exporter(ObjectList);
        host.check(SameName);
        host.command(Rename);
        host.command(Census);
    }

    /// What the panel on an object's page asks: how many objects refer to the one on show.
    fn call(&self, cx: &Context, method: &str, _payload: Value) -> Result<Value, String> {
        match method {
            "referrers" => {
                let id = cx.selected.as_deref().ok_or("no object on show")?;
                Ok(json!({ "count": cx.model.incoming(id).len() }))
            }
            other => Err(format!("Demo has no method {other}")),
        }
    }
}

/// The name of a class or attribute without its namespace.
fn local(iri: &str) -> &str {
    iri.rsplit(['#', '/']).next().unwrap_or(iri)
}

/// Every object with its class and name, as one CSV file.
struct ObjectList;

impl Exporter for ObjectList {
    fn id(&self) -> &str {
        "object-list"
    }

    fn title(&self) -> &str {
        "Object List as CSV"
    }

    fn params(&self) -> Vec<Param> {
        vec![Param::text("class", "Only class", "").optional(), Param::choice("separator", "Separator", &[";", ","])]
    }

    fn export(&self, cx: &Context, values: &Values) -> Result<Vec<File>, String> {
        let only = values.get("class").map(|c| c.trim()).filter(|c| !c.is_empty());
        let sep = values.get("separator").map_or(";", String::as_str);
        let quoted = |text: &str| format!("\"{}\"", text.replace('"', "\"\""));
        let mut text = format!("id{sep}class{sep}name\n");
        // One pass over the model for all of it, instead of a question per object.
        for row in cx.model.scan(only, &[NAME]) {
            let name = row.values[0].as_deref().unwrap_or_default();
            text.push_str(&format!("{}{sep}{}{sep}{}\n", quoted(&row.id), local(&row.class), quoted(name)));
        }
        cx.progress("Writing the list");
        Ok(vec![File::text("objects.csv", text)])
    }
}

/// Objects of one class that go by the same name.
struct SameName;

impl Check for SameName {
    fn id(&self) -> &str {
        "same-name"
    }

    fn title(&self) -> &str {
        "Find Objects with the Same Name"
    }

    fn run(&self, cx: &Context, _: &Values) -> Result<Vec<Finding>, String> {
        let mut named: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        for mut row in cx.model.scan(None, &[NAME]) {
            if let Some(name) = row.values[0].take().filter(|n| !n.is_empty()) {
                named.entry((row.class, name)).or_default().push(row.id);
            }
        }
        let attribute = cx.model.iri(NAME);
        Ok(named
            .into_iter()
            .filter(|(_, all)| all.len() > 1)
            .flat_map(|((_, name), all)| {
                let others = all.len() - 1;
                let attribute = attribute.clone();
                all.into_iter().map(move |id| (id, name.clone(), others, attribute.clone()))
            })
            .map(|(id, name, others, attribute)| Finding {
                rule: "same-name".into(),
                title: "Name used more than once in a class".into(),
                doc: "Several objects of one class go by the same name. They are told apart by identifier only, which is hard on people.".into(),
                level: Level::Warning,
                object: Some(id),
                attribute,
                message: format!("\"{name}\" is also the name of {others} other {}", if others == 1 { "object" } else { "objects" }),
                ..Default::default()
            })
            .collect())
    }
}

/// Give the object on show another name. The plugin says what to change; CIMlens changes it.
struct Rename;

impl Command for Rename {
    fn id(&self) -> &str {
        "rename"
    }

    fn title(&self) -> &str {
        "Rename"
    }

    fn menu(&self) -> Menu {
        Menu::Object
    }

    fn needs(&self) -> Needs {
        Needs::Object
    }

    fn params(&self) -> Vec<Param> {
        vec![Param::text("name", "New name", "")]
    }

    fn run(&self, cx: &Context, values: &Values) -> Result<Outcome, String> {
        let subject = cx.selected.clone().ok_or("There is no object on show")?;
        let pred = cx.model.iri(NAME).ok_or("This model names nothing")?;
        let before = cx.model.literal(&subject, NAME).ok_or("This object has no name to change")?;
        let name = values.get("name").cloned().unwrap_or_default();
        let stmt = |value: String| Stmt { subject: subject.clone(), pred: pred.clone(), value: Said::Literal(value) };
        Ok(Outcome { reveal: Some(subject.clone()), changes: Some(Difference { forward: vec![stmt(name)], reverse: vec![stmt(before)] }), ..Default::default() })
    }
}

/// How many objects each class has, as a table.
struct Census;

impl Command for Census {
    fn id(&self) -> &str {
        "census"
    }

    fn title(&self) -> &str {
        "Count Objects by Class"
    }

    fn run(&self, cx: &Context, _: &Values) -> Result<Outcome, String> {
        let mut rows = cx.model.classes();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then(local(&a.0).cmp(local(&b.0))));
        // The first object of each class, to go to from its row.
        let first = |class: &str| cx.model.objects(Some(local(class)), 0, 1).into_iter().next().map(|o| o.id);
        Ok(Outcome {
            message: Some(format!("{} objects in {} classes. A row leads to the first object of its class.", cx.model.count(), rows.len())),
            table: Some(Table {
                columns: vec!["Class".into(), "Objects".into()],
                objects: rows.iter().map(|r| first(&r.0)).collect(),
                rows: rows.iter().map(|r| vec![local(&r.0).to_string(), r.1.to_string()]).collect(),
            }),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cimlens::plugin::{context, settle, Plugins};
    use cimlens::view::Session;
    use cimlens_cimxml::fixtures::{prop, store, EQ};

    fn values(pairs: &[(&str, &str)]) -> Values {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn the_demo_does_one_of_each() {
        let plugins = Plugins::new(Vec::new(), vec![Box::new(Demo)]);
        assert_eq!(plugins.entries().iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["demo/object-list", "demo/same-name", "demo/rename", "demo/census"]);

        let twin = EQ.replace("</rdf:RDF>", "<cim:ACLineSegment rdf:ID=\"_l2\"><cim:IdentifiedObject.name>A &amp; B</cim:IdentifiedObject.name></cim:ACLineSegment></rdf:RDF>");
        let mut session = Session::new(store(&[("m_EQ.xml", &twin)]));
        let quiet = |_: &str| {};
        let cx = context(&session, Some("l1".into()), &quiet);

        let files = plugins.export("demo/object-list", &cx, &values(&[("class", "ACLineSegment"), ("separator", ",")])).unwrap();
        assert_eq!(String::from_utf8_lossy(&files[0].data), "id,class,name\n\"l1\",ACLineSegment,\"A & B\"\n\"l2\",ACLineSegment,\"A & B\"\n");

        let found = plugins.check("demo/same-name", &cx, &Values::new()).unwrap();
        assert_eq!(found.iter().map(|f| f.focus.as_str()).collect::<Vec<_>>(), ["urn:uuid:l1", "urn:uuid:l2"]);

        assert_eq!(plugins.call("demo", &cx, "referrers", Value::Null).unwrap()["count"], 1);

        let census = plugins.command("demo/census", &cx, &Values::new()).unwrap();
        assert_eq!(census.table.unwrap().rows[0], ["ACLineSegment", "2"]);

        let renamed = plugins.command("demo/rename", &cx, &values(&[("name", "North line")])).unwrap();
        let done = settle(&mut session, renamed).unwrap();
        let report = done.changes.unwrap();
        assert_eq!((report.applied, report.conflicts.len(), done.reveal), (1, 0, session.store.lookup(b"l1")));
        assert_eq!(session.store.value(prop(&session.store, "l1", ".name") as usize), "North line");
    }
}
