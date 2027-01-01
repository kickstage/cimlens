//! CIMlens as a library: a loaded model with its schema and views (`view`),
//! and what can be done with one.
//!
//! The model itself is `cimlens-model`, CIMXML is `cimlens-cimxml` and
//! difference models are `cimlens-diff`; their modules are found here as
//! well, so that this is the one crate to build on.

#[cfg(test)]
pub use cimlens_cimxml::fixtures;
pub use cimlens_diff::{compare, diff};
// CIMXML is a plugin of its own; as a library its parts are found here under the names they always had.
pub use cimlens_cimxml::{codec, input, parse, xml};
pub use cimlens_model::{build, edit, names, ops, source, stamp, store};

pub mod export;
pub mod plugin;
pub mod project;
pub mod schema;
pub mod standards;
pub mod structure;
pub mod table;
pub mod validate;
pub mod view;
pub mod workspace;
