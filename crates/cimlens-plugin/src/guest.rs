//! The side of a plugin that is loaded while CIMlens runs.
//!
//! A plugin's crate is built for `wasm32-wasip2` as a `cdylib`, with the
//! `guest` feature of this crate, and exports itself once:
//!
//! ```ignore
//! #[cfg(target_family = "wasm")]
//! cimlens_plugin::export_plugin!(MyPlugin);
//! ```
//!
//! Everything else is the same code that is compiled into CIMlens: the
//! traits are answered from here, and the model is read through `Model`,
//! which asks CIMlens.

use crate::api::{Context, File, Finding, Host, Loaded, Outcome, Part, Plugin};
use crate::model::{Attribute, Model, Object, Reference, Row};
use crate::param::Values;
use crate::tables::Built;
use crate::wire::Description;
use serde::de::DeserializeOwned;

#[doc(hidden)]
pub use wit_bindgen;

#[doc(hidden)]
#[allow(clippy::all)]
pub mod bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "plugin",
        pub_export_macro: true,
        default_bindings_module: "cimlens_plugin::guest::bindings",
        runtime_path: "cimlens_plugin::guest::wit_bindgen::rt",
    });
}

use bindings::cimlens::plugin::host;
use bindings::cimlens::plugin::types as wit;

/// A plugin with what it said it brings, asked once.
pub struct Registered {
    plugin: Box<dyn Plugin>,
    description: Description,
    host: Host,
}

impl Registered {
    pub fn new(plugin: Box<dyn Plugin>) -> Registered {
        let (description, host) = Description::of(plugin.as_ref());
        Registered { plugin, description, host }
    }
}

/// The model CIMlens has loaded, asked across the boundary.
struct Loaded_;

fn list<T: DeserializeOwned>(json: String) -> Vec<T> {
    serde_json::from_str(&json).unwrap_or_default()
}

impl Model for Loaded_ {
    fn count(&self) -> usize {
        host::count() as usize
    }
    fn classes(&self) -> Vec<(String, usize)> {
        list(host::classes())
    }
    fn files(&self) -> Vec<String> {
        list(host::files())
    }
    fn objects(&self, class: Option<&str>, offset: usize, limit: usize) -> Vec<Object> {
        list(host::objects(class, offset as u64, limit as u64))
    }
    fn object(&self, id: &str) -> Option<Object> {
        host::object(id).and_then(|json| serde_json::from_str(&json).ok())
    }
    fn attributes(&self, id: &str) -> Vec<Attribute> {
        list(host::attributes(id))
    }
    fn incoming(&self, id: &str) -> Vec<Reference> {
        list(host::incoming(id))
    }
    fn literal(&self, id: &str, suffix: &str) -> Option<String> {
        host::literal(id, suffix)
    }
    fn iri(&self, suffix: &str) -> Option<String> {
        host::iri(suffix)
    }
    fn scan(&self, class: Option<&str>, attributes: &[&str]) -> Vec<Row> {
        let attributes: Vec<String> = attributes.iter().map(|a| a.to_string()).collect();
        list(host::scan(class, &attributes))
    }
    fn search(&self, query: &str, limit: usize) -> Vec<Object> {
        list(host::search(query, limit as u32))
    }
}

/// The certificates the computer CIMlens runs on trusts, each in DER: what a plugin checks a server's
/// certificate against. None unless the plugin asked for them and was granted them.
pub fn trust_roots() -> Vec<Vec<u8>> {
    host::trust_roots()
}

fn values(json: &str) -> Result<Values, String> {
    serde_json::from_str(json).map_err(|e| format!("what was entered could not be read: {e}"))
}

fn part(part: Part) -> wit::Part {
    match part {
        Part::Built(built) => {
            let (frags, props) = built.tables();
            let Built { name, values, syms, .. } = built;
            wit::Part::Built(wit::Built { name, values, syms, frags, props })
        }
        Part::Document(file) => wit::Part::Document(wit::File { name: file.name, data: file.data }),
    }
}

fn missing(what: &str, id: &str) -> String {
    format!("the plugin has no {what} called {id}")
}

fn with<T>(run: impl FnOnce(&Context) -> Result<T, String>) -> Result<T, String> {
    let (progress, cancelled) = (|step: &str| host::progress(step), || host::cancelled());
    run(&Context::new(&Loaded_, host::selected(), &progress).stoppable(&cancelled))
}

// What `export_plugin!` answers the interface with.
#[doc(hidden)]
impl Registered {
    pub fn describe(&self) -> String {
        serde_json::to_string(&self.description).unwrap_or_default()
    }

    pub fn load(&self, source: String, entered: String) -> Result<wit::Loaded, String> {
        let source = self.host.sources.iter().find(|s| s.id() == source).ok_or_else(|| missing("data source", &source))?;
        let Loaded { graphs, title, notes } = source.load(&values(&entered)?, &|step| host::progress(step))?;
        Ok(wit::Loaded { graphs: graphs.into_iter().map(part).collect(), title, notes })
    }

    pub fn read(&self, format: String, files: Vec<wit::File>) -> Result<Vec<wit::Part>, String> {
        let format = self.host.formats.iter().find(|f| f.id() == format).ok_or_else(|| missing("format", &format))?;
        let files = files.into_iter().map(|f| File { name: f.name, data: f.data }).collect();
        Ok(format.read(files, &|step| host::progress(step))?.into_iter().map(part).collect())
    }

    pub fn export_files(&self, exporter: String, entered: String) -> Result<Vec<wit::File>, String> {
        let exporter = self.host.exporters.iter().find(|e| e.id() == exporter).ok_or_else(|| missing("export", &exporter))?;
        let files = with(|cx| exporter.export(cx, &values(&entered)?))?;
        Ok(files.into_iter().map(|f| wit::File { name: f.name, data: f.data }).collect())
    }

    pub fn check(&self, check: String, entered: String) -> Result<String, String> {
        let check = self.host.checks.iter().find(|c| c.id() == check).ok_or_else(|| missing("check", &check))?;
        let found: Vec<Finding> = with(|cx| check.run(cx, &values(&entered)?))?;
        serde_json::to_string(&found).map_err(|e| e.to_string())
    }

    pub fn run(&self, command: String, entered: String) -> Result<String, String> {
        let command = self.host.commands.iter().find(|c| c.id() == command).ok_or_else(|| missing("command", &command))?;
        let outcome: Outcome = with(|cx| command.run(cx, &values(&entered)?))?;
        serde_json::to_string(&outcome).map_err(|e| e.to_string())
    }

    pub fn call(&self, method: String, payload: String) -> Result<String, String> {
        let payload = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
        let answer = with(|cx| self.plugin.call(cx, &method, payload))?;
        serde_json::to_string(&answer).map_err(|e| e.to_string())
    }
}

/// Make the plugin `$plugin` (an expression of a type that implements `Plugin`) what this crate exports
/// when it is built for `wasm32-wasip2`.
#[macro_export]
macro_rules! export_plugin {
    ($plugin:expr) => {
        #[doc(hidden)]
        mod __cimlens_guest {
            use super::*;
            use $crate::guest::bindings::cimlens::plugin::types as wit;
            use $crate::guest::Registered;

            fn registered() -> &'static Registered {
                static REGISTERED: ::std::sync::OnceLock<Registered> = ::std::sync::OnceLock::new();
                REGISTERED.get_or_init(|| Registered::new(::std::boxed::Box::new($plugin)))
            }

            pub struct Glue;

            impl $crate::guest::bindings::exports::cimlens::plugin::guest::Guest for Glue {
                fn describe() -> String {
                    registered().describe()
                }
                fn load(source: String, values: String) -> Result<wit::Loaded, String> {
                    registered().load(source, values)
                }
                fn read(format: String, files: Vec<wit::File>) -> Result<Vec<wit::Part>, String> {
                    registered().read(format, files)
                }
                fn export_files(exporter: String, values: String) -> Result<Vec<wit::File>, String> {
                    registered().export_files(exporter, values)
                }
                fn check(check: String, values: String) -> Result<String, String> {
                    registered().check(check, values)
                }
                fn run(command: String, values: String) -> Result<String, String> {
                    registered().run(command, values)
                }
                fn call(method: String, payload: String) -> Result<String, String> {
                    registered().call(method, payload)
                }
            }

            $crate::guest::bindings::export!(Glue with_types_in $crate::guest::bindings);
        }
    };
}
