//! Changes to a model as statements, the way a difference model (IEC 61970-552) has them.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
pub enum Value {
    Literal(String),
    /// As written: `#_id`, `urn:uuid:id` or the IRI of an enumeration value.
    Resource(String),
}

/// One statement of a difference: this object has this value for this attribute.
#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
pub struct Stmt {
    /// Object id without `#_`, `_` or `urn:uuid:`.
    pub subject: String,
    pub pred: String,
    pub value: Value,
}

/// How to get from one model to another: the statements to add, and the ones they replace.
#[derive(Serialize, Deserialize, Debug, Default, PartialEq, Clone)]
pub struct Difference {
    pub forward: Vec<Stmt>,
    pub reverse: Vec<Stmt>,
}
