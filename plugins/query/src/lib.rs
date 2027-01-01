//! SPARQL over the loaded model.
//!
//! The model is not copied into a triple store: the evaluator (Oxigraph's
//! `spareval`) asks for statements by pattern, and the patterns are answered
//! from the store's own indexes. A term is a number wherever the store has
//! one (an object, a class or property), and a place in a file for a value.
//!
//! The statements are those the N-Triples export writes: objects are named
//! `urn:uuid:<id>`, values are typed from the schema. The default graph is
//! the whole model; every file is also a named graph, named by its model
//! header (`md:FullModel`), so `GRAPH ?g { ... }` tells which file says what.

use cimlens::export::{self, RDF_TYPE};
use cimlens::parse::{EXT, NONE, REF, SYM_MASK};
use cimlens::plugin::{Host, Plugin};
use cimlens::schema::Schema;
use cimlens::store::Store;
use oxrdf::{Literal, NamedNode, Term};
use serde::Serialize;
use spareval::{CancellationToken, InternalQuad, QueryEvaluationError, QueryEvaluator, QueryResults, QueryableDataset};
use spargebra::SparqlParser;
use std::borrow::Cow;
use std::collections::HashMap;
use std::convert::Infallible;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
const URN: &str = "urn:uuid:";

/// The query view as a plugin: one of the standard plugins of CIMlens, always there.
pub struct Query;

impl Plugin for Query {
    fn id(&self) -> &str {
        "query"
    }

    fn title(&self) -> &str {
        "Query"
    }

    fn register(&self, host: &mut Host) {
        host.page("query", "Query");
    }
}

/// Prefixes a query may use without declaring them: those of the model's own
/// namespaces, and the ones every query needs.
pub fn prefixes(store: &Store) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> =
        vec![("rdf".into(), "http://www.w3.org/1999/02/22-rdf-syntax-ns#".into()), ("rdfs".into(), "http://www.w3.org/2000/01/rdf-schema#".into()), ("xsd".into(), XSD.into())];
    let mut others = 0;
    for iri in &store.syms {
        let Some(at) = iri.rfind(['#', '/']) else { continue };
        let space = &iri[..=at];
        if out.iter().any(|(_, s)| s == space) {
            continue;
        }
        let wanted = if space.contains("Model-description") || space.contains("/61970-552/ModelDescription") {
            "md"
        } else if space.contains("/difference/") || space.contains("DifferenceModel") {
            "dm"
        } else if space.contains("CIM-schema-cim") || space.contains("/CIM100") {
            "cim"
        } else if space.contains("entsoe.eu/CIM/SchemaExtension") {
            "entsoe"
        } else if space.contains("europa.eu") || space.contains("/CIM/Extensions/") {
            "eu"
        } else if space.contains("ns/nc") {
            "nc"
        } else {
            ""
        };
        let name = if wanted.is_empty() || out.iter().any(|(p, _)| p == wanted) {
            others += 1;
            format!("ns{others}")
        } else {
            wanted.to_string()
        };
        out.push((name, space.to_string()));
    }
    out
}

/// `iri` written with a prefix where one fits, else in angle brackets.
pub fn compact(prefixes: &[(String, String)], iri: &str) -> String {
    for (name, space) in prefixes {
        if let Some(rest) = iri.strip_prefix(space.as_str()) {
            if !rest.is_empty() && rest.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-')) && !rest.ends_with('.') {
                return format!("{name}:{rest}");
            }
        }
    }
    format!("<{iri}>")
}

/// The model as the evaluator sees it. Cheap to make; one per query.
pub struct Model<'a> {
    store: &'a Store,
    /// Per symbol: the datatype its literals have, if the schema gives one.
    types: Vec<Option<NamedNode>>,
    syms: HashMap<&'a str, u32>,
    /// Per class symbol: the objects described as one.
    by_class: Vec<Vec<u32>>,
    /// Properties grouped by predicate, built when a pattern first needs it.
    by_pred: OnceLock<(Vec<u32>, Vec<u32>)>,
    /// Per predicate: its properties sorted by a hash of what they say, built
    /// when a pattern first asks for a value of that predicate. A join on a
    /// value asks once per row, and must not read every property each time.
    by_value: Vec<OnceLock<Vec<(u64, u32)>>>,
    /// Per file: the object that names its graph.
    graphs: Vec<u32>,
    /// Per graph: the descriptions in its files, built when a pattern first reads a whole graph.
    graph_frags: OnceLock<HashMap<u32, Vec<u32>>>,
}

/// A term as the evaluator carries it around.
#[derive(Clone)]
pub enum T<'a> {
    /// An object of the model.
    Res(u32),
    /// A class or property.
    Sym(u32),
    Type,
    /// The value of a property, read from the file when it is looked at.
    Lit(&'a Model<'a>, u32),
    /// An IRI a property points at that is nothing the store numbers: an enumeration value.
    Ext(&'a Model<'a>, u32),
    Iri(Arc<str>),
    Other(Term),
}

impl<'a> T<'a> {
    fn iri(&self) -> Option<Cow<'_, str>> {
        match self {
            T::Ext(m, pi) => Some(String::from_utf8_lossy(m.store.text(*pi as usize))),
            T::Iri(s) => Some(Cow::Borrowed(s)),
            _ => None,
        }
    }

    /// Value and datatype, for the terms that are literals without a language.
    fn literal(&self) -> Option<(Cow<'_, str>, &str)> {
        match self {
            T::Lit(m, pi) => Some(m.literal(*pi as usize)),
            T::Other(Term::Literal(l)) if l.language().is_none() => Some((Cow::Borrowed(l.value()), l.datatype().into_owned_str())),
            _ => None,
        }
    }
}

/// `NamedNodeRef::as_str` gives a borrow of the node, not of the literal; this keeps the literal's lifetime.
trait OwnedStr<'a> {
    fn into_owned_str(self) -> &'a str;
}
impl<'a> OwnedStr<'a> for oxrdf::NamedNodeRef<'a> {
    fn into_owned_str(self) -> &'a str {
        self.as_str()
    }
}

impl PartialEq for T<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (T::Res(a), T::Res(b)) | (T::Sym(a), T::Sym(b)) => a == b,
            (T::Type, T::Type) => true,
            (T::Lit(_, a), T::Lit(_, b)) if a == b => true,
            (T::Ext(_, a), T::Ext(_, b)) if a == b => true,
            (T::Other(a), T::Other(b)) => a == b,
            _ => match (self.iri(), other.iri()) {
                (Some(a), Some(b)) => a == b,
                (None, None) => match (self.literal(), other.literal()) {
                    (Some(a), Some(b)) => a == b,
                    _ => false,
                },
                _ => false,
            },
        }
    }
}
impl Eq for T<'_> {}

impl Hash for T<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            T::Res(r) => (0u8, r).hash(state),
            T::Sym(s) => (1u8, s).hash(state),
            T::Type => 2u8.hash(state),
            T::Ext(..) | T::Iri(_) => (3u8, self.iri().unwrap()).hash(state),
            _ => match self.literal() {
                Some((value, datatype)) => (4u8, value, datatype).hash(state),
                None => {
                    5u8.hash(state);
                    if let T::Other(t) = self {
                        t.hash(state)
                    }
                }
            },
        }
    }
}

impl<'a> Model<'a> {
    pub fn new(store: &'a Store, schema: Option<&Schema>) -> Model<'a> {
        let types = export::literal_types(store, schema).into_iter().map(|t| t.map(|t| NamedNode::new_unchecked(format!("{XSD}{t}")))).collect();
        let syms = store.syms.iter().enumerate().map(|(i, s)| (s.as_str(), i as u32)).collect();
        let mut by_class = vec![Vec::new(); store.syms.len()];
        for res in 0..store.resource_count() as u32 {
            let frags = store.fragments(res);
            for (i, &f) in frags.iter().enumerate() {
                let class = store.frags[f as usize].class;
                if !frags[..i].iter().any(|&g| store.frags[g as usize].class == class) {
                    by_class[class as usize].push(res);
                }
            }
        }
        let mut graphs = vec![NONE; store.graphs.len()];
        for (f, frag) in store.frags.iter().enumerate() {
            if graphs[frag.graph as usize] == NONE && matches!(cimlens::view::local(&store.syms[frag.class as usize]), "FullModel" | "DifferenceModel") {
                graphs[frag.graph as usize] = store.frag_res[f];
            }
        }
        Model { store, types, syms, by_class, by_pred: OnceLock::new(), by_value: (0..store.syms.len()).map(|_| OnceLock::new()).collect(), graphs, graph_frags: OnceLock::new() }
    }

    fn literal(&self, pi: usize) -> (Cow<'_, str>, &str) {
        let sym = (self.store.props[pi].pred & SYM_MASK) as usize;
        let value = self.store.value(pi);
        match &self.types[sym] {
            // Typed values are compared as numbers and dates; stray whitespace would make them invalid.
            Some(t) => (
                match value {
                    Cow::Borrowed(v) => Cow::Borrowed(v.trim()),
                    Cow::Owned(v) => Cow::Owned(v.trim().to_string()),
                },
                t.as_str(),
            ),
            None => (value, XSD_STRING),
        }
    }

    /// The one form an IRI has as a term, so that equal IRIs are equal terms.
    fn named(&self, iri: &str) -> T<'a> {
        if iri == RDF_TYPE {
            T::Type
        } else if let Some(&sym) = self.syms.get(iri) {
            T::Sym(sym)
        } else if let Some(res) = iri.strip_prefix(URN).and_then(|id| self.store.lookup(id.as_bytes())) {
            T::Res(res)
        } else {
            T::Iri(iri.into())
        }
    }

    fn object(&'a self, pi: usize) -> T<'a> {
        let p = &self.store.props[pi];
        if p.pred & REF == 0 {
            T::Lit(self, pi as u32)
        } else if p.pred & EXT != 0 {
            match std::str::from_utf8(self.store.text(pi)) {
                Ok(iri) if iri == RDF_TYPE => T::Type,
                Ok(iri) => self.syms.get(iri).map_or(T::Ext(self, pi as u32), |&s| T::Sym(s)),
                Err(_) => T::Ext(self, pi as u32),
            }
        } else if self.store.targets[pi] != NONE {
            T::Res(self.store.targets[pi])
        } else {
            T::Iri(format!("{URN}{}", String::from_utf8_lossy(self.store.bytes(p.off, p.len))).into())
        }
    }

    /// Every description the pattern's graph holds: of one file's graph, or of the whole model.
    fn frags_in(&'a self, graph_name: Option<Option<&T<'a>>>) -> Box<dyn Iterator<Item = u32> + 'a> {
        let Some(Some(T::Res(graph))) = graph_name else { return Box::new(0..self.store.frags.len() as u32) };
        let all = self.graph_frags.get_or_init(|| {
            let mut all: HashMap<u32, Vec<u32>> = HashMap::new();
            for (f, frag) in self.store.frags.iter().enumerate() {
                if self.graphs[frag.graph as usize] != NONE {
                    all.entry(self.graphs[frag.graph as usize]).or_default().push(f as u32);
                }
            }
            all
        });
        Box::new(all.get(graph).map(|f| f.as_slice()).unwrap_or_default().iter().copied())
    }

    /// The properties of `pred` that may say `text`: all those whose value or IRI hashes alike.
    fn saying(&'a self, pred: u32, text: &str) -> &'a [(u64, u32)] {
        let index = self.by_value[pred as usize].get_or_init(|| {
            let (start, list) = self.by_pred();
            let mut index: Vec<(u64, u32)> = list[start[pred as usize] as usize..start[pred as usize + 1] as usize]
                .iter()
                .filter_map(|&pi| {
                    let object = self.object(pi as usize);
                    let text = object.iri().or_else(|| object.literal().map(|l| l.0))?;
                    Some((text_hash(&text), pi))
                })
                .collect();
            index.sort_unstable();
            index
        });
        let hash = text_hash(text);
        let from = index.partition_point(|e| e.0 < hash);
        &index[from..from + index[from..].partition_point(|e| e.0 == hash)]
    }

    fn by_pred(&self) -> &(Vec<u32>, Vec<u32>) {
        self.by_pred.get_or_init(|| {
            let st = self.store;
            let mut start = vec![0u32; st.syms.len() + 1];
            for p in &st.props {
                start[(p.pred & SYM_MASK) as usize + 1] += 1;
            }
            for i in 1..start.len() {
                start[i] += start[i - 1];
            }
            let mut next = start.clone();
            let mut list = vec![0u32; st.props.len()];
            for (pi, p) in st.props.iter().enumerate() {
                let slot = &mut next[(p.pred & SYM_MASK) as usize];
                list[*slot as usize] = pi as u32;
                *slot += 1;
            }
            (start, list)
        })
    }

    /// Whether this is the first description of its object with its class: the one that states the type in the whole model.
    fn first_of_class(&self, frag: u32) -> bool {
        let st = self.store;
        let class = st.frags[frag as usize].class;
        st.fragments(st.frag_res[frag as usize]).iter().take_while(|&&g| g != frag).all(|&g| st.frags[g as usize].class != class)
    }
}

/// A statement as found: the description it stands in, and what it says.
struct Found<'a> {
    frag: u32,
    predicate: T<'a>,
    object: T<'a>,
}

type Quads<'a> = Box<dyn Iterator<Item = Result<InternalQuad<T<'a>>, Infallible>> + 'a>;

impl<'a> QueryableDataset<'a> for &'a Model<'a> {
    type InternalTerm = T<'a>;
    type Error = Infallible;

    #[allow(refining_impl_trait)]
    fn internal_quads_for_pattern(&self, subject: Option<&T<'a>>, predicate: Option<&T<'a>>, object: Option<&T<'a>>, graph_name: Option<Option<&T<'a>>>) -> Quads<'a> {
        let m: &'a Model<'a> = self;
        let st = m.store;
        let typed = move |frag: u32| Found { frag, predicate: T::Type, object: T::Sym(st.frags[frag as usize].class) };
        let stated = move |pi: usize, frag: u32| Found { frag, predicate: T::Sym(st.props[pi].pred & SYM_MASK), object: m.object(pi) };
        let all_of = move |frag: u32| std::iter::once(typed(frag)).chain(st.frag_props(frag).map(move |pi| stated(pi, frag)));

        let found: Box<dyn Iterator<Item = Found<'a>> + 'a> = match (subject, predicate, object) {
            (Some(T::Res(res)), _, _) => Box::new(st.fragments(*res).iter().flat_map(move |&f| all_of(f))),
            (Some(_), _, _) => return Box::new(std::iter::empty()),
            (None, _, Some(T::Res(target))) => {
                let target = *target;
                Box::new(st.incoming(target).iter().map(move |i| Found { frag: i.frag, predicate: T::Sym(i.pred & SYM_MASK), object: T::Res(target) }))
            }
            (None, Some(T::Type), Some(T::Sym(class))) => {
                let class = *class;
                Box::new(m.by_class[class as usize].iter().flat_map(move |&r| st.fragments(r).iter().copied().filter(move |&f| st.frags[f as usize].class == class).map(typed)))
            }
            (None, Some(T::Type), Some(_)) => return Box::new(std::iter::empty()),
            (None, Some(T::Type), None) => Box::new(m.frags_in(graph_name).map(typed)),
            (None, Some(T::Sym(pred)), Some(o)) if o.iri().is_some() || o.literal().is_some() => {
                let text = o.iri().or_else(|| o.literal().map(|l| l.0)).unwrap();
                Box::new(m.saying(*pred, &text).iter().map(move |&(_, pi)| stated(pi as usize, st.frag_of(pi as usize))))
            }
            (None, Some(T::Sym(pred)), _) => {
                let (start, list) = m.by_pred();
                let props = &list[start[*pred as usize] as usize..start[*pred as usize + 1] as usize];
                Box::new(props.iter().map(move |&pi| stated(pi as usize, st.frag_of(pi as usize))))
            }
            (None, Some(_), _) => return Box::new(std::iter::empty()),
            (None, None, _) => Box::new(m.frags_in(graph_name).flat_map(all_of)),
        };

        let predicate = predicate.cloned();
        let object = object.cloned();
        // `None` for the whole model, else the graph asked for (`None` in it: any graph).
        let graph: Option<Option<u32>> = match graph_name {
            Some(None) => None,
            None => Some(None),
            Some(Some(T::Res(g))) => Some(Some(*g)),
            Some(Some(_)) => return Box::new(std::iter::empty()),
        };
        Box::new(found.filter_map(move |q| {
            if predicate.as_ref().is_some_and(|p| *p != q.predicate) || object.as_ref().is_some_and(|o| *o != q.object) {
                return None;
            }
            let named = m.graphs[st.frags[q.frag as usize].graph as usize];
            let graph_name = match graph {
                // The whole model states a type once, however many files describe the object.
                None => {
                    if matches!(q.predicate, T::Type) && !m.first_of_class(q.frag) {
                        return None;
                    }
                    None
                }
                Some(wanted) => {
                    if named == NONE || wanted.is_some_and(|w| w != named) {
                        return None;
                    }
                    Some(T::Res(named))
                }
            };
            Some(Ok(InternalQuad { subject: T::Res(st.frag_res[q.frag as usize]), predicate: q.predicate, object: q.object, graph_name }))
        }))
    }

    fn internal_named_graphs(&self) -> impl Iterator<Item = Result<T<'a>, Infallible>> + use<'a> {
        let mut graphs: Vec<u32> = self.graphs.iter().copied().filter(|&g| g != NONE).collect();
        graphs.sort_unstable();
        graphs.dedup();
        graphs.into_iter().map(|g| Ok(T::Res(g)))
    }

    fn contains_internal_graph_name(&self, graph_name: &T<'a>) -> Result<bool, Infallible> {
        Ok(matches!(graph_name, T::Res(g) if self.graphs.contains(g)))
    }

    fn internalize_term(&self, term: Term) -> Result<T<'a>, Infallible> {
        Ok(match term {
            Term::NamedNode(n) => self.named(n.as_str()),
            other => T::Other(other),
        })
    }

    fn externalize_term(&self, term: T<'a>) -> Result<Term, Infallible> {
        Ok(match term {
            T::Res(res) => NamedNode::new_unchecked(object_iri(self.store, res)).into(),
            T::Sym(sym) => NamedNode::new_unchecked(self.store.syms[sym as usize].as_str()).into(),
            T::Type => NamedNode::new_unchecked(RDF_TYPE).into(),
            T::Lit(m, pi) => {
                let (value, _) = m.literal(pi as usize);
                match &m.types[(m.store.props[pi as usize].pred & SYM_MASK) as usize] {
                    Some(t) => Literal::new_typed_literal(value, t.clone()).into(),
                    None => Literal::new_simple_literal(value).into(),
                }
            }
            T::Ext(m, pi) => NamedNode::new_unchecked(String::from_utf8_lossy(m.store.text(pi as usize))).into(),
            T::Iri(iri) => NamedNode::new_unchecked(&*iri).into(),
            T::Other(term) => term,
        })
    }
}

fn text_hash(text: &str) -> u64 {
    cimlens::parse::id_hash(text.as_bytes())
}

fn object_iri(store: &Store, res: u32) -> String {
    format!("{URN}{}", String::from_utf8_lossy(store.id(res)))
}

/// One value of a result.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Empty,
    /// An object of the model.
    Res(u32),
    /// Any other IRI, written with a prefix where one fits.
    Iri(String),
    Lit(String),
}

/// What a query gave.
#[derive(Default)]
pub struct Answer {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    /// There were more rows than asked for.
    pub more: bool,
    pub micros: u64,
}

fn parser(prefixes: &[(String, String)]) -> SparqlParser {
    let mut parser = SparqlParser::new();
    for (name, space) in prefixes {
        if let Ok(p) = parser.clone().with_prefix(name, space) {
            parser = p;
        }
    }
    parser
}

/// A query that cannot be read: what is wrong, and where (line and column from 1) if the parser says.
#[derive(Serialize, Debug, PartialEq)]
pub struct Fault {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

fn fault(error: &dyn std::fmt::Display) -> Fault {
    let text = error.to_string();
    // "error at 3:14: expected ..."
    let place = text.strip_prefix("error at ").and_then(|rest| {
        let (at, message) = rest.split_once(": ")?;
        let (line, column) = at.split_once(':')?;
        Some((line.parse().ok()?, column.parse().ok()?, message.to_string()))
    });
    match place {
        Some((line, column, message)) => Fault { message, line, column },
        None => Fault { message: text, line: 0, column: 0 },
    }
}

/// What is wrong with a query as written, if anything. Does not run it.
pub fn check(store: &Store, text: &str) -> Option<Fault> {
    parser(&prefixes(store)).parse_query(text).err().map(|e| fault(&e))
}

/// Run a query and keep up to `limit` rows of what it gives.
pub fn run(store: &Store, schema: Option<&Schema>, text: &str, limit: usize, cancel: &CancellationToken) -> Result<Answer, String> {
    let clock = Instant::now();
    let prefixes = prefixes(store);
    let query = parser(&prefixes).parse_query(text).map_err(|e| match fault(&e) {
        Fault { message, line, column } if line > 0 => format!("Line {line}, column {column}: {message}"),
        f => f.message,
    })?;
    let model = Model::new(store, schema);
    let evaluator = QueryEvaluator::new().with_cancellation_token(cancel.clone());
    let failed = |e: QueryEvaluationError| match e {
        QueryEvaluationError::Cancelled => "Stopped".to_string(),
        e => e.to_string(),
    };
    let cell = |term: Option<&Term>| match term {
        None => Cell::Empty,
        Some(Term::NamedNode(n)) => match n.as_str().strip_prefix(URN).and_then(|id| store.lookup(id.as_bytes())) {
            Some(res) => Cell::Res(res),
            None => Cell::Iri(compact(&prefixes, n.as_str())),
        },
        Some(Term::Literal(l)) => Cell::Lit(l.value().to_string()),
        Some(other) => Cell::Lit(other.to_string()),
    };
    let mut answer = Answer::default();
    match evaluator.prepare(&query).execute(&model).map_err(failed)? {
        QueryResults::Boolean(yes) => {
            answer.columns = vec!["result".into()];
            answer.rows = vec![vec![Cell::Lit(if yes { "true" } else { "false" }.into())]];
        }
        QueryResults::Solutions(solutions) => {
            answer.columns = solutions.variables().iter().map(|v| v.as_str().to_string()).collect();
            for solution in solutions {
                let solution = solution.map_err(failed)?;
                if answer.rows.len() == limit {
                    answer.more = true;
                    break;
                }
                answer.rows.push(solution.values().iter().map(|t| cell(t.as_ref())).collect());
            }
        }
        QueryResults::Graph(triples) => {
            answer.columns = vec!["subject".into(), "predicate".into(), "object".into()];
            for triple in triples {
                let triple = triple.map_err(failed)?;
                if answer.rows.len() == limit {
                    answer.more = true;
                    break;
                }
                answer.rows.push(vec![cell(Some(&triple.subject.into())), cell(Some(&triple.predicate.into())), cell(Some(&triple.object))]);
            }
        }
    }
    answer.micros = clock.elapsed().as_micros() as u64;
    Ok(answer)
}

/// A class of the model, for writing queries.
#[derive(Serialize)]
pub struct VClass {
    /// With its prefix: "cim:Breaker".
    pub name: String,
    pub count: usize,
    pub doc: String,
    /// The properties its objects set, as indexes into `Vocabulary::props`.
    pub props: Vec<u32>,
}

#[derive(Serialize)]
pub struct VProp {
    pub name: String,
    pub doc: String,
    /// Points at an object or an enumeration value rather than holding a value.
    pub reference: bool,
    /// What it holds or points at, from the schema; may be empty.
    pub range: String,
}

/// The words of the model: what a query on it can name.
#[derive(Serialize)]
pub struct Vocabulary {
    pub prefixes: Vec<(String, String)>,
    pub classes: Vec<VClass>,
    pub props: Vec<VProp>,
    /// The references that say what an object lies in (a bay in its voltage level), by name.
    pub containment: Vec<String>,
}

pub fn vocabulary(store: &Store, schema: Option<&Schema>) -> Vocabulary {
    let prefixes = prefixes(store);
    let n = store.syms.len();
    let mut is_class = vec![false; n];
    let mut count = vec![0usize; n];
    let mut reference = vec![false; n];
    let mut used = vec![false; n];
    // Per class: which properties its objects set.
    let mut sets: Vec<Vec<bool>> = vec![Vec::new(); n];
    for res in 0..store.resource_count() as u32 {
        count[store.class(res) as usize] += 1;
        for &f in store.fragments(res) {
            let class = store.frags[f as usize].class as usize;
            is_class[class] = true;
            if sets[class].is_empty() {
                sets[class] = vec![false; n];
            }
            for pi in store.frag_props(f) {
                let p = store.props[pi].pred;
                let sym = (p & SYM_MASK) as usize;
                sets[class][sym] = true;
                used[sym] = true;
                reference[sym] |= p & REF != 0;
            }
        }
    }
    let mut index = vec![u32::MAX; n];
    let mut props = Vec::new();
    for sym in (0..n).filter(|&s| used[s]) {
        let known = schema.and_then(|sc| sc.prop(&store.syms[sym]).map(|p| (sc, &sc.props[p as usize])));
        index[sym] = props.len() as u32;
        props.push(VProp {
            name: compact(&prefixes, &store.syms[sym]),
            doc: known.map(|(_, p)| p.doc.clone()).unwrap_or_default(),
            reference: reference[sym],
            range: known.map(|(sc, p)| sc.type_of(p).0).unwrap_or_default(),
        });
    }
    let mut classes: Vec<VClass> = (0..n)
        .filter(|&c| is_class[c])
        .map(|c| VClass {
            name: compact(&prefixes, &store.syms[c]),
            count: count[c],
            doc: schema.and_then(|sc| sc.class(&store.syms[c]).map(|k| sc.classes[k as usize].doc.clone())).unwrap_or_default(),
            props: (0..n).filter(|&s| sets[c][s]).map(|s| index[s]).collect(),
        })
        .collect();
    classes.sort_by(|a, b| a.name.cmp(&b.name));
    let containment = (0..n).filter(|&s| used[s] && reference[s] && cimlens::view::CONTAINMENT.contains(&cimlens::view::local(&store.syms[s]))).map(|s| compact(&prefixes, &store.syms[s])).collect();
    Vocabulary { prefixes, classes, props, containment }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cimlens::input::Source;

    const MODEL: &str = r##"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
  <md:FullModel rdf:about="urn:uuid:m1"><md:Model.profile>http://entsoe.eu/CIM/EquipmentCore/3/1</md:Model.profile></md:FullModel>
  <cim:Substation rdf:ID="_s1"><cim:IdentifiedObject.name>North</cim:IdentifiedObject.name></cim:Substation>
  <cim:VoltageLevel rdf:ID="_v1"><cim:IdentifiedObject.name>North 380</cim:IdentifiedObject.name><cim:VoltageLevel.Substation rdf:resource="#_s1"/></cim:VoltageLevel>
  <cim:VoltageLevel rdf:ID="_v2"><cim:IdentifiedObject.name>North 110</cim:IdentifiedObject.name><cim:VoltageLevel.Substation rdf:resource="#_s1"/></cim:VoltageLevel>
  <cim:Terminal rdf:ID="_t1"><cim:Terminal.phases rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#PhaseCode.ABC"/></cim:Terminal>
</rdf:RDF>"##;
    const SSH: &str = r##"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
  <md:FullModel rdf:about="urn:uuid:m2"><md:Model.profile>http://entsoe.eu/CIM/SteadyStateHypothesis/1/1</md:Model.profile></md:FullModel>
  <cim:Terminal rdf:about="#_t1"><cim:ACDCTerminal.connected>true</cim:ACDCTerminal.connected></cim:Terminal>
</rdf:RDF>"##;

    fn store() -> Store {
        let sources = vec![
            Source { name: "eq.xml".into(), data: cimlens::input::Buf::Owned(MODEL.as_bytes().to_vec()) },
            Source { name: "ssh.xml".into(), data: cimlens::input::Buf::Owned(SSH.as_bytes().to_vec()) },
        ];
        cimlens::input::build(sources).unwrap().0
    }

    fn ask(store: &Store, query: &str) -> Answer {
        run(store, None, query, 100, &CancellationToken::new()).unwrap()
    }

    #[test]
    fn patterns_are_answered_from_the_store() {
        let st = store();
        let s1 = st.lookup(b"s1").unwrap();
        // By class, by reference in both directions, by value.
        let a = ask(&st, "SELECT ?v ?n WHERE { ?v a cim:VoltageLevel ; cim:VoltageLevel.Substation ?s ; cim:IdentifiedObject.name ?n . ?s cim:IdentifiedObject.name \"North\" } ORDER BY ?n");
        assert_eq!(a.columns, ["v", "n"]);
        assert_eq!(a.rows.iter().map(|r| r[1].clone()).collect::<Vec<_>>(), [Cell::Lit("North 110".into()), Cell::Lit("North 380".into())]);
        let a = ask(&st, "SELECT (COUNT(*) AS ?n) WHERE { ?v cim:VoltageLevel.Substation <urn:uuid:s1> }");
        assert_eq!(a.rows, [[Cell::Lit("2".into())]]);
        let a = ask(&st, "SELECT ?s WHERE { <urn:uuid:v1> cim:VoltageLevel.Substation ?s }");
        assert_eq!(a.rows, [[Cell::Res(s1)]]);
        // An object two files describe has its type once, and an enumeration value compares as an IRI.
        let a = ask(&st, "SELECT ?t WHERE { ?t a cim:Terminal ; cim:Terminal.phases cim:PhaseCode.ABC }");
        assert_eq!(a.rows.len(), 1);
        // Values of different properties join as equal terms.
        let a = ask(&st, "ASK { ?a cim:IdentifiedObject.name ?n . FILTER(STRSTARTS(?n, \"North \")) }");
        assert_eq!(a.rows, [[Cell::Lit("true".into())]]);
    }

    /// The shapes the query builder of the app writes.
    #[test]
    fn built_queries_are_answered() {
        let st = store();
        let objects = |query: &str| ask(&st, query).rows.iter().map(|r| r[0].clone()).collect::<Vec<_>>();
        let res = |id: &[u8]| Cell::Res(st.lookup(id).unwrap());
        // Words in the name or id, a part of the class name, a text in any value.
        let found = objects(
            r##"SELECT ?object ?class WHERE {
              ?object a ?class .
              OPTIONAL { ?object cim:IdentifiedObject.name ?name }
              FILTER(CONTAINS(LCASE(CONCAT(COALESCE(?name, ""), " ", STR(?object))), "north"))
              FILTER(CONTAINS(LCASE(STRAFTER(STR(?class), "#")), "level"))
              FILTER EXISTS { ?object ?attribute ?value . FILTER(CONTAINS(LCASE(STR(?value)), "s1")) }
            } ORDER BY LCASE(?name)"##,
        );
        assert_eq!(found, [res(b"v2"), res(b"v1")]);
        assert_eq!(objects(r#"SELECT ?object WHERE { ?object a ?class . FILTER(CONTAINS(LCASE(CONCAT("", " ", STR(?object))), "t1")) }"#), [res(b"t1")]);
        // What lies in a container, with a reference as a column.
        let a = ask(&st, "SELECT ?object ?substation WHERE { ?object a cim:VoltageLevel . ?object (cim:VoltageLevel.Substation|cim:Bay.VoltageLevel)+ <urn:uuid:s1> . OPTIONAL { ?object cim:VoltageLevel.Substation ?substation } } LIMIT 10");
        assert_eq!(a.rows.len(), 2);
        assert_eq!(a.rows[0][1], res(b"s1"));
        // A reference by the name of what it points at, a value as a number, an attribute that is not set.
        let found = objects(
            r#"SELECT ?object WHERE {
              ?object a cim:VoltageLevel .
              ?object cim:VoltageLevel.Substation ?substation .
              OPTIONAL { ?substation cim:IdentifiedObject.name ?substationName }
              FILTER((LCASE(COALESCE(?substationName, STR(?substation))) = "north" || STRENDS(LCASE(STR(?substation)), ".north")))
              ?object cim:IdentifiedObject.name ?name .
              FILTER(xsd:double(STRAFTER(?name, " ")) > 200)
              FILTER NOT EXISTS { ?object cim:Terminal.phases ?none }
            }"#,
        );
        assert_eq!(found, [res(b"v1")]);
        // An enumeration value by its own name, a value another file sets.
        let found = objects(
            r#"SELECT ?object WHERE {
              ?object a cim:Terminal .
              ?object cim:Terminal.phases ?phases .
              OPTIONAL { ?phases cim:IdentifiedObject.name ?phasesName }
              FILTER((LCASE(COALESCE(?phasesName, STR(?phases))) = "abc" || STRENDS(LCASE(STR(?phases)), ".abc")))
              ?object cim:ACDCTerminal.connected ?connected .
              FILTER(LCASE(STR(?connected)) = "true")
            }"#,
        );
        assert_eq!(found, [res(b"t1")]);
    }

    #[test]
    fn a_file_is_a_graph_named_by_its_header() {
        let st = store();
        let a = ask(&st, "SELECT ?profile WHERE { GRAPH ?g { ?t cim:ACDCTerminal.connected ?c } ?g md:Model.profile ?profile }");
        assert_eq!(a.rows, [[Cell::Lit("http://entsoe.eu/CIM/SteadyStateHypothesis/1/1".into())]]);
        let a = ask(&st, "SELECT (COUNT(*) AS ?n) WHERE { GRAPH ?g { <urn:uuid:t1> a cim:Terminal } }");
        assert_eq!(a.rows, [[Cell::Lit("2".into())]]);
    }

    #[test]
    fn text_is_found_in_any_value() {
        let st = store();
        assert_eq!(st.search_values("phasecode.abc"), [st.lookup(b"t1").unwrap()]);
        assert_eq!(st.search_values("north").len(), 3);
        // A reference says the id it names: what points at an object is found by that id.
        assert_eq!(st.search_values("s1").len(), 2);
        // The list filter looks there for text in double quotes, closed or still being typed.
        let mut session = cimlens::view::Session::new(st);
        let found = |s: &mut cimlens::view::Session, q: &str| s.search(cimlens::view::ViewId::Search, q, None, None, None).total;
        assert_eq!(found(&mut session, "\"phasecode.abc\""), 1);
        assert_eq!(found(&mut session, "\"phas"), 1);
        assert_eq!(found(&mut session, "“phasecode.abc”"), 1);
        assert_eq!(found(&mut session, "phasecode"), 0);
        assert_eq!(found(&mut session, "110 \"s1\""), 1);
    }

    #[test]
    fn a_broken_query_says_where() {
        let st = store();
        let f = check(&st, "SELECT ?x WHERE {\n ?x a cim:Breaker\n").unwrap();
        assert!(f.line >= 2, "{f:?}");
        assert!(check(&st, "SELECT * { ?s ?p ?o }").is_none());
    }
}
