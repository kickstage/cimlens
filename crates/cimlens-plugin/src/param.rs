//! What is asked of the user before something can be done.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How a value that is asked for is entered.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase", tag = "type", content = "options")]
pub enum ParamKind {
    Text,
    /// Entered hidden and never stored.
    Secret,
    /// One of a fixed list.
    Choice(Vec<String>),
    /// The path of a file the user picks; the options are the extensions to offer, none for any.
    File(Vec<String>),
    /// The path of a folder the user picks.
    Folder,
}

/// One value that is asked for before something can be done: a host, a database name, a password, a file.
/// Data sources ask for theirs this way, and so does everything else a plugin adds.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Param {
    pub key: String,
    pub label: String,
    pub kind: ParamKind,
    pub default: String,
    pub required: bool,
}

impl Param {
    pub fn text(key: &str, label: &str, default: &str) -> Param {
        Param { key: key.into(), label: label.into(), kind: ParamKind::Text, default: default.into(), required: true }
    }

    pub fn secret(key: &str, label: &str) -> Param {
        Param { key: key.into(), label: label.into(), kind: ParamKind::Secret, default: String::new(), required: false }
    }

    pub fn choice(key: &str, label: &str, options: &[&str]) -> Param {
        Param { key: key.into(), label: label.into(), kind: ParamKind::Choice(options.iter().map(|o| o.to_string()).collect()), default: options.first().unwrap_or(&"").to_string(), required: true }
    }

    pub fn file(key: &str, label: &str, extensions: &[&str]) -> Param {
        Param { key: key.into(), label: label.into(), kind: ParamKind::File(extensions.iter().map(|e| e.to_string()).collect()), default: String::new(), required: true }
    }

    pub fn folder(key: &str, label: &str) -> Param {
        Param { key: key.into(), label: label.into(), kind: ParamKind::Folder, default: String::new(), required: true }
    }

    pub fn optional(mut self) -> Param {
        self.required = false;
        self
    }
}

/// The values entered for parameters, by key.
pub type Values = BTreeMap<String, String>;

/// Whether everything `params` require was entered; the label of the first that is missing otherwise.
pub fn complete(params: &[Param], values: &Values) -> Result<(), String> {
    match params.iter().find(|p| p.required && values.get(&p.key).is_none_or(|v| v.trim().is_empty())) {
        Some(p) => Err(format!("{} is missing", p.label)),
        None => Ok(()),
    }
}
