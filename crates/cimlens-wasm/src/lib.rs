//! Plugins that are loaded while the application runs.
//!
//! Such a plugin is a WebAssembly component that speaks the interface in
//! `cimlens-plugin/wit/plugin.wit`. It is run by wasmtime in a sandbox: it
//! has no files, no environment and no network but what it was granted
//! (`Grants`), and it reads the loaded model by asking for it. Loaded, it is
//! a `Plugin` like one that is compiled in, and the application does not
//! tell the two apart.
//!
//! Every call gets a fresh instance: a plugin keeps nothing between two
//! runs, and what one run breaks is gone with it.

use cimlens_plugin::wire::{Described, Description, API};
use cimlens_plugin::{Built, Check, Command, Context, DataSource, Exporter, File, Finding, Format, Host, Loaded, Menu, Model, Needs, Outcome, Param, Part, Plugin, Values};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Config, Engine, Store, StoreLimits, StoreLimitsBuilder, UpdateDeadline};
use wasmtime_wasi::sockets::SocketAddrUse;
use wasmtime_wasi::{WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

pub mod package;

pub use package::{Info, Library, Manifest, Package};

mod bindings {
    wasmtime::component::bindgen!({
        path: "../cimlens-plugin/wit",
        world: "plugin",
    });
}

use bindings::cimlens::plugin::types as wit;

/// The most memory one run of a plugin may take.
const MEMORY: usize = 3 << 30;

/// What a plugin may reach outside its sandbox. It asks for it in its package and the user grants it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Grants {
    /// Servers it may connect to, as `host:port`. `*` stands for any host or any port, and `{key}` for
    /// what was entered for the parameter `key`: a data source that asks for its server names it that way.
    pub network: Vec<String>,
    /// Environment variables it may read.
    pub env: Vec<String>,
    /// Whether it gets the certificates this computer trusts, to check a server's against.
    pub trust_roots: bool,
}

impl Grants {
    pub fn is_empty(&self) -> bool {
        *self == Grants::default()
    }
}

/// One address a run may connect to: any where the part is not given.
type Allowed = (Option<Vec<IpAddr>>, Option<u16>);

/// The places `patterns` name, with what was entered put in. A name is looked up now, by the application:
/// the plugin can only connect to what the name stands for at this moment.
fn allowed(patterns: &[String], values: Option<&Values>) -> Vec<Allowed> {
    let mut out = Vec::new();
    for pattern in patterns {
        let mut text = pattern.clone();
        for (key, value) in values.into_iter().flatten() {
            text = text.replace(&format!("{{{key}}}"), value.trim());
        }
        let Some((host, port)) = text.rsplit_once(':') else { continue };
        let port = match port {
            "*" => None,
            p => match p.parse::<u16>() {
                Ok(p) => Some(p),
                Err(_) => continue,
            },
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        if host == "*" {
            out.push((None, port));
        } else if !host.is_empty() && !host.contains(['{', '}']) {
            let found: Vec<IpAddr> = (host, port.unwrap_or(0)).to_socket_addrs().map(|a| a.map(|a| a.ip()).collect()).unwrap_or_default();
            if !found.is_empty() {
                out.push((Some(found), port));
            }
        }
    }
    out
}

fn may_connect(allowed: &[Allowed], addr: SocketAddr) -> bool {
    allowed.iter().any(|(ips, port)| ips.as_ref().is_none_or(|ips| ips.contains(&addr.ip())) && port.is_none_or(|p| p == addr.port()))
}

/// What a run is given by the application, for as long as it lasts. The pointers are to things the
/// caller holds while the plugin runs; they are not kept past the call (`Inner::run`).
struct Given {
    model: Option<*const (dyn Model + 'static)>,
    selected: Option<String>,
    progress: *const (dyn Fn(&str) + 'static),
    cancelled: Option<*const (dyn Fn() -> bool + 'static)>,
    trust_roots: bool,
}

// A run happens on the thread that started it, while what the pointers are to is borrowed by the caller.
unsafe impl Send for Given {}

impl Given {
    fn model(&self) -> Option<&dyn Model> {
        // Safe as long as `Given` does not outlive the call it was made for, which `Inner::run` sees to.
        self.model.map(|m| unsafe { &*m })
    }

    fn cancelled(&self) -> bool {
        self.cancelled.is_some_and(|c| unsafe { (*c)() })
    }
}

struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
    given: Given,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".into())
}

impl bindings::cimlens::plugin::host::Host for State {
    fn progress(&mut self, step: String) {
        unsafe { (*self.given.progress)(&step) }
    }

    fn cancelled(&mut self) -> bool {
        self.given.cancelled()
    }

    fn selected(&mut self) -> Option<String> {
        self.given.selected.clone()
    }

    fn trust_roots(&mut self) -> Vec<Vec<u8>> {
        if !self.given.trust_roots {
            return Vec::new();
        }
        rustls_native_certs::load_native_certs().certs.into_iter().map(|c| c.as_ref().to_vec()).collect()
    }

    fn count(&mut self) -> u64 {
        self.given.model().map_or(0, |m| m.count() as u64)
    }

    fn classes(&mut self) -> String {
        json(&self.given.model().map(|m| m.classes()).unwrap_or_default())
    }

    fn files(&mut self) -> String {
        json(&self.given.model().map(|m| m.files()).unwrap_or_default())
    }

    fn objects(&mut self, class: Option<String>, offset: u64, limit: u64) -> String {
        json(&self.given.model().map(|m| m.objects(class.as_deref(), offset as usize, limit as usize)).unwrap_or_default())
    }

    fn object(&mut self, id: String) -> Option<String> {
        self.given.model().and_then(|m| m.object(&id)).map(|o| json(&o))
    }

    fn attributes(&mut self, id: String) -> String {
        json(&self.given.model().map(|m| m.attributes(&id)).unwrap_or_default())
    }

    fn incoming(&mut self, id: String) -> String {
        json(&self.given.model().map(|m| m.incoming(&id)).unwrap_or_default())
    }

    fn literal(&mut self, id: String, suffix: String) -> Option<String> {
        self.given.model().and_then(|m| m.literal(&id, &suffix))
    }

    fn iri(&mut self, suffix: String) -> Option<String> {
        self.given.model().and_then(|m| m.iri(&suffix))
    }

    fn scan(&mut self, class: Option<String>, attributes: Vec<String>) -> String {
        let attributes: Vec<&str> = attributes.iter().map(String::as_str).collect();
        json(&self.given.model().map(|m| m.scan(class.as_deref(), &attributes)).unwrap_or_default())
    }

    fn search(&mut self, query: String, limit: u32) -> String {
        json(&self.given.model().map(|m| m.search(&query, limit as usize)).unwrap_or_default())
    }
}

impl bindings::cimlens::plugin::types::Host for State {}

/// What runs the plugins: one for the application.
#[derive(Clone)]
pub struct Runtime {
    engine: Engine,
    linker: Arc<Linker<State>>,
}

impl Runtime {
    pub fn new() -> Result<Runtime, String> {
        let mut config = Config::new();
        // A run is looked at now and then, so that one that does not come back can be ended when the user says stop.
        config.epoch_interruption(true);
        let engine = Engine::new(&config).map_err(|e| format!("The plugin runtime could not be started: {e}"))?;
        let mut linker = Linker::<State>::new(&engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).map_err(|e| e.to_string())?;
        bindings::Plugin::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state).map_err(|e| e.to_string())?;
        let ticking = engine.weak();
        std::thread::Builder::new()
            .name("plugin-clock".into())
            .spawn(move || {
                while let Some(engine) = ticking.upgrade() {
                    engine.increment_epoch();
                    drop(engine);
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Runtime { engine, linker: Arc::new(linker) })
    }

    /// Take on the plugin in `wasm` with what it was granted. It is asked what it brings; one that
    /// cannot say, or was made for another version of the interface, is refused.
    pub fn load(&self, wasm: &[u8], grants: Grants) -> Result<WasmPlugin, String> {
        let component = Component::new(&self.engine, wasm).map_err(|e| format!("This is not a plugin CIMlens can run: {e}"))?;
        self.take(component, grants)
    }

    /// As `load`, for a plugin that is installed: what was made of it for this machine is kept in `folder`,
    /// its own, so that it is made once and not at every start.
    pub fn load_kept(&self, wasm: &[u8], folder: &std::path::Path, grants: Grants) -> Result<WasmPlugin, String> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        wasm.hash(&mut hasher);
        let kept = folder.join(format!("made-{:016x}.cwasm", hasher.finish()));
        // Safe as far as the file is what was written here: it lies in the application's own folder, and one
        // made by another version of the runtime is refused. It is read, not mapped: macOS ends a signed
        // application that runs code from pages of a file it did not sign.
        let read = std::fs::read(&kept).ok().and_then(|made| unsafe { Component::deserialize(&self.engine, made) }.ok());
        let component = match read {
            Some(component) => component,
            None => {
                let component = Component::new(&self.engine, wasm).map_err(|e| format!("This is not a plugin CIMlens can run: {e}"))?;
                if let Ok(made) = component.serialize() {
                    let _ = std::fs::write(&kept, made);
                }
                component
            }
        };
        self.take(component, grants)
    }

    fn take(&self, component: Component, grants: Grants) -> Result<WasmPlugin, String> {
        let mut inner = Inner { runtime: self.clone(), component, grants, description: Description::default() };
        let quiet = |_: &str| {};
        let said = inner.run(None, None, &quiet, None, None, |guest, store| guest.call_describe(store).map(Ok))?;
        let description: Description = serde_json::from_str(&said).map_err(|e| format!("The plugin does not say what it is: {e}"))?;
        let major = |v: &str| v.split('.').next().unwrap_or("").to_string();
        if major(&description.api) != major(API) {
            return Err(format!("{} was made for another version of CIMlens (plugin interface {}, this is {API})", description.title, description.api));
        }
        if description.id.is_empty() || !description.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err("The plugin has no usable id".into());
        }
        inner.description = description;
        Ok(WasmPlugin { inner: Arc::new(inner) })
    }
}

struct Inner {
    runtime: Runtime,
    component: Component,
    grants: Grants,
    description: Description,
}

impl Inner {
    /// Run one thing of the plugin in a sandbox of its own.
    fn run<T>(
        &self,
        model: Option<&dyn Model>,
        selected: Option<String>,
        progress: &dyn Fn(&str),
        cancelled: Option<&dyn Fn() -> bool>,
        values: Option<&Values>,
        call: impl FnOnce(&bindings::exports::cimlens::plugin::guest::Guest, &mut Store<State>) -> wasmtime::Result<Result<T, String>>,
    ) -> Result<T, String> {
        let title = if self.description.title.is_empty() { "The plugin" } else { &self.description.title };
        let mut wasi = WasiCtxBuilder::new();
        for key in &self.grants.env {
            if let Ok(value) = std::env::var(key) {
                wasi.env(key, value);
            }
        }
        if !self.grants.network.is_empty() {
            let allowed = Arc::new(allowed(&self.grants.network, values));
            wasi.allow_tcp(true).allow_ip_name_lookup(true).socket_addr_check(move |addr, what| {
                let ok = match what {
                    SocketAddrUse::TcpConnect => may_connect(&allowed, addr),
                    // A socket is bound to no address in particular before it connects.
                    SocketAddrUse::TcpBind => addr.ip().is_unspecified() && addr.port() == 0,
                    _ => false,
                };
                Box::pin(async move { ok })
            });
        }
        // The lifetimes are taken off here and nowhere else: `store` and all it holds end with this function,
        // while what the pointers are to is borrowed for longer.
        let given = unsafe {
            Given {
                model: model.map(|m| std::mem::transmute::<*const (dyn Model + '_), *const (dyn Model + 'static)>(m)),
                selected,
                progress: std::mem::transmute::<*const (dyn Fn(&str) + '_), *const (dyn Fn(&str) + 'static)>(progress),
                cancelled: cancelled.map(|c| std::mem::transmute::<*const (dyn Fn() -> bool + '_), *const (dyn Fn() -> bool + 'static)>(c)),
                trust_roots: self.grants.trust_roots,
            }
        };
        let state = State { wasi: wasi.build(), table: ResourceTable::new(), limits: StoreLimitsBuilder::new().memory_size(MEMORY).build(), given };
        let mut store = Store::new(&self.runtime.engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_epoch_deadline(1);
        store.epoch_deadline_callback(|cx| if cx.data().given.cancelled() { Err(wasmtime::format_err!("stopped")) } else { Ok(UpdateDeadline::Continue(1)) });
        let failed = |e: wasmtime::Error, store: &Store<State>| {
            if store.data().given.cancelled() {
                format!("{title} was stopped")
            } else {
                format!("{title} failed unexpectedly: {}", e.root_cause())
            }
        };
        let plugin = match bindings::Plugin::instantiate(&mut store, &self.component, &self.runtime.linker) {
            Ok(plugin) => plugin,
            Err(e) => return Err(failed(e, &store)),
        };
        match call(plugin.cimlens_plugin_guest(), &mut store) {
            Ok(answer) => answer,
            Err(e) => Err(failed(e, &store)),
        }
    }

    fn with<T>(
        &self,
        cx: &Context,
        values: &Values,
        call: impl FnOnce(&bindings::exports::cimlens::plugin::guest::Guest, &mut Store<State>) -> wasmtime::Result<Result<T, String>>,
    ) -> Result<T, String> {
        let (progress, cancelled) = (|step: &str| cx.progress(step), || cx.cancelled());
        self.run(Some(cx.model), cx.selected.clone(), &progress, Some(&cancelled), Some(values), call)
    }
}

fn entered(values: &Values) -> String {
    json(values)
}

fn part(part: wit::Part) -> Result<Part, String> {
    Ok(match part {
        wit::Part::Built(b) => Part::Built(Built::from_tables(b.name, b.values, b.syms, &b.frags, &b.props)?),
        wit::Part::Document(f) => Part::Document(File { name: f.name, data: f.data }),
    })
}

/// A plugin that was loaded while the application runs.
pub struct WasmPlugin {
    inner: Arc<Inner>,
}

impl WasmPlugin {
    /// What the plugin said it is and brings.
    pub fn description(&self) -> &Description {
        &self.inner.description
    }

    pub fn grants(&self) -> &Grants {
        &self.inner.grants
    }
}

/// One thing a loaded plugin brings: it is asked for by its id each time.
struct Brought {
    inner: Arc<Inner>,
    said: Described,
}

impl Plugin for WasmPlugin {
    fn id(&self) -> &str {
        &self.inner.description.id
    }

    fn title(&self) -> &str {
        &self.inner.description.title
    }

    fn register(&self, host: &mut Host) {
        let d = &self.inner.description;
        let brought = |said: &Described| Brought { inner: self.inner.clone(), said: said.clone() };
        d.sources.iter().for_each(|s| host.source(brought(s)));
        d.formats.iter().for_each(|s| host.format(brought(s)));
        d.exporters.iter().for_each(|s| host.exporter(brought(s)));
        d.checks.iter().for_each(|s| host.check(brought(s)));
        d.commands.iter().for_each(|s| host.command(brought(s)));
    }

    fn call(&self, cx: &Context, method: &str, payload: Value) -> Result<Value, String> {
        let answer = self.inner.with(cx, &Values::new(), |guest, store| guest.call_call(store, method, &payload.to_string()))?;
        serde_json::from_str(&answer).map_err(|e| format!("{} gave an answer that cannot be read: {e}", self.title()))
    }
}

impl DataSource for Brought {
    fn id(&self) -> &str {
        &self.said.id
    }

    fn title(&self) -> &str {
        &self.said.title
    }

    fn params(&self) -> Vec<Param> {
        self.said.params.clone()
    }

    fn load(&self, values: &Values, progress: &dyn Fn(&str)) -> Result<Loaded, String> {
        let loaded = self.inner.run(None, None, progress, None, Some(values), |guest, store| guest.call_load(store, &self.said.id, &entered(values)))?;
        Ok(Loaded { graphs: loaded.graphs.into_iter().map(part).collect::<Result<_, _>>()?, title: loaded.title, notes: loaded.notes })
    }
}

impl Format for Brought {
    fn id(&self) -> &str {
        &self.said.id
    }

    fn title(&self) -> &str {
        &self.said.title
    }

    fn extensions(&self) -> Vec<String> {
        self.said.extensions.iter().map(|e| e.to_ascii_lowercase()).collect()
    }

    fn read(&self, files: Vec<File>, progress: &dyn Fn(&str)) -> Result<Vec<Part>, String> {
        let files: Vec<wit::File> = files.into_iter().map(|f| wit::File { name: f.name, data: f.data }).collect();
        let parts = self.inner.run(None, None, progress, None, None, |guest, store| guest.call_read(store, &self.said.id, &files))?;
        parts.into_iter().map(part).collect()
    }
}

impl Exporter for Brought {
    fn id(&self) -> &str {
        &self.said.id
    }

    fn title(&self) -> &str {
        &self.said.title
    }

    fn params(&self) -> Vec<Param> {
        self.said.params.clone()
    }

    fn export(&self, cx: &Context, values: &Values) -> Result<Vec<File>, String> {
        let files = self.inner.with(cx, values, |guest, store| guest.call_export_files(store, &self.said.id, &entered(values)))?;
        Ok(files.into_iter().map(|f| File { name: f.name, data: f.data }).collect())
    }
}

impl Check for Brought {
    fn id(&self) -> &str {
        &self.said.id
    }

    fn title(&self) -> &str {
        &self.said.title
    }

    fn params(&self) -> Vec<Param> {
        self.said.params.clone()
    }

    fn run(&self, cx: &Context, values: &Values) -> Result<Vec<Finding>, String> {
        let found = self.inner.with(cx, values, |guest, store| guest.call_check(store, &self.said.id, &entered(values)))?;
        serde_json::from_str(&found).map_err(|e| format!("{} gave findings that cannot be read: {e}", self.said.title))
    }
}

impl Command for Brought {
    fn id(&self) -> &str {
        &self.said.id
    }

    fn title(&self) -> &str {
        &self.said.title
    }

    fn menu(&self) -> Menu {
        self.said.menu
    }

    fn needs(&self) -> Needs {
        self.said.needs
    }

    fn params(&self) -> Vec<Param> {
        self.said.params.clone()
    }

    fn run(&self, cx: &Context, values: &Values) -> Result<Outcome, String> {
        let outcome = self.inner.with(cx, values, |guest, store| guest.call_run(store, &self.said.id, &entered(values)))?;
        serde_json::from_str(&outcome).map_err(|e| format!("{} gave an answer that cannot be read: {e}", self.said.title))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_connects_only_to_what_was_granted() {
        let values: Values = [("host".to_string(), "127.0.0.1".to_string()), ("port".to_string(), "5432".to_string())].into();
        let granted = allowed(&["{host}:{port}".to_string()], Some(&values));
        assert!(may_connect(&granted, "127.0.0.1:5432".parse().unwrap()));
        assert!(!may_connect(&granted, "127.0.0.1:5433".parse().unwrap()));
        assert!(!may_connect(&granted, "10.0.0.1:5432".parse().unwrap()));
        // What was not entered names nothing, and nothing granted is nothing allowed.
        assert!(allowed(&["{host}:{port}".to_string()], None).is_empty());
        assert!(!may_connect(&[], "127.0.0.1:5432".parse().unwrap()));
        let any = allowed(&["*:443".to_string()], None);
        assert!(may_connect(&any, "10.0.0.1:443".parse().unwrap()) && !may_connect(&any, "10.0.0.1:80".parse().unwrap()));
    }
}
