# What a plugin can bring

A plugin implements `Plugin` and, asked what it brings, registers any number of data sources, formats, exporters, checks and commands:

```rust
impl Plugin for MyPlugin {
    fn id(&self) -> &str { "my-plugin" }
    fn title(&self) -> &str { "My Plugin" }

    fn register(&self, host: &mut Host) {
        host.source(Inventory);
        host.exporter(Names);
        host.check(LongNames);
        host.command(Rename);
    }
}
```

Every entry has an `id` that is short and stable, and a `title` as the menu shows it. CIMlens knows an entry as `plugin-id/entry-id`.

All of the types below are in [`cimlens-plugin`](https://github.com/kickstage/cimlens/tree/main/crates/cimlens-plugin/src); [`examples/plugin-demo`](https://github.com/kickstage/cimlens/blob/main/examples/plugin-demo/src/lib.rs) uses most of them.

## Parameters

What an entry needs to be told before it runs, it asks for as `Param`s. CIMlens shows them as a form and hands over the answers as `Values`, a map from key to text.

| Constructor | Asks for |
| --- | --- |
| `Param::text(key, label, default)` | a line of text |
| `Param::secret(key, label)` | text that is entered hidden and never stored |
| `Param::choice(key, label, &["a", "b"])` | one of a fixed list; the first is the default |
| `Param::file(key, label, &["csv"])` | the path of a file the user picks, with the extensions to offer |
| `Param::folder(key, label)` | the path of a folder the user picks |

An installed plugin runs without access to files, so it cannot open a path it was given; `file` and `folder` are for plugins that are compiled in.

Parameters are required unless `.optional()` is added; `secret` is optional from the start. What was entered for a data source is remembered with the recent models, secrets left out.

## Reading the model

Exporters, checks and commands are given a `Context`. `cx.model` is the loaded model and `cx.selected` the identifier of the object on show, if there is one.

Objects are named by their bare identifier: the mRID without `_` or `urn:uuid:`. Classes and attributes are named by their IRI; wherever a `suffix` is asked for, the end of the IRI is enough (`IdentifiedObject.name`, `ACLineSegment`).

| Method | Answers |
| --- | --- |
| `count()` | how many objects there are |
| `classes()` | the classes that have objects, each with how many |
| `files()` | the names of the loaded files |
| `objects(class, offset, limit)` | objects in the order of the model, of one class or of all |
| `object(id)` | one object: identifier, class and name |
| `attributes(id)` | everything the loaded files say about an object, with the file that says so |
| `incoming(id)` | the references to an object |
| `literal(id, suffix)` | the first plain value of one attribute of an object |
| `iri(suffix)` | the whole IRI of the class or attribute that ends so, where the model uses one |
| `scan(class, &[suffix, …])` | every object, or every object of a class, with the first value of each attribute asked for |
| `search(query, limit)` | objects whose name, description or identifier has the text in it |

For anything that looks at many objects, use `scan`: it is one pass over the model. In an installed plugin every question crosses into CIMlens and back, so a question per object is slow.

## A data source

A data source is a place models come from besides files. It builds the model object by object with a `GraphBuilder`, one graph per profile:

```rust
use cimlens_plugin::{DataSource, GraphBuilder, Loaded, Param, Values};

pub struct Inventory;

impl DataSource for Inventory {
    fn id(&self) -> &str {
        "inventory"
    }

    fn title(&self) -> &str {
        "Inventory Service"
    }

    fn params(&self) -> Vec<Param> {
        vec![Param::text("host", "Host", "localhost"), Param::text("port", "Port", "5432"), Param::secret("password", "Password")]
    }

    fn load(&self, values: &Values, progress: &dyn Fn(&str)) -> Result<Loaded, String> {
        const CIM: &str = "http://iec.ch/TC57/CIM100#";
        progress("Reading substations");
        // The name ends like a file's does, so that the profile (EQ) is recognised.
        let mut graph = GraphBuilder::new("inventory_EQ.xml");
        let substation = graph.sym(&format!("{CIM}Substation"));
        let level = graph.sym(&format!("{CIM}VoltageLevel"));
        let name = graph.sym(&format!("{CIM}IdentifiedObject.name"));
        let of = graph.sym(&format!("{CIM}VoltageLevel.Substation"));

        graph.object(substation, "5f0c3a1e-0000-4000-8000-000000000001");
        graph.literal(name, "North");
        graph.object(level, "5f0c3a1e-0000-4000-8000-000000000002");
        graph.literal(name, "North 380 kV");
        graph.reference(of, "5f0c3a1e-0000-4000-8000-000000000001");

        Ok(Loaded { graphs: vec![graph.finish().into()], title: format!("Inventory at {}", values["host"]), notes: vec!["2 objects read".into()] })
    }
}
```

- `sym` gives the number of a class or attribute IRI in the graph; keep it where the same one is used for many objects.
- `object` begins an object; what follows until the next one are its properties: `literal` for a value, `reference` for another object by its bare identifier, `resource` for something outside the model by its IRI, such as a value of an enumeration.
- `title` is what the model is called, since it has no path. `notes` are shown to the user after the load: what was read, what was left out.
- A source that already has documents in a format CIMlens reads can hand those over instead: `File::text("model_EQ.xml", xml).into()`.

An installed plugin that connects to a server must ask for that in its package; see [permissions](packaging.md#permissions).

## A format

A `Format` reads a kind of file. It names the extensions it takes and turns the files the user picked into the same parts a data source returns:

```rust
fn extensions(&self) -> Vec<String> {
    vec!["csv".into()]
}

fn read(&self, files: Vec<File>, progress: &dyn Fn(&str)) -> Result<Vec<Part>, String> {
    // Build one graph per file with a GraphBuilder, as a data source does.
}
```

## An exporter

An exporter returns the files to write. Where they go is asked of the user and is not the exporter's to know:

```rust
use cimlens_plugin::{Context, Exporter, File, Values};

pub struct Names;

impl Exporter for Names {
    fn id(&self) -> &str {
        "names"
    }

    fn title(&self) -> &str {
        "Names as Text"
    }

    fn export(&self, cx: &Context, _: &Values) -> Result<Vec<File>, String> {
        let lines: Vec<String> = cx.model.scan(None, &["IdentifiedObject.name"]).into_iter().filter_map(|row| row.values.into_iter().next().flatten()).collect();
        Ok(vec![File::text("names.txt", lines.join("\n"))])
    }
}
```

## A check

A check returns findings, which join the problems list next to what the schema checks and rule sets find:

```rust
use cimlens_plugin::{Check, Context, Finding, Level, Values};

pub struct LongNames;

impl Check for LongNames {
    fn id(&self) -> &str {
        "long-names"
    }

    fn title(&self) -> &str {
        "Find Long Names"
    }

    fn run(&self, cx: &Context, _: &Values) -> Result<Vec<Finding>, String> {
        let attribute = cx.model.iri("IdentifiedObject.name");
        let rows = cx.model.scan(None, &["IdentifiedObject.name"]);
        let mut found = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            if i % 10_000 == 0 {
                if cx.cancelled() {
                    break;
                }
                cx.step(i, rows.len(), "Looking at names");
            }
            let Some(name) = &row.values[0] else { continue };
            if name.chars().count() > 32 {
                found.push(Finding {
                    rule: "long-name".into(),
                    title: "Name longer than 32 characters".into(),
                    doc: "Some exchange formats cut names off at 32 characters.".into(),
                    level: Level::Warning,
                    object: Some(row.id.clone()),
                    attribute: attribute.clone(),
                    message: format!("\"{name}\" has {} characters", name.chars().count()),
                    ..Default::default()
                });
            }
        }
        Ok(found)
    }
}
```

- Findings of one `rule` are listed together under its `title`; `doc` says at length what the rule is about.
- `object` is the identifier of the object the finding is about, and `attribute` the IRI of the attribute where it is a single one. Both may be left out for a finding about the model as a whole.
- Long work says where it is with `cx.step` and looks at `cx.cancelled()` between steps. Stopped, it returns what it found so far.

## A command

A command is something to do with the loaded model. It chooses its menu (`Menu::Model` unless it says otherwise) and says whether it needs a model or an object on show (`Needs::Object`). What it returns is an `Outcome`, and any of its parts may be there:

| Part | What CIMlens does with it |
| --- | --- |
| `message` | shows the line or lines to the user |
| `table` | shows rows and columns; a row with an object leads to it |
| `reveal` | shows the object with that identifier |
| `changes` | changes the model |

### Changing the model

A plugin is never handed the model to change. It says what should change as a `Difference`, the way a difference model (IEC 61970-552) does: the statements to add, and the ones they replace.

```rust
use cimlens_plugin::{Context, Difference, Outcome, Stmt, Value};

fn rename(cx: &Context, id: &str, to: &str) -> Result<Outcome, String> {
    let pred = cx.model.iri("IdentifiedObject.name").ok_or("This model names nothing")?;
    let before = cx.model.literal(id, "IdentifiedObject.name").ok_or("This object has no name")?;
    let stmt = |value: &str| Stmt { subject: id.to_string(), pred: pred.clone(), value: Value::Literal(value.to_string()) };
    Ok(Outcome::changes(Difference { forward: vec![stmt(to)], reverse: vec![stmt(&before)] }))
}
```

CIMlens makes the changes as one step. Undo takes it back, and it shows under Review Changes like an edit of the user's own.

## Errors

Every entry returns `Result<_, String>`. The text of an error is shown to the user as it is, so write it for them: what could not be done, and why.

## Testing

A plugin runs natively, so its entries are tested without CIMlens running. `cimlens::plugin::Plugins` holds plugins the way the application does, and `context` makes the `Context` for a model; see the test in [Your first plugin](first-plugin.md#a-test) and the one at the end of [`examples/plugin-demo/src/lib.rs`](https://github.com/kickstage/cimlens/blob/main/examples/plugin-demo/src/lib.rs), which also applies a command's changes with `settle`.
