//! Places a model can come from besides files.
//!
//! A data source hands over graphs: it puts them together object by object
//! with a `GraphBuilder`, straight from its database or service. Where a
//! source has CIMXML documents, it can hand those over as they are.
//!
//! Sources are brought by plugins; what one is, is defined with what plugins
//! are written against. Here is the list an application keeps of them.

use serde::Serialize;

pub use cimlens_plugin::{complete, DataSource, Loaded, Param, ParamKind, Values};

/// A source as the user interface lists it.
#[derive(Serialize, Clone, Debug)]
pub struct SourceOut {
    pub id: String,
    pub title: String,
    pub params: Vec<Param>,
}

/// The sources an application offers besides files, each with the plugin that brought it.
#[derive(Default)]
pub struct Registry {
    sources: Vec<(String, Box<dyn DataSource>)>,
}

impl Registry {
    pub fn new(sources: Vec<Box<dyn DataSource>>) -> Registry {
        Registry { sources: sources.into_iter().map(|s| (String::new(), s)).collect() }
    }

    /// Take on a source the plugin `owner` brought.
    pub fn add(&mut self, owner: &str, source: Box<dyn DataSource>) {
        self.sources.push((owner.to_string(), source));
    }

    /// Let go of the sources the plugin `owner` brought.
    pub fn remove(&mut self, owner: &str) {
        self.sources.retain(|(o, _)| o != owner);
    }

    /// The plugin that brought the source `id`.
    pub fn owner(&self, id: &str) -> Option<&str> {
        self.sources.iter().find(|(_, s)| s.id() == id).map(|(o, _)| o.as_str())
    }

    pub fn list(&self) -> Vec<SourceOut> {
        self.sources.iter().map(|(_, s)| SourceOut { id: s.id().into(), title: s.title().into(), params: s.params() }).collect()
    }

    pub fn get(&self, id: &str) -> Option<&dyn DataSource> {
        self.sources.iter().find(|(_, s)| s.id() == id).map(|(_, s)| s.as_ref())
    }

    /// Load from the source `id`, after checking that what it requires was entered.
    pub fn load(&self, id: &str, values: &Values, progress: &dyn Fn(&str)) -> Result<Loaded, String> {
        let source = self.get(id).ok_or_else(|| format!("There is no data source \"{id}\": the plugin that brings it is not installed or is switched off (Settings → Plugins)"))?;
        complete(&source.params(), values)?;
        let loaded = source.load(values, progress)?;
        if loaded.graphs.is_empty() {
            return Err(format!("{} returned no model", source.title()));
        }
        Ok(loaded)
    }

    /// The values that may be remembered for a source: everything entered but its secrets.
    pub fn storable(&self, id: &str, values: &Values) -> Values {
        let Some(source) = self.get(id) else { return Values::new() };
        let params = source.params();
        values.iter().filter(|(k, _)| params.iter().any(|p| &p.key == *k && p.kind != ParamKind::Secret)).map(|(k, v)| (k.clone(), v.clone())).collect()
    }
}
