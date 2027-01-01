//! An MCP server for CIMlens: AI clients on this computer work with the window in front, as far as
//! the user lets them. The standards, the studio and queries handed to the user are there for any
//! client with the token: none of it shows the loaded model. The data of the model is another matter:
//! what a client reads goes to whoever runs the model behind it. So a tool says whether it works on
//! the data (`Tool::data`), and such a tool runs only once the user has said, for the workspace in
//! front, that clients may. They are asked the first time a client wants it (`Tools::shared`).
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

/// Something a client can ask for.
pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    /// What it does and when to use it, for the model on the other side.
    pub about: &'static str,
    /// What it takes, as JSON Schema.
    pub input: Value,
    /// It changes the model, the studio or files. Clients are told so.
    pub writes: bool,
    /// It reads or changes the data of the loaded model, and runs only where the user shares it.
    pub data: bool,
}

impl Tool {
    pub fn reads(name: &'static str, title: &'static str, about: &'static str, input: Value) -> Tool {
        Tool { name, title, about, input, writes: false, data: true }
    }

    pub fn writes(name: &'static str, title: &'static str, about: &'static str, input: Value) -> Tool {
        Tool { name, title, about, input, writes: true, data: true }
    }

    /// The same tool as one that shows nothing of the loaded model: the standards, the studio, a query handed over.
    pub fn apart(mut self) -> Tool {
        self.data = false;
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
    /// Whether the user shares the data of the window in front with clients; none while they have
    /// not said. With `ask`, a user who has not said yet is asked now, and the call waits for the
    /// answer as long as it reasonably can.
    fn shared(&self, ask: bool) -> Option<bool>;
    /// Run a tool. The server has seen to it that a tool that works on the data runs only where it
    /// is shared; `shared` tells the others how much an answer may say.
    fn call(&self, name: &str, args: &Value, shared: bool) -> Result<Value, String>;
}

/// The port the endpoint listens on unless the user chose another.
pub const PORT: u16 = 47615;

/// What the user set, kept from run to run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub port: u16,
    /// What a client shows to be let in.
    pub token: String,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { enabled: false, port: PORT, token: String::new() }
    }
}

/// The server as the settings show it.
#[derive(Serialize, Clone, Debug)]
pub struct Status {
    pub enabled: bool,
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
        let serving = server::Serving { tools: self.0.tools.clone(), token: state.settings.token.clone(), name: self.0.name.clone(), version: self.0.version.clone() };
        match server::start(state.settings.port, serving) {
            Ok(running) => state.running = Some(running),
            Err(e) => state.error = e,
        }
    }

    fn status_of(state: &State) -> Status {
        let s = &state.settings;
        Status { enabled: s.enabled, port: s.port, running: state.running.is_some(), address: format!("http://127.0.0.1:{}/mcp", s.port), token: s.token.clone(), error: state.error.clone() }
    }

    /// Whether a client with the token is let in as things stand.
    pub fn running(&self) -> bool {
        self.state().running.is_some()
    }

    pub fn status(&self) -> Status {
        Self::status_of(&self.state())
    }

    /// Change what is given and leave the rest; the server follows at once.
    pub fn set(&self, enabled: Option<bool>, port: Option<u16>) -> Result<Status, String> {
        if port == Some(0) {
            return Err("The port is a number from 1 to 65535.".into());
        }
        let mut state = self.state();
        let before = state.settings.clone();
        let s = &mut state.settings;
        (s.enabled, s.port) = (enabled.unwrap_or(s.enabled), port.unwrap_or(s.port));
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
