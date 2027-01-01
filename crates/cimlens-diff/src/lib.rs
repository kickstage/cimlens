//! How models differ.
//!
//! `diff` is the difference model of IEC 61970-552: reading one, applying it
//! to a loaded model, and writing the edits made to a model as one.
//! `compare` tells two loaded models apart and writes what it finds the same way.

pub mod compare;
pub mod diff;
