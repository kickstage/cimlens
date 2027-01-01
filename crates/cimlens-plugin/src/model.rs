//! The loaded model as a plugin reads it: in identifiers and text.

use serde::{Deserialize, Serialize};

/// An object of the model, by what tells it apart.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Object {
    /// The bare identifier: the mRID without `_` or `urn:uuid:`.
    pub id: String,
    /// The IRI of its class.
    pub class: String,
    /// What `IdentifiedObject.name` says, where the object has one.
    pub name: Option<String>,
}

/// What an attribute of an object holds.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Has {
    Literal(String),
    /// Another object, by its bare identifier. It need not be part of the loaded model.
    Reference(String),
    /// Something outside the model by its IRI: a value of an enumeration.
    Resource(String),
}

impl Has {
    /// The value as text, whatever it is.
    pub fn text(&self) -> &str {
        match self {
            Has::Literal(v) | Has::Reference(v) | Has::Resource(v) => v,
        }
    }
}

/// One attribute of an object as one of the loaded files states it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Attribute {
    /// The IRI of the attribute.
    pub pred: String,
    pub value: Has,
    /// The file that says so, by its name.
    pub file: String,
}

/// A reference to an object: who refers to it, and as what.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Reference {
    pub from: String,
    pub pred: String,
}

/// One object of a `scan`, with the values asked for.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: String,
    pub class: String,
    /// One per attribute asked for; nothing where the object does not have it.
    pub values: Vec<Option<String>>,
}

/// The loaded model, to read. Objects are named by their bare identifiers; classes and attributes
/// by their IRIs, or wherever a `suffix` is asked for by how their IRI ends (`IdentifiedObject.name`).
pub trait Model {
    /// How many objects there are.
    fn count(&self) -> usize;
    /// The classes that have objects, with how many: IRI and count.
    fn classes(&self) -> Vec<(String, usize)>;
    /// The names of the loaded files.
    fn files(&self) -> Vec<String>;
    /// Objects in the order of the model, `limit` of them from the `offset`th; of the class whose IRI ends in `class`, or of all.
    fn objects(&self, class: Option<&str>, offset: usize, limit: usize) -> Vec<Object>;
    fn object(&self, id: &str) -> Option<Object>;
    /// Everything the loaded files say about an object.
    fn attributes(&self, id: &str) -> Vec<Attribute>;
    /// The references to an object.
    fn incoming(&self, id: &str) -> Vec<Reference>;
    /// The first plain value of an object whose attribute ends in `suffix`.
    fn literal(&self, id: &str, suffix: &str) -> Option<String>;
    /// The whole IRI of the attribute or class that ends in `suffix`, where the model uses one.
    fn iri(&self, suffix: &str) -> Option<String>;
    /// Every object, or every object of the class ending in `class`, with the first value of each attribute
    /// ending in one of `attributes`: a pass over the model in one go.
    fn scan(&self, class: Option<&str>, attributes: &[&str]) -> Vec<Row>;
    /// Objects whose name, description or identifier has `query` in it, `limit` at most.
    fn search(&self, query: &str, limit: usize) -> Vec<Object>;
}
