//! A plugin for the tests of `cimlens-wasm`.

use cimlens_plugin::{Command, Context, DataSource, File, Format, GraphBuilder, Host, Loaded, Outcome, Param, Part, Plugin, Values};
use serde_json::{json, Value};
use std::io::Read;

const CIM: &str = "http://iec.ch/TC57/2013/CIM-schema-cim16#";

struct Fixture;

cimlens_plugin::export_plugin!(Fixture);

impl Plugin for Fixture {
    fn id(&self) -> &str {
        "fixture"
    }

    fn title(&self) -> &str {
        "Fixture"
    }

    fn register(&self, host: &mut Host) {
        host.source(Made);
        host.format(Lines);
        host.command(Wrong("panic"));
        host.command(Wrong("spin"));
    }

    fn call(&self, _: &Context, method: &str, payload: Value) -> Result<Value, String> {
        match method {
            // What the sandbox lets through: a connection, a variable of the environment, the list of trusted certificates.
            "connect" => Ok(json!(std::net::TcpStream::connect(payload.as_str().unwrap_or_default()).map(|_| "connected").map_err(|e| e.kind().to_string()))),
            "env" => Ok(json!(std::env::var(payload.as_str().unwrap_or_default()).ok())),
            "roots" => Ok(json!(cimlens_plugin::guest::trust_roots().len())),
            "files" => Ok(json!(std::fs::read_dir("/").map(|d| d.count()).map_err(|e| e.kind().to_string()))),
            other => Err(format!("no {other}")),
        }
    }
}

fn graph(name: &str, lines: &[(&str, &str)]) -> Part {
    let mut b = GraphBuilder::new(name);
    let (line, named) = (b.sym(&format!("{CIM}ACLineSegment")), b.sym(&format!("{CIM}IdentifiedObject.name")));
    for (id, name) in lines {
        b.object(line, id);
        b.literal(named, name);
    }
    b.finish().into()
}

/// A model made up on the spot.
struct Made;

impl DataSource for Made {
    fn id(&self) -> &str {
        "made"
    }

    fn title(&self) -> &str {
        "Made up"
    }

    fn params(&self) -> Vec<Param> {
        vec![Param::text("name", "Name", "x"), Param::secret("password", "Password")]
    }

    fn load(&self, values: &Values, progress: &dyn Fn(&str)) -> Result<Loaded, String> {
        progress("making it up");
        if values["name"] == "nothing" {
            return Err("there is nothing by that name".into());
        }
        Ok(Loaded { graphs: vec![graph("made_EQ.xml", &[("m1", &values["name"]), ("m2", "second")])], title: format!("made for {}", values["name"]), notes: vec!["two lines".into()] })
    }
}

/// Files with one `id;name` per line.
struct Lines;

impl Format for Lines {
    fn id(&self) -> &str {
        "lines"
    }

    fn title(&self) -> &str {
        "Lines"
    }

    fn extensions(&self) -> Vec<String> {
        vec!["lines".into()]
    }

    fn read(&self, files: Vec<File>, _: &dyn Fn(&str)) -> Result<Vec<Part>, String> {
        files
            .into_iter()
            .map(|f| {
                let mut text = String::new();
                f.data.as_slice().read_to_string(&mut text).map_err(|_| format!("{} is not text", f.name))?;
                let lines: Vec<(&str, &str)> = text.lines().filter_map(|l| l.split_once(';')).collect();
                Ok(graph(&format!("{}_EQ.xml", f.name), &lines))
            })
            .collect()
    }
}

/// Commands that do not come back as they should.
struct Wrong(&'static str);

impl Command for Wrong {
    fn id(&self) -> &str {
        self.0
    }

    fn title(&self) -> &str {
        self.0
    }

    fn run(&self, cx: &Context, _: &Values) -> Result<Outcome, String> {
        match self.0 {
            "panic" => panic!("as asked"),
            _ => loop {
                // Never asks whether to stop: it has to be ended from outside.
                std::hint::black_box(cx.model.count());
            },
        }
    }
}
