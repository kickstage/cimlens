//! An MCP server for CIMlens: AI clients on this computer work with the window in front, as far as
//! the user lets them. What a client may do is a set of scopes (`Scope`): the schema alone, the
//! studio, queries handed to the user, the model in outline, its data, changes to it. A tool names
//! the scopes it needs and is neither listed nor run without them, so that a user can have a model
//! write a query or a profile without ever showing it the data.
//!
//! The plugin brings the endpoint (`server`) and the tools that need nothing but the model (`tools`).
//! What works on a window as a whole (objects made and deleted, the studio, rule runs, what plugins
//! brought) the application adds, through `Tools`. The server is off until the user switches it on.

pub mod server;
pub mod tools;

use cimlens::plugin::{Host, Plugin};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// What a client may be let do. The first three show a client nothing of the loaded model; the
/// others do, each more than the one before.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Read the schema: the standards and the user's own projects. Always granted while the server runs.
    Standards,
    /// Change the projects of the studio.
    Studio,
    /// Put a query into the window for the user to run. The answer stays with the user.
    HandOver,
    /// The model in outline: which classes it has and how many objects, its profiles, how many problems.
    /// No names, values or identifiers.
    Outline,
    /// The data: objects, values, query results, problems, changes.
    Read,
    /// Change the data.
    Change,
    /// Run rule sets and what plugins brought, and write exports.
    Run,
}

impl Scope {
    pub const ALL: [Scope; 7] = [Scope::Standards, Scope::Studio, Scope::HandOver, Scope::Outline, Scope::Read, Scope::Change, Scope::Run];

    /// What the user sees it called under Settings.
    pub fn label(self) -> &'static str {
        match self {
            Scope::Standards => "reading the standards",
            Scope::Studio => "changing the studio",
            Scope::HandOver => "handing over queries",
            Scope::Outline => "the model in outline",
            Scope::Read => "reading the model's data",
            Scope::Change => "changing the model",
            Scope::Run => "running rules and exports",
        }
    }
}

/// A set of scopes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Scopes(u8);

impl Scopes {
    pub fn of(scopes: &[Scope]) -> Scopes {
        Scopes(scopes.iter().fold(0, |bits, s| bits | 1 << *s as u8))
    }

    pub fn all() -> Scopes {
        Scopes::of(&Scope::ALL)
    }

    pub fn has(self, scope: Scope) -> bool {
        self.0 & (1 << scope as u8) != 0
    }

    /// The first scope of `needed` that is not in the set.
    pub fn lacks(self, needed: Scopes) -> Option<Scope> {
        Scope::ALL.into_iter().find(|s| needed.has(*s) && !self.has(*s))
    }

    /// The set as it holds together: the standards are always in it, what works on the data reads it,
    /// and what reads it sees its outline.
    pub fn closed(self) -> Scopes {
        let mut all = Scopes(self.0 | Scopes::of(&[Scope::Standards]).0);
        if all.has(Scope::Change) || all.has(Scope::Run) {
            all.0 |= Scopes::of(&[Scope::Read]).0;
        }
        if all.has(Scope::Read) {
            all.0 |= Scopes::of(&[Scope::Outline]).0;
        }
        all
    }

    /// The set without anything that shows the loaded model: for a workspace that keeps its data to itself.
    pub fn without_data(self) -> Scopes {
        Scopes(self.0 & Scopes::of(&[Scope::Standards, Scope::Studio, Scope::HandOver]).0)
    }

    pub fn list(self) -> Vec<Scope> {
        Scope::ALL.into_iter().filter(|s| self.has(*s)).collect()
    }
}

/// Something a client can ask for.
pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    /// What it does and when to use it, for the model on the other side.
    pub about: &'static str,
    /// What it takes, as JSON Schema.
    pub input: Value,
    /// It changes the model, the studio or files. Clients are told so; what lets it run is `needs`.
    pub writes: bool,
    /// The scopes it takes, all of them: it is neither listed nor run without.
    pub needs: Scopes,
}

impl Tool {
    pub fn reads(name: &'static str, title: &'static str, about: &'static str, input: Value) -> Tool {
        Tool { name, title, about, input, writes: false, needs: Scopes::of(&[Scope::Read]) }
    }

    pub fn writes(name: &'static str, title: &'static str, about: &'static str, input: Value) -> Tool {
        Tool { name, title, about, input, writes: true, needs: Scopes::of(&[Scope::Change]) }
    }

    /// The same tool under other scopes than its kind has by itself (`reads`: the data, `writes`: changing it).
    pub fn under(mut self, scopes: &[Scope]) -> Tool {
        self.needs = Scopes::of(scopes);
        self
    }
}

/// What a tool takes: each argument as its name, its JSON type and what it is; those named in `required` must be given.
pub fn input(arguments: &[(&str, &str, &str)], required: &[&str]) -> Value {
    let properties: serde_json::Map<String, Value> = arguments
        .iter()
        .map(|&(name, kind, about)| {
            let schema = match kind {
                "strings" => json!({ "type": "array", "items": { "type": "string" }, "description": about }),
                kind => json!({ "type": kind, "description": about }),
            };
            (name.to_string(), schema)
        })
        .collect();
    json!({ "type": "object", "properties": properties, "required": required })
}

/// The tools the server offers, and the one who runs them.
pub trait Tools: Send + Sync {
    fn list(&self) -> Vec<Tool>;
    /// Run a tool for a client that was granted `granted`. The server has checked the tool's scopes
    /// against it; the one who runs it may hold more back, and tells by it how much an answer may say.
    fn call(&self, name: &str, args: &Value, granted: Scopes) -> Result<Value, String>;
}

/// The port the endpoint listens on unless the user chose another.
pub const PORT: u16 = 47615;

/// What the user set, kept from run to run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// What clients may do. None in a file from before there were scopes: `changes` says what it meant.
    pub scopes: Option<Vec<Scope>>,
    /// From before there were scopes: clients read the data, and with this changed it too. Read, never written.
    #[serde(skip_serializing)]
    pub changes: Option<bool>,
    pub port: u16,
    /// What a client shows to be let in.
    pub token: String,
}

/// What clients may do unless the user says otherwise: nothing that shows them the data.
pub const USUAL: [Scope; 3] = [Scope::Standards, Scope::Studio, Scope::HandOver];

impl Default for Settings {
    fn default() -> Settings {
        Settings { enabled: false, scopes: None, changes: None, port: PORT, token: String::new() }
    }
}

impl Settings {
    /// What clients may do, as a set that holds together.
    pub fn granted(&self) -> Scopes {
        match (&self.scopes, self.changes) {
            (Some(scopes), _) => Scopes::of(scopes),
            // What the one switch of old allowed stays allowed: the user chose it.
            (None, Some(true)) => Scopes::all(),
            (None, Some(false)) => Scopes::of(&[Scope::HandOver, Scope::Read]),
            (None, None) => Scopes::of(&USUAL),
        }
        .closed()
    }
}

/// The server as the settings show it.
#[derive(Serialize, Clone, Debug)]
pub struct Status {
    pub enabled: bool,
    /// What clients may do.
    pub scopes: Vec<Scope>,
    pub port: u16,
    pub running: bool,
    /// Where clients connect.
    pub address: String,
    pub token: String,
    /// Why it does not run although it is switched on.
    pub error: String,
}

struct State {
    /// Where the settings are kept; none until the application says where.
    file: Option<PathBuf>,
    settings: Settings,
    running: Option<server::Running>,
    error: String,
}

struct Inner {
    tools: Arc<dyn Tools>,
    name: String,
    version: String,
    state: Mutex<State>,
}

/// The plugin, and the server it runs. Copies are the same server.
#[derive(Clone)]
pub struct Mcp(Arc<Inner>);

fn token() -> String {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).expect("the system gives random bytes");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Mcp {
    /// A server for `tools`, not running yet. `name` and `version` are the application's.
    pub fn new(tools: Arc<dyn Tools>, name: &str, version: &str) -> Mcp {
        Mcp(Arc::new(Inner {
            tools,
            name: name.to_string(),
            version: version.to_string(),
            state: Mutex::new(State { file: None, settings: Settings::default(), running: None, error: String::new() }),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Take the settings kept in `file` and run if they say so.
    pub fn attach(&self, file: PathBuf) -> Status {
        let mut state = self.state();
        state.settings = std::fs::read(&file).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
        // From here on the scopes are what is kept.
        state.settings.scopes = Some(state.settings.granted().list());
        state.settings.changes = None;
        state.file = Some(file);
        self.apply(&mut state);
        Self::status_of(&state)
    }

    /// Stop what runs and start again as the settings say. They are kept as they are now.
    fn apply(&self, state: &mut State) {
        state.running = None;
        state.error.clear();
        if state.settings.token.is_empty() {
            state.settings.token = token();
        }
        if let Some(file) = &state.file {
            if let Ok(text) = serde_json::to_vec_pretty(&state.settings) {
                let _ = std::fs::write(file, text);
                // The token is in it: the user's alone to read.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600));
                }
            }
        }
        if !state.settings.enabled {
            return;
        }
        let serving =
            server::Serving { tools: self.0.tools.clone(), token: state.settings.token.clone(), scopes: state.settings.granted(), name: self.0.name.clone(), version: self.0.version.clone() };
        match server::start(state.settings.port, serving) {
            Ok(running) => state.running = Some(running),
            Err(e) => state.error = e,
        }
    }

    fn status_of(state: &State) -> Status {
        let s = &state.settings;
        Status {
            enabled: s.enabled,
            scopes: s.granted().list(),
            port: s.port,
            running: state.running.is_some(),
            address: format!("http://127.0.0.1:{}/mcp", s.port),
            token: s.token.clone(),
            error: state.error.clone(),
        }
    }

    /// What clients may do as things stand; nothing while the server does not run.
    pub fn granted(&self) -> Option<Scopes> {
        let state = self.state();
        state.running.is_some().then(|| state.settings.granted())
    }

    pub fn status(&self) -> Status {
        Self::status_of(&self.state())
    }

    /// Change what is given and leave the rest; the server follows at once.
    pub fn set(&self, enabled: Option<bool>, scopes: Option<Vec<Scope>>, port: Option<u16>) -> Result<Status, String> {
        if port == Some(0) {
            return Err("The port is a number from 1 to 65535.".into());
        }
        let mut state = self.state();
        let before = state.settings.clone();
        let s = &mut state.settings;
        (s.enabled, s.port) = (enabled.unwrap_or(s.enabled), port.unwrap_or(s.port));
        if let Some(scopes) = scopes {
            s.scopes = Some(Scopes::of(&scopes).closed().list());
            s.changes = None;
        }
        if state.settings != before {
            self.apply(&mut state);
        }
        Ok(Self::status_of(&state))
    }

    /// A new token: clients that have the old one are no longer let in.
    pub fn renew(&self) -> Status {
        let mut state = self.state();
        state.settings.token = token();
        self.apply(&mut state);
        Self::status_of(&state)
    }
}

impl Plugin for Mcp {
    fn id(&self) -> &str {
        "mcp"
    }

    fn title(&self) -> &str {
        "MCP Server"
    }

    fn register(&self, host: &mut Host) {
        // What it brings is no entry of a menu: a server, switched on in the settings.
        host.page("server", "MCP Server");
    }
}
