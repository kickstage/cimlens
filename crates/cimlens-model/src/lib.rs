//! A compact, schema-agnostic object store for CIM models that can be queried
//! without copying and changed.
//!
//! This is the ground the rest of CIMlens stands on: the tables a graph is
//! made of (`parse`), what a model is built from (`build`, `input`,
//! `source`), the model (`store`) and changing it (`edit`, `ops`). How a
//! graph is written as text is not known here: a graph that is kept as its
//! text brings its syntax along (`build::Syntax`), and CIMXML is one, in
//! `cimlens-cimxml`.

pub mod build;
pub mod edit;
pub mod input;
pub mod names;
// The tables behind structural edits; for the crates of this workspace.
#[doc(hidden)]
pub mod ops;
pub mod parse;
pub mod source;
pub mod stamp;
pub mod store;
