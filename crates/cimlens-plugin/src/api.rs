//! What a plugin brings, and what it is handed to do its work.

use crate::diff::Difference;
use crate::model::Model;
use crate::param::{Param, Values};
use crate::tables::Built;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::any::Any;

pub trait Plugin: Send + Sync {
    /// Short and stable: what the plugin adds is told apart by it.
    fn id(&self) -> &str;
    /// The name shown to the user.
    fn title(&self) -> &str;
    /// Say what the plugin brings. Called once, when the plugin is taken on.
    fn register(&self, host: &mut Host);
    /// Answer a question of the plugin's own user interface. What `method`s there are and what
    /// goes in and out is between the two; a plugin without an interface of its own has none.
    fn call(&self, _cx: &Context, method: &str, _payload: Value) -> Result<Value, String> {
        Err(format!("{} has no method {method}", self.title()))
    }
}

/// Where a plugin puts what it brings.
#[derive(Default)]
pub struct Host {
    pub sources: Vec<Box<dyn DataSource>>,
    pub formats: Vec<Box<dyn Format>>,
    pub exporters: Vec<Box<dyn Exporter>>,
    pub checks: Vec<Box<dyn Check>>,
    pub commands: Vec<Box<dyn Command>>,
    /// Views of the plugin's own, as (id, title).
    pub pages: Vec<(String, String)>,
}

impl Host {
    pub fn source(&mut self, source: impl DataSource + 'static) {
        self.sources.push(Box::new(source));
    }

    pub fn format(&mut self, format: impl Format + 'static) {
        self.formats.push(Box::new(format));
    }

    pub fn exporter(&mut self, exporter: impl Exporter + 'static) {
        self.exporters.push(Box::new(exporter));
    }

    pub fn check(&mut self, check: impl Check + 'static) {
        self.checks.push(Box::new(check));
    }

    pub fn command(&mut self, command: impl Command + 'static) {
        self.commands.push(Box::new(command));
    }

    /// Say that the plugin brings a view of its own: a page or a dialog the application shows. So far
    /// only the plugins that are part of CIMlens have such, and what they show is part of the application.
    pub fn page(&mut self, id: &str, title: &str) {
        self.pages.push((id.to_string(), title.to_string()));
    }
}

/// What a plugin is given to work with: the loaded model, and where the user is in it.
pub struct Context<'a> {
    pub model: &'a dyn Model,
    /// Identifier of the object on show, if there is one.
    pub selected: Option<String>,
    progress: &'a dyn Fn(&str),
    cancelled: Option<&'a dyn Fn() -> bool>,
    report: Option<&'a dyn Fn(Report)>,
    /// What the application keeps behind the model, for the plugins that are part of it.
    inner: [Option<&'a dyn Any>; 4],
}

/// What long work says while it goes on, where the application listens for more than a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Report<'r> {
    /// Which of how many steps is at work, and how much was found so far.
    Step { done: usize, of: usize, step: &'r str, found: usize },
    /// Something the user should read once the work is done: what was left out, and why.
    Note(&'r str),
}

impl<'a> Context<'a> {
    pub fn new(model: &'a dyn Model, selected: Option<String>, progress: &'a dyn Fn(&str)) -> Context<'a> {
        Context { model, selected, progress, cancelled: None, report: None, inner: [None; 4] }
    }

    /// The same, with a way to be told that the user wants the work stopped.
    pub fn stoppable(mut self, cancelled: &'a dyn Fn() -> bool) -> Context<'a> {
        self.cancelled = Some(cancelled);
        self
    }

    /// The same, with someone who takes steps and notes as they are, not as a line.
    pub fn reporting(mut self, report: &'a dyn Fn(Report)) -> Context<'a> {
        self.report = Some(report);
        self
    }

    /// The same, with something the application keeps behind the model: a few things, of different
    /// types. Plugins that are part of CIMlens reach them by type (`native`); one that is loaded while the
    /// application runs has none.
    pub fn with_inner(mut self, inner: &'a dyn Any) -> Context<'a> {
        if let Some(free) = self.inner.iter_mut().find(|slot| slot.is_none()) {
            *free = Some(inner);
        }
        self
    }

    /// What the application keeps behind the model as a `T`, if it handed over one.
    pub fn native<T: Any>(&self) -> Option<&'a T> {
        self.inner.iter().flatten().find_map(|inner| inner.downcast_ref::<T>())
    }

    /// Say a line about the step at work.
    pub fn progress(&self, step: &str) {
        (self.progress)(step)
    }

    /// Say which of how many steps is at work.
    pub fn step(&self, done: usize, of: usize, step: &str) {
        self.step_found(done, of, step, 0)
    }

    /// The same, with how much the work has found so far.
    pub fn step_found(&self, done: usize, of: usize, step: &str, found: usize) {
        match self.report {
            Some(report) => report(Report::Step { done, of, step, found }),
            None => (self.progress)(&format!("{step} ({} of {of})", (done + 1).min(of))),
        }
    }

    /// Leave a line for the user to read when the work is done: what was left out, or cut short, and why.
    /// Where nobody keeps notes, it is said as the step at work.
    pub fn note(&self, line: &str) {
        match self.report {
            Some(report) => report(Report::Note(line)),
            None => (self.progress)(line),
        }
    }

    /// Whether the user asked for the work to stop. Long work looks between its steps, and returns what it has.
    pub fn cancelled(&self) -> bool {
        self.cancelled.is_some_and(|c| c())
    }
}

/// A file: its name, without a folder, and what is in it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct File {
    pub name: String,
    pub data: Vec<u8>,
}

impl File {
    pub fn text(name: &str, text: impl Into<String>) -> File {
        File { name: name.to_string(), data: text.into().into_bytes() }
    }
}

/// One part of a model that was read: a graph put together object by object, or a document in a format CIMlens reads.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Built(Built),
    Document(File),
}

impl From<Built> for Part {
    fn from(built: Built) -> Part {
        Part::Built(built)
    }
}

impl From<File> for Part {
    fn from(file: File) -> Part {
        Part::Document(file)
    }
}

/// What a source loaded.
pub struct Loaded {
    /// The graphs of the model: put together with a `GraphBuilder`, or documents where that is what
    /// the source has. Their names end like file names do (`…_EQ.xml`) so that profiles are recognised.
    pub graphs: Vec<Part>,
    /// What to call the model: it has no path.
    pub title: String,
    /// Things worth telling the user about the load: what was read, what was left out.
    pub notes: Vec<String>,
}

/// A place models come from besides files: a database, a service.
pub trait DataSource: Send + Sync {
    /// Short and stable; recent models are remembered by it.
    fn id(&self) -> &str;
    /// The name shown to the user.
    fn title(&self) -> &str;
    fn params(&self) -> Vec<Param>;
    /// Read the model. `progress` takes a line about the step at work.
    fn load(&self, values: &Values, progress: &dyn Fn(&str)) -> Result<Loaded, String>;
}

/// A kind of file models are read from.
pub trait Format: Send + Sync {
    fn id(&self) -> &str;
    /// The name of the format, as the dialog for opening files lists it.
    fn title(&self) -> &str;
    /// What files of the format end in, without the dot and in small letters.
    fn extensions(&self) -> Vec<String>;
    /// Read files of the format. `progress` takes a line about the step at work.
    fn read(&self, files: Vec<File>, progress: &dyn Fn(&str)) -> Result<Vec<Part>, String>;
    /// For formats that are part of CIMlens: read from the paths themselves into what the application
    /// builds models from, handed over as `into`, so that files need not be held in memory twice.
    /// `None` where the format has no such way, or does not know what it was handed; `read` is used then.
    fn open(&self, _paths: &[String], _into: &mut dyn Any, _progress: &dyn Fn(&str)) -> Option<Result<(), String>> {
        None
    }
}

/// A format the model, or something about it, goes out as.
pub trait Exporter: Send + Sync {
    fn id(&self) -> &str;
    /// As the Export menu lists it.
    fn title(&self) -> &str;
    fn params(&self) -> Vec<Param> {
        Vec::new()
    }
    /// The files to write. Where they go is asked of the user and is not the exporter's to know.
    fn export(&self, cx: &Context, values: &Values) -> Result<Vec<File>, String>;
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Error,
    Warning,
    Info,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::Info => "info",
        }
    }
}

/// Something a check has to say about the model.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Finding {
    /// Which rule of the check; findings of one rule are listed together.
    pub rule: String,
    /// The rule in a few words, and what it is about at length.
    pub title: String,
    pub doc: String,
    pub level: Level,
    /// Identifier of the object the finding is about, or the IRI of whatever else it is about (a class);
    /// none when it is about the model as a whole.
    pub object: Option<String>,
    /// IRI of the attribute it is about, when it is a single one.
    pub attribute: Option<String>,
    pub message: String,
    /// Where the rule is from, for checks that run rules of several origins (a rule file): rules of the
    /// same name in two groups are two rules.
    #[serde(default)]
    pub group: String,
    /// The profile the rule belongs to, by its short name ("EQ"), where it only looks at that profile's
    /// files. Empty: the finding goes by the profiles of its object.
    #[serde(default)]
    pub profile: String,
}

/// A check of the model whose findings join the problems list.
pub trait Check: Send + Sync {
    fn id(&self) -> &str;
    /// As the Model menu lists it.
    fn title(&self) -> &str;
    fn params(&self) -> Vec<Param> {
        Vec::new()
    }
    /// What the check finds. A long one says where it is (`cx.step`) and looks whether it should
    /// stop (`cx.cancelled`); stopped, it returns what it found so far.
    fn run(&self, cx: &Context, values: &Values) -> Result<Vec<Finding>, String>;
    /// For checks that are part of CIMlens and take long: run without the model held, so that the
    /// window stays usable meanwhile. `cx.model` is empty then; the check looks at the model for as
    /// long as it needs it and no longer (`cimlens::plugin::look`).
    fn detached(&self) -> bool {
        false
    }
}

/// The menu an entry goes into.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Menu {
    File,
    Edit,
    View,
    Go,
    Object,
    #[default]
    Model,
    Differences,
}

/// What must be there for an entry to apply.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Needs {
    /// A loaded model.
    #[default]
    Model,
    /// An object on show.
    Object,
}

/// Rows and columns to show the user.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Per row the identifier of the object it is about, to go there from the row; empty when rows are about none.
    pub objects: Vec<Option<String>>,
}

/// What a command comes to. Any of it may be there.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// A line or a few to tell the user.
    pub message: Option<String>,
    pub table: Option<Table>,
    /// Identifier of an object to show.
    pub reveal: Option<String>,
    /// Changes to make to the model. They are made as one step that Undo takes back, and show
    /// under Review Changes like the user's own.
    pub changes: Option<Difference>,
}

impl Outcome {
    pub fn message(text: impl Into<String>) -> Outcome {
        Outcome { message: Some(text.into()), ..Default::default() }
    }

    pub fn table(table: Table) -> Outcome {
        Outcome { table: Some(table), ..Default::default() }
    }

    pub fn changes(changes: Difference) -> Outcome {
        Outcome { changes: Some(changes), ..Default::default() }
    }
}

/// Something to do with the loaded model, with an entry in the menu.
pub trait Command: Send + Sync {
    fn id(&self) -> &str;
    /// As the menu lists it.
    fn title(&self) -> &str;
    fn menu(&self) -> Menu {
        Menu::Model
    }
    fn needs(&self) -> Needs {
        Needs::Model
    }
    fn params(&self) -> Vec<Param> {
        Vec::new()
    }
    fn run(&self, cx: &Context, values: &Values) -> Result<Outcome, String>;
}
