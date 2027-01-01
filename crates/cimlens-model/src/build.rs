//! A graph put together object by object, for models that do not come as
//! CIMXML: a data source reads its database or service and says what objects
//! there are and what they have. The result goes into the store beside
//! parsed files, as the same tables the parser makes; its values are kept in
//! a buffer of its own in place of a file's text.

use crate::input::Source;
use crate::parse::{ChunkOut, Interner};

pub use cimlens_plugin::tables::{Built, GraphBuilder};

/// How a graph is written that is kept as the text it was read from. The store takes such a graph apart
/// through its syntax and reads its values through it, and knows nothing of the syntax itself. CIMXML is one.
pub trait Syntax: Sync {
    /// Take the text of a graph apart: the fragments and properties in it, as places in the text. `base` is
    /// where the text begins among the model's graphs; names are numbered through `symbols`. A large text
    /// may be taken apart in pieces of about `chunk_bytes` at once. An error says what is wrong, and at which byte.
    fn parse(&self, text: &[u8], graph: u32, base: u64, symbols: &Interner, chunk_bytes: usize) -> Result<Vec<ChunkOut>, (String, usize)>;

    /// A value as it means, from how the text has it where the parser flagged it (`ESC`).
    fn decode(&self, raw: &str) -> String;
}

/// What a model is built from: graphs kept as the text they were read from, and graphs that were put together.
pub enum Input {
    Text { source: Source, syntax: &'static dyn Syntax },
    Built(Built),
}

impl From<Built> for Input {
    fn from(built: Built) -> Input {
        Input::Built(built)
    }
}
