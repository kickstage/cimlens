//! A scanner for the flat subset of RDF/XML that CIMXML uses:
//!
//! ```xml
//! <rdf:RDF xmlns:...>
//!   <cim:Class rdf:ID="_id">              <!-- or rdf:about="#_id" -->
//!     <cim:Class.attr>literal</cim:Class.attr>
//!     <cim:Class.assoc rdf:resource="#_other"/>
//!   </cim:Class>
//! </rdf:RDF>
//! ```
//!
//! Nothing is copied: objects and properties are recorded as offsets into the
//! source buffer. Because the document is flat, a file can be cut at any
//! top-level element and the pieces parsed on separate threads. The cut points
//! are guessed (next `rdf:ID`/`rdf:about`) and every piece checks that it ends
//! exactly at nesting depth zero; if a guess was wrong the file is parsed again
//! in one piece.

use hashbrown::HashMap;
use memchr::{memchr, memmem, memrchr};
use rayon::prelude::*;

// The tables the scanner fills, and the numbering of names it shares with the rest of the model.
pub use cimlens_model::parse::{id_hash, ChunkOut, Frag, Interner, Prop, ESC, EXT, NONE, REF, SYM_MASK};

const RDF_NS: &[u8] = b"http://www.w3.org/1999/02/22-rdf-syntax-ns#";

#[derive(Debug)]
pub struct ParseError(pub &'static str, pub usize);

pub struct Header {
    pub body_start: usize,
    pub prefixes: Vec<(Vec<u8>, Vec<u8>)>,
    a_id: Vec<u8>,
    a_about: Vec<u8>,
    a_resource: Vec<u8>,
}

impl Header {
    /// The attribute a reference is written with, under the file's own prefix for RDF: `rdf:resource`.
    pub fn resource_attr(&self) -> &[u8] {
        &self.a_resource
    }
}

struct Tag<'a> {
    name: &'a [u8],
    end: usize,
    self_closing: bool,
}

#[inline]
fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// Parse the start tag whose `<` is at `lt`, reporting each attribute as
/// (name, value start, value end).
#[inline]
fn start_tag<'a>(s: &'a [u8], lt: usize, mut on_attr: impl FnMut(&'a [u8], usize, usize)) -> Result<Tag<'a>, ParseError> {
    let n = s.len();
    let mut i = lt + 1;
    while i < n && !is_ws(s[i]) && s[i] != b'>' && s[i] != b'/' {
        i += 1;
    }
    let name = &s[lt + 1..i];
    loop {
        while i < n && is_ws(s[i]) {
            i += 1;
        }
        if i >= n {
            return Err(ParseError("unterminated start tag", lt));
        }
        match s[i] {
            b'>' => return Ok(Tag { name, end: i + 1, self_closing: false }),
            b'/' => {
                if s.get(i + 1) == Some(&b'>') {
                    return Ok(Tag { name, end: i + 2, self_closing: true });
                }
                return Err(ParseError("stray '/' in start tag", i));
            }
            _ => {
                let an = i;
                while i < n && s[i] != b'=' && !is_ws(s[i]) {
                    i += 1;
                }
                let aname = &s[an..i];
                while i < n && is_ws(s[i]) {
                    i += 1;
                }
                if i >= n || s[i] != b'=' {
                    return Err(ParseError("attribute without value", an));
                }
                i += 1;
                while i < n && is_ws(s[i]) {
                    i += 1;
                }
                let q = *s.get(i).ok_or(ParseError("unterminated attribute", an))?;
                if q != b'"' && q != b'\'' {
                    return Err(ParseError("unquoted attribute value", i));
                }
                let vs = i + 1;
                let ve = vs + memchr(q, &s[vs..]).ok_or(ParseError("unterminated attribute", an))?;
                on_attr(aname, vs, ve);
                i = ve + 1;
            }
        }
    }
}

fn skip_to(s: &[u8], from: usize, needle: &[u8], what: &'static str) -> Result<usize, ParseError> {
    memmem::find(&s[from..], needle).map(|p| from + p + needle.len()).ok_or(ParseError(what, from))
}

pub fn parse_header(s: &[u8]) -> Result<Header, ParseError> {
    let mut pos = if s.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 };
    loop {
        let lt = pos + memchr(b'<', &s[pos..]).ok_or(ParseError("no root element", pos))?;
        let rest = &s[lt..];
        if rest.starts_with(b"<?") {
            pos = skip_to(s, lt, b"?>", "unterminated processing instruction")?;
        } else if rest.starts_with(b"<!--") {
            pos = skip_to(s, lt + 4, b"-->", "unterminated comment")?;
        } else if rest.starts_with(b"<!") {
            pos = skip_to(s, lt, b">", "unterminated declaration")?;
        } else {
            let mut prefixes: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
            let tag = start_tag(s, lt, |n, vs, ve| {
                if n == b"xmlns" {
                    prefixes.push((Vec::new(), s[vs..ve].to_vec()));
                } else if let Some(p) = n.strip_prefix(b"xmlns:") {
                    prefixes.push((p.to_vec(), s[vs..ve].to_vec()));
                }
            })?;
            let rdf = prefixes.iter().find(|(_, ns)| ns == RDF_NS).map(|(p, _)| p.clone()).unwrap_or_else(|| b"rdf".to_vec());
            let attr = |local: &[u8]| [&rdf[..], b":", local].concat();
            return Ok(Header { body_start: tag.end, a_id: attr(b"ID"), a_about: attr(b"about"), a_resource: attr(b"resource"), prefixes });
        }
    }
}

/// Per-thread cache in front of the interner, keyed by the qualified name as written.
struct Syms<'a> {
    cache: HashMap<&'a [u8], u32>,
    hdr: &'a Header,
    interner: &'a Interner,
}

impl<'a> Syms<'a> {
    #[inline]
    fn get(&mut self, qname: &'a [u8]) -> u32 {
        if let Some(&v) = self.cache.get(qname) {
            return v;
        }
        let (prefix, local) = match memchr(b':', qname) {
            Some(c) => (&qname[..c], &qname[c + 1..]),
            None => (&qname[..0], qname),
        };
        let v = match self.hdr.prefixes.iter().find(|(p, _)| p == prefix) {
            Some((_, ns)) => self.interner.intern(&[&ns[..], local].concat()),
            None => self.interner.intern(qname),
        };
        self.cache.insert(qname, v);
        v
    }
}

/// Reduce an identifier or reference to the bare mRID so that `rdf:ID="_x"`,
/// `rdf:about="#_x"` and `rdf:about="urn:uuid:x"` all meet. The flag is false
/// for absolute IRIs, which point outside the model (enumeration values).
#[inline]
fn norm_id(s: &[u8], vs: usize, ve: usize, is_rdf_id: bool) -> (usize, usize, bool) {
    let v = &s[vs..ve];
    if v.starts_with(b"#_") {
        (vs + 2, ve, true)
    } else if v.starts_with(b"#") {
        (vs + 1, ve, true)
    } else if v.starts_with(b"urn:uuid:") {
        (vs + 9, ve, true)
    } else if v.starts_with(b"_") {
        (vs + 1, ve, true)
    } else {
        (vs, ve, is_rdf_id)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn parse_chunk(s: &[u8], start: usize, end: usize, base: u64, file: u32, hdr: &Header, interner: &Interner, last: bool) -> Result<ChunkOut, ParseError> {
    let mut syms = Syms { cache: HashMap::new(), hdr, interner };
    let mut frags: Vec<Frag> = Vec::with_capacity((end - start) / 300 + 16);
    let mut props: Vec<Prop> = Vec::with_capacity((end - start) / 48 + 16);
    let mut depth = 0u32;
    let mut pos = start;
    let mut closed_root = false;
    // Open literal property: (predicate, content start, needs decoding).
    let mut lit: Option<(u32, usize, bool)> = None;

    while pos < end {
        let Some(rel) = memchr(b'<', &s[pos..end]) else {
            break;
        };
        let lt = pos + rel;
        match s.get(lt + 1).copied() {
            Some(b'/') => {
                let gt = lt + memchr(b'>', &s[lt..]).ok_or(ParseError("unterminated end tag", lt))?;
                match depth {
                    0 => {
                        closed_root = true;
                        break;
                    }
                    1 => {
                        let f = frags.last_mut().unwrap();
                        f.prop_len = props.len() as u32 - f.prop_start;
                        depth = 0;
                    }
                    2 => {
                        if let Some((pred, ls, esc)) = lit.take() {
                            let esc = esc || memchr(b'&', &s[ls..lt]).is_some();
                            props.push(Prop { pred: pred | if esc { ESC } else { 0 }, len: (lt - ls) as u32, off: base + ls as u64 });
                        }
                        depth = 1;
                    }
                    _ => depth -= 1,
                }
                pos = gt + 1;
            }
            Some(b'!') => {
                let rest = &s[lt..];
                if rest.starts_with(b"<!--") {
                    pos = skip_to(s, lt + 4, b"-->", "unterminated comment")?;
                } else if rest.starts_with(b"<![CDATA[") {
                    pos = skip_to(s, lt + 9, b"]]>", "unterminated CDATA")?;
                    if let Some(l) = lit.as_mut() {
                        l.2 = true;
                    }
                } else {
                    return Err(ParseError("unexpected declaration", lt));
                }
            }
            Some(b'?') => pos = skip_to(s, lt, b"?>", "unterminated processing instruction")?,
            Some(_) => match depth {
                0 => {
                    let mut id = None;
                    let tag = start_tag(s, lt, |n, vs, ve| {
                        if n == hdr.a_id {
                            id = Some((vs, ve, true));
                        } else if n == hdr.a_about {
                            id = Some((vs, ve, false));
                        }
                    })?;
                    let (a, b) = match id {
                        Some((vs, ve, is_id)) => {
                            let (a, b, _) = norm_id(s, vs, ve, is_id);
                            (a, b)
                        }
                        None => (lt, lt),
                    };
                    frags.push(Frag {
                        id_off: base + a as u64,
                        id_hash: id_hash(&s[a..b]),
                        id_len: (b - a) as u32,
                        class: syms.get(tag.name),
                        prop_start: props.len() as u32,
                        prop_len: 0,
                        graph: file,
                    });
                    if !tag.self_closing {
                        depth = 1;
                    }
                    pos = tag.end;
                }
                1 => {
                    let mut res = None;
                    let tag = start_tag(s, lt, |n, vs, ve| {
                        if n == hdr.a_resource {
                            res = Some((vs, ve));
                        }
                    })?;
                    let pred = syms.get(tag.name);
                    if let Some((vs, ve)) = res {
                        let (a, b, local) = norm_id(s, vs, ve, false);
                        props.push(Prop { pred: pred | REF | if local { 0 } else { EXT }, len: (b - a) as u32, off: base + a as u64 });
                        if !tag.self_closing {
                            depth = 2;
                        }
                    } else if tag.self_closing {
                        props.push(Prop { pred, len: 0, off: base + tag.end as u64 });
                    } else {
                        depth = 2;
                        lit = Some((pred, tag.end, false));
                    }
                    pos = tag.end;
                }
                _ => {
                    // Markup inside a property value (rdf:parseType, nested
                    // descriptions). Kept as part of the raw value.
                    let tag = start_tag(s, lt, |_, _, _| {})?;
                    if !tag.self_closing {
                        depth += 1;
                    }
                    if let Some(l) = lit.as_mut() {
                        l.2 = true;
                    }
                    pos = tag.end;
                }
            },
            None => return Err(ParseError("unexpected end of input", lt)),
        }
    }

    if pos > end {
        return Err(ParseError("element crosses chunk boundary", end));
    }
    if closed_root != last && !(last && depth == 0) {
        return Err(ParseError("document root closed inside a chunk", pos));
    }
    if !closed_root && depth != 0 {
        return Err(ParseError("chunk does not end between top-level elements", end));
    }
    Ok(ChunkOut { frags, props })
}

/// Guess offsets of top-level elements roughly every `chunk_bytes`.
fn split_points(s: &[u8], hdr: &Header, chunk_bytes: usize) -> Vec<usize> {
    const WINDOW: usize = 1 << 18;
    let mut points = vec![hdr.body_start];
    let mut target = hdr.body_start + chunk_bytes;
    while target < s.len() {
        let win = &s[target..(target + WINDOW).min(s.len())];
        let hit = match (memmem::find(win, &hdr.a_id), memmem::find(win, &hdr.a_about)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if let Some(lt) = hit.and_then(|h| memrchr(b'<', &s[..target + h])) {
            if lt > *points.last().unwrap() {
                points.push(lt);
                target = lt;
            }
        }
        target += chunk_bytes;
    }
    points
}

pub fn parse_file(s: &[u8], file: u32, base: u64, interner: &Interner, chunk_bytes: usize) -> Result<Vec<ChunkOut>, ParseError> {
    let hdr = parse_header(s)?;
    let pts = split_points(s, &hdr, chunk_bytes);
    if pts.len() > 1 {
        let parallel: Result<Vec<ChunkOut>, ParseError> = (0..pts.len())
            .into_par_iter()
            .map(|i| {
                let end = pts.get(i + 1).copied().unwrap_or(s.len());
                parse_chunk(s, pts[i], end, base, file, &hdr, interner, i + 1 == pts.len())
            })
            .collect();
        if let Ok(chunks) = parallel {
            return Ok(chunks);
        }
    }
    parse_chunk(s, hdr.body_start, s.len(), base, file, &hdr, interner, true).map(|c| vec![c])
}

/// A value as it means, from how a file has it: entities and CDATA sections taken apart.
pub fn decode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find(['&', '<']) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(body) = rest.strip_prefix("<![CDATA[") {
            let end = body.find("]]>").unwrap_or(body.len());
            out.push_str(&body[..end]);
            rest = body.get(end + 3..).unwrap_or("");
            continue;
        }
        let Some(semi) = rest.find(';').filter(|_| rest.starts_with('&')) else {
            out.push_str(&rest[..1]);
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..semi];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent.strip_prefix("#x").and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok())).and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
  <!-- a comment with rdf:ID="_fake" in it -->
  <cim:Substation rdf:ID="_s1">
    <cim:IdentifiedObject.name>A &amp; B</cim:IdentifiedObject.name>
    <cim:Substation.Region rdf:resource="#_r1"/>
  </cim:Substation>
  <cim:VoltageLevel rdf:about="urn:uuid:v1">
    <cim:VoltageLevel.Substation rdf:resource='#_s1' />
    <cim:IdentifiedObject.description></cim:IdentifiedObject.description>
    <cim:IdentifiedObject.shortName/>
    <cim:X.kind rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#Kind.a"/>
  </cim:VoltageLevel>
  <cim:Empty rdf:ID="_e1"/>
</rdf:RDF>
"##;

    fn text(s: &[u8], off: u64, len: u32) -> &str {
        std::str::from_utf8(&s[off as usize..off as usize + len as usize]).unwrap()
    }

    fn check(chunks: Vec<ChunkOut>, names: &[String]) {
        let s = DOC.as_bytes();
        let frags: Vec<(&Frag, &ChunkOut)> = chunks.iter().flat_map(|c| c.frags.iter().map(move |f| (f, c))).collect();
        let ids: Vec<&str> = frags.iter().map(|(f, _)| text(s, f.id_off, f.id_len)).collect();
        assert_eq!(ids, ["s1", "v1", "e1"]);
        let (f, c) = frags[0];
        let p = &c.props[f.prop_start as usize..(f.prop_start + f.prop_len) as usize];
        assert_eq!(p.len(), 2);
        assert_eq!(text(s, p[0].off, p[0].len), "A &amp; B");
        assert!(p[0].pred & ESC != 0 && p[0].pred & REF == 0);
        assert_eq!(text(s, p[1].off, p[1].len), "r1");
        assert!(p[1].pred & REF != 0 && p[1].pred & EXT == 0);
        assert!(names[(p[1].pred & SYM_MASK) as usize].ends_with("#Substation.Region"));
        let (f, c) = frags[1];
        let p = &c.props[f.prop_start as usize..(f.prop_start + f.prop_len) as usize];
        assert_eq!(p.len(), 4);
        assert_eq!(text(s, p[0].off, p[0].len), "s1");
        assert_eq!(p[1].len, 0);
        assert_eq!(p[2].len, 0);
        assert!(p[3].pred & EXT != 0);
        assert_eq!(frags[2].0.prop_len, 0);
    }

    #[test]
    fn whole_and_chunked_agree() {
        let s = DOC.as_bytes();
        for chunk in [1usize << 20, 40, 7, 1] {
            let interner = Interner::default();
            let chunks = parse_file(s, 0, 0, &interner, chunk).unwrap();
            check(chunks, &interner.into_names());
        }
    }

    #[test]
    fn bad_split_is_rejected() {
        let s = DOC.as_bytes();
        let interner = Interner::default();
        let hdr = parse_header(s).unwrap();
        let mid = memmem::find(s, b"<cim:Substation.Region").unwrap();
        assert!(parse_chunk(s, hdr.body_start, mid, 0, 0, &hdr, &interner, false).is_err());
    }
}
