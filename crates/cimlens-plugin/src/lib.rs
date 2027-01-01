//! What a CIMlens plugin is written against.
//!
//! A plugin implements `Plugin`. Asked what it brings (`register`), it names
//! places models come from (`DataSource`), formats files are read as
//! (`Format`), formats a model goes out as (`Exporter`), checks whose
//! findings join the problems list (`Check`) and things to do with a model
//! that get an entry in the menu (`Command`). Each says what it needs to be
//! told first as `Param`s; the application asks for them in a form and hands
//! over what was entered.
//!
//! What passes between a plugin and the application is plain data. A plugin
//! reads the model through `Model`, in identifiers and text, and answers with
//! files, findings, a table or a difference; it is never handed the model to
//! change, and nothing here knows about windows. That is what lets the same
//! plugin be compiled into the application or loaded while it runs, and
//! keeps it testable on its own.
//!
//! This crate has no part of CIMlens in it, so that it builds wherever a
//! plugin does.

// So that what `export_plugin!` writes into a plugin's crate reads the same from within this one.
extern crate self as cimlens_plugin;

mod api;
mod diff;
mod model;
mod param;
pub mod tables;
pub mod wire;

#[cfg(feature = "guest")]
pub mod guest;

pub use api::{Check, Command, Context, DataSource, Exporter, File, Finding, Format, Host, Level, Loaded, Menu, Needs, Outcome, Part, Plugin, Report, Table};
pub use diff::{Difference, Stmt, Value};
pub use model::{Attribute, Has, Model, Object, Reference, Row};
pub use param::{complete, Param, ParamKind, Values};
pub use tables::{Built, GraphBuilder};
