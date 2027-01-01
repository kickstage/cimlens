//! A graph that was read from a file, as that file with what changed since
//! put in place: values exchanged, elements of objects and properties that
//! went cut out, and what was added written in. Every other byte is the
//! file's.

use super::rdfxml::{escape, split, Spaces};
use super::write::{self, refer, Mode};
use crate::ops::same;
use crate::parse::{parse_header, Frag, Header, Prop, EXT, REF};
use crate::store::Store;
use memchr::memmem;

/// `data[at..end]` gives way to `new`.
pub(crate) struct Splice {
    at: usize,
    end: usize,
    new: Vec<u8>,
}

/// `data[from..to]` with the splices that lie in it.
fn spliced(data: &[u8], from: usize, to: usize, mut splices: Vec<Splice>) -> Vec<u8> {
    splices.sort_by_key(|s| (s.at, s.end));
    let mut out = Vec::with_capacity(to - from + splices.iter().map(|s| s.new.len()).sum::<usize>());
    let mut done = from;
    for s in splices {
        if s.at < done || s.end > to {
            continue;
        }
        out.extend_from_slice(&data[done..s.at]);
        out.extend_from_slice(&s.new);
        done = s.end;
    }
    out.extend_from_slice(&data[done..to]);
    out
}

/// A stretch of a file widened to the whole lines it stands on, when nothing else stands on them.
fn lines(data: &[u8], start: usize, end: usize) -> (usize, usize) {
    let lead = data[..start].iter().rev().take_while(|&&b| b == b' ' || b == b'\t').count();
    if start - lead > 0 && data[start - lead - 1] != b'\n' {
        return (start, end);
    }
    let trail = data[end..].iter().take_while(|&&b| b == b' ' || b == b'\t' || b == b'\r').count();
    match data.get(end + trail) {
        Some(b'\n') => (start - lead, end + trail + 1),
        _ => (start, end),
    }
}

/// The element of a property whose value stands at `at`: from its `<` to the end of the tag that closes it.
fn prop_range(data: &[u8], at: usize) -> Option<(usize, usize)> {
    let start = data[..at].iter().rposition(|&b| b == b'<')?;
    let gt = at + data[at..].iter().position(|&b| b == b'>')?;
    let end = if data[gt - 1] == b'/' {
        gt + 1
    } else {
        let close = gt + memmem::find(&data[gt..], b"</")?;
        close + data[close..].iter().position(|&b| b == b'>')? + 1
    };
    Some((start, end))
}

/// Where the element of an object begins and ends, given where its identifier stands.
pub(crate) fn element_range(data: &[u8], id_at: usize) -> Option<(usize, usize)> {
    // The identifier sits in the start tag: the element begins at the `<` before it.
    let start = data[..id_at].iter().rposition(|&b| b == b'<')?;
    let name_end = start + 1 + data[start + 1..].iter().position(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/'))?;
    let name = &data[start + 1..name_end];
    let tag_end = id_at + data[id_at..].iter().position(|&b| b == b'>')?;
    let end = if data[tag_end - 1] == b'/' {
        tag_end + 1
    } else {
        let close = [b"</", name].concat();
        // `</cim:Switch` also begins `</cim:Switch.open>`: the name has to end there.
        let at = memmem::find_iter(&data[tag_end..], &close).map(|i| tag_end + i).find(|&i| data.get(i + close.len()).is_some_and(|&b| b == b'>' || b.is_ascii_whitespace()))?;
        at + data[at..].iter().position(|&b| b == b'>')? + 1
    };
    Some((start, end))
}

pub struct Text<'a> {
    st: &'a Store,
    graph: usize,
    data: &'a [u8],
    header: Header,
    /// The file's prefixes, and after them those of namespaces it does not declare yet.
    spaces: Spaces,
    declared: usize,
    mode: Mode,
    rdf: String,
    /// What objects of the file stand indented by.
    pub indent: String,
}

impl<'a> Text<'a> {
    pub fn new(st: &'a Store, graph: usize, mode: Mode) -> Option<Text<'a>> {
        let data = st.graphs[graph].text()?;
        let header = parse_header(data).ok()?;
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        let spaces = Spaces(header.prefixes.iter().filter(|(p, _)| !p.is_empty()).map(|(p, ns)| (text(p), text(ns))).collect());
        let rdf = text(header.resource_attr()).split(':').next().unwrap_or("rdf").to_string();
        let first = header.body_start + data[header.body_start..].iter().position(|&b| b == b'<').unwrap_or(0);
        let lead = data[..first].iter().rev().take_while(|&&b| b == b' ' || b == b'\t').count();
        let own_line = first > lead && data[first - lead - 1] == b'\n' && !data[first..].starts_with(b"</");
        let indent = if own_line { text(&data[first - lead..first]) } else { String::new() };
        Some(Text { st, graph, data, declared: spaces.0.len(), spaces, header, mode, rdf, indent })
    }

    fn at(&self, off: u64) -> usize {
        self.st.place_in(self.graph, off)
    }

    /// Where the element of a fragment of this file stands.
    pub fn range(&self, f: &Frag) -> Option<(usize, usize)> {
        if !self.st.in_text(f.id_off) {
            return None;
        }
        element_range(self.data, self.at(f.id_off))
    }

    /// The same widened to its lines.
    fn whole(&self, f: &Frag) -> Option<(usize, usize)> {
        self.range(f).map(|(start, end)| lines(self.data, start, end))
    }

    /// What was added goes under the prefix its namespace has in the file. One the file does not
    /// declare gets the prefix that was asked for when it came in, or one that is free.
    fn name(spaces: &mut Spaces, st: &Store, graph: usize, iri: &str) -> String {
        let (space, _) = split(iri);
        if !spaces.0.iter().any(|(_, s)| s == space) {
            let asked = st.edits.structure.prefix(graph, space).unwrap_or("ext");
            let free = std::iter::once(asked.to_string()).chain((2..).map(|n| format!("{asked}{n}"))).find(|p| !spaces.0.iter().any(|(q, _)| q == p)).unwrap();
            spaces.0.push((free, space.to_string()));
        }
        spaces.name(iri)
    }

    /// Declarations of the namespaces that came in with what was added, to stand in the root's tag.
    pub fn declarations(&self) -> String {
        let mut out = String::new();
        for (prefix, space) in &self.spaces.0[self.declared..] {
            out.push_str(&format!(" xmlns:{prefix}=\""));
            escape(space, true, &mut out);
            out.push('"');
        }
        out
    }

    /// The file up to its first object, with those declarations.
    pub fn head(&self) -> Vec<u8> {
        let gt = self.header.body_start - 1;
        let fits = self.data.get(gt) == Some(&b'>') && self.data[gt - 1] != b'/';
        let decl = if fits { self.declarations() } else { String::new() };
        [&self.data[..gt], decl.as_bytes(), &self.data[gt..self.header.body_start]].concat()
    }

    /// Where the root's tag ends.
    pub fn body_start(&self) -> usize {
        self.header.body_start
    }

    /// The tag that closes the document, as the file wrote it.
    pub fn close(&self) -> &'a [u8] {
        self.data.iter().rposition(|&b| b == b'<').map_or(&b"</rdf:RDF>\n"[..], |at| &self.data[at..])
    }

    fn written(&mut self, fi: usize, indent: &str) -> String {
        let (st, graph) = (self.st, self.graph);
        let range = st.frag_props(fi as u32);
        let mut out = String::new();
        let spaces = &mut self.spaces;
        write::element(st, &st.frags[fi], &st.props[range.clone()], range.start, self.mode, &mut |iri| Text::name(spaces, st, graph, iri), &self.rdf, indent, &mut out);
        out
    }

    /// What has to change in the text of a fragment that was read from the file.
    fn splices(&mut self, fi: usize, out: &mut Vec<Splice>) {
        let (st, data, graph) = (self.st, self.data, self.graph);
        let f = &st.frags[fi];
        for pi in st.frag_props(fi as u32) {
            let p = &st.props[pi];
            // A value given to something that was added is written with it.
            let Some(now) = st.edits.current(pi).filter(|_| st.in_text(p.off)) else { continue };
            let (at, mut text) = (self.at(p.off), String::new());
            let end = at + p.len as usize;
            if p.pred & REF != 0 && p.pred & EXT == 0 {
                // The reference names another object: from the quote on, as it may carry `#_` or `urn:uuid:`.
                let Some(from) = data[..at].iter().rposition(|&b| b == b'"' || b == b'\'').map(|q| q + 1) else { continue };
                escape(&refer(st, now), true, &mut text);
                out.push(Splice { at: from, end, new: text.into_bytes() });
            } else if self.mode == Mode::Now {
                escape(now, p.pred & REF != 0, &mut text);
                out.push(Splice { at, end, new: text.into_bytes() });
            }
        }

        let Some(loaded) = st.edits.structure.net.changed.get(&f.id_off) else { return };
        let range = st.frag_props(fi as u32);
        let now = &st.props[range.clone()];
        for p in loaded.iter().filter(|p| !now.iter().any(|n| same(n, p))) {
            let Some((start, end)) = prop_range(data, self.at(p.off)) else { continue };
            let (from, to) = lines(data, start, end);
            out.push(Splice { at: from, end: to, new: Vec::new() });
        }
        let resource = String::from_utf8_lossy(self.header.resource_attr()).into_owned();
        let spaces = &mut self.spaces;
        let children: Vec<String> = now
            .iter()
            .enumerate()
            .filter(|(_, p)| !loaded.iter().any(|l| same(l, p)))
            .map(|(i, p): (usize, &Prop)| {
                let mut child = String::new();
                write::child(st, p, range.start + i, self.mode, &mut |iri| Text::name(spaces, st, graph, iri), &resource, &mut child);
                child
            })
            .collect();
        let Some((start, end)) = element_range(data, self.at(f.id_off)).filter(|_| !children.is_empty()) else { return };
        if data[..end].ends_with(b"/>") && !data[start..end].contains(&b'\n') && memmem::find(&data[start..end], b"</").is_none() {
            // Written `<cim:X rdf:ID="a"/>`: the element is opened up to take them.
            let tag = &data[start + 1..start + 1 + data[start + 1..end].iter().position(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/')).unwrap_or(0)];
            out.push(Splice { at: end - 2, end, new: [b">", children.concat().as_bytes(), b"</", tag, b">"].concat() });
            return;
        }
        let Some(close) = memmem::rfind(&data[start..end], b"</").map(|at| start + at) else { return };
        let line = data[..close].iter().rposition(|&b| b == b'\n').map_or(0, |at| at + 1);
        if line > start && data[line..close].iter().all(|&b| b == b' ' || b == b'\t') {
            // Indented as the attribute above; the first of an object goes one step in from its closing tag.
            let above = data[..line - 1].iter().rposition(|&b| b == b'\n').map_or(0, |at| at + 1);
            let lead = |from: usize| &data[from..from + data[from..].iter().take_while(|&&b| b == b' ' || b == b'\t').count()];
            let indent = if above > start { lead(above).to_vec() } else { [lead(line), if lead(line).contains(&b'\t') { &b"\t"[..] } else { &b"  "[..] }].concat() };
            let newline: &[u8] = if data[..line].ends_with(b"\r\n") { b"\r\n" } else { b"\n" };
            let new = children.iter().flat_map(|c| [&indent[..], c.as_bytes(), newline].concat()).collect();
            out.push(Splice { at: line, end: line, new });
        } else {
            out.push(Splice { at: close, end: close, new: children.concat().into_bytes() });
        }
    }

    /// The element of a fragment as it stands now, and where it begins in the file if it is the file's.
    pub fn element(&mut self, fi: usize) -> Option<(Option<usize>, Vec<u8>)> {
        let f = &self.st.frags[fi];
        if !self.st.in_text(f.id_off) {
            return Some((None, self.written(fi, "").trim_end().as_bytes().to_vec()));
        }
        let (start, end) = self.range(f)?;
        let mut splices = Vec::new();
        self.splices(fi, &mut splices);
        Some((Some(start), spliced(self.data, start, end, splices)))
    }

    /// The element of a fragment as the file has it.
    pub fn loaded(&self, f: &Frag) -> Option<&'a [u8]> {
        self.range(f).map(|(start, end)| &self.data[start..end])
    }

    /// The whole file as it stands now.
    pub fn render(mut self) -> Vec<u8> {
        let (st, data) = (self.st, self.data);
        let net = &st.edits.structure.net;
        let mut edited: Vec<usize> = st.edits.props().iter().map(|&p| st.frag_of(p as usize) as usize).collect();
        edited.dedup();
        let mut splices = Vec::new();
        let mut tail = String::new();
        let structural = !net.changed.is_empty() || !net.added.is_empty();
        let run = st.graph_frags(self.graph);
        let look: Vec<usize> = if structural { run.collect() } else { edited.iter().copied().filter(|fi| run.contains(fi)).collect() };
        for fi in look {
            let f = &st.frags[fi];
            if !st.in_text(f.id_off) {
                let indent = self.indent.clone();
                tail.push_str(&self.written(fi, &indent));
            } else if edited.binary_search(&fi).is_ok() || net.changed.contains_key(&f.id_off) {
                self.splices(fi, &mut splices);
            }
        }
        for rec in net.removed.values().filter(|r| r.frag.graph as usize == self.graph) {
            if let Some((from, to)) = self.whole(&rec.frag) {
                splices.push(Splice { at: from, end: to, new: Vec::new() });
            }
        }
        if !tail.is_empty() {
            // Before the tag that closes the document, on lines of their own.
            let close = data.iter().rposition(|&b| b == b'<').unwrap_or(data.len());
            let at = close - data[..close].iter().rev().take_while(|&&b| b == b' ' || b == b'\t').count();
            let new = if at > 0 && data[at - 1] != b'\n' { format!("\n{tail}") } else { tail };
            splices.push(Splice { at, end: at, new: new.into_bytes() });
        }
        let gt = self.header.body_start - 1;
        if self.spaces.0.len() > self.declared && data.get(gt) == Some(&b'>') && data[gt - 1] != b'/' {
            splices.push(Splice { at: gt, end: gt, new: self.declarations().into_bytes() });
        }
        spliced(data, 0, data.len(), splices)
    }
}
