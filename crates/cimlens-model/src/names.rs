//! What things are called for short: the last part of an IRI, of a path, of an identifier.

/// The name of a class or attribute without its namespace.
pub fn local(iri: &str) -> &str {
    iri.rsplit(['#', '/']).next().unwrap_or(iri)
}

/// Short name of a source: the entry inside an archive, or the file without its folders.
pub fn file_name(source: &str) -> &str {
    let inner = source.rsplit('!').next().unwrap_or(source);
    inner.rsplit(['/', '\\']).next().unwrap_or(inner)
}

/// An identifier without what a file writes around it: `#_`, `_` or `urn:uuid:`.
pub fn bare(id: &str) -> &str {
    id.strip_prefix("urn:uuid:").or(id.strip_prefix("#_")).or(id.strip_prefix('#')).or(id.strip_prefix('_')).unwrap_or(id)
}
