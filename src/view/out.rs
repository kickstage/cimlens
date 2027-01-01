//! What a view answers with: rows, objects, definitions and problems as the UI takes them.

use serde::Serialize;

#[derive(Serialize)]
pub struct RowOut {
    pub depth: u8,
    pub label: String,
    /// Class name for objects, empty for class rows.
    pub tag: String,
    pub kids: u32,
    pub open: bool,
    pub res: Option<u32>,
    /// Containers above the object, outermost first; only filled for result lists.
    pub path: String,
    /// IRI of the schema definition a schema row stands for.
    pub def: Option<String>,
    /// "error" or "warning" on rows of the problems list.
    pub level: Option<&'static str>,
    /// Where the row's class stands with the schema, when that is worth saying: "unknown" for
    /// one the schema does not have, "own" for one a project of the user defines.
    pub mark: Option<&'static str>,
}

/// One result of a rule run, in terms the session can match to the model.
#[derive(Clone, Debug, Default)]
pub struct RuleResult {
    /// Rule file and constraint the result comes from.
    pub set: String,
    pub rule: String,
    pub title: String,
    pub doc: String,
    pub level: &'static str,
    /// IRI of the object (`urn:uuid:<id>`) or of whatever else the rule looked at.
    pub focus: String,
    /// Attribute the constraint is about, when it is a single one.
    pub path: String,
    pub message: String,
    /// Profile the rule file belongs to; 0 when it looks at the whole model.
    pub scope: u16,
}

#[derive(Serialize)]
pub struct RuleOut {
    pub id: String,
    pub title: String,
    pub level: &'static str,
    pub doc: String,
    pub count: usize,
}

#[derive(Serialize)]
pub struct ValidationOut {
    pub errors: usize,
    pub warnings: usize,
    pub infos: usize,
    /// Findings that come from rule sets rather than the schema.
    pub from_rules: usize,
    pub micros: u128,
    /// False when the model's namespace matched no bundled schema; then only references are checked.
    pub schema: bool,
    /// Rules with at least one finding.
    pub rules: Vec<RuleOut>,
}

/// A finding as shown with the object it concerns.
#[derive(Serialize)]
pub struct ProblemOut {
    pub level: &'static str,
    pub title: String,
    pub doc: String,
    /// Attribute or class the finding is about.
    pub subject: String,
    pub iri: String,
    pub message: String,
}

#[derive(Serialize)]
pub struct RowsOut {
    pub total: usize,
    pub rows: Vec<RowOut>,
}

#[derive(Serialize)]
pub struct PropOut {
    pub name: String,
    pub iri: String,
    /// "literal", "ref", "enum" or "dangling".
    pub kind: &'static str,
    pub value: String,
    pub target: Option<u32>,
    pub tag: String,
    /// From the schema; empty when the attribute is not part of the standard.
    pub dtype: String,
    pub unit: String,
    pub mult: String,
    pub doc: String,
    pub known: bool,
    /// Set on an `IdentifiedObject.mRID` whose value is not the object's `rdf:ID`.
    pub mismatch: bool,
    /// Index of the property in the store, to address edits.
    pub prop: u32,
    pub editable: bool,
    /// What an edit works on: the text of a literal, the IRI of an enumeration value.
    pub raw: String,
    /// The file's value where it was edited, in the form of `value`.
    pub was: Option<String>,
    /// Where it takes one of a few values only: each by name and by what an edit sets.
    pub choices: Vec<(String, String)>,
}

/// An attribute the standard defines for the object's class that the files do not set.
#[derive(Serialize)]
pub struct MissingOut {
    pub name: String,
    pub iri: String,
    /// What the schema says the attribute is.
    pub doc: String,
    pub dtype: String,
    pub unit: String,
    pub mult: String,
    pub required: bool,
    pub assoc: bool,
    pub profiles: Vec<String>,
    /// What it takes when it is set: "literal", "enum" (one of `choices`) or "ref" (an object).
    pub kind: &'static str,
    /// The values to choose from, as name and IRI: an enumeration's, or true and false.
    pub choices: Vec<(String, String)>,
}

#[derive(Serialize)]
pub struct FragOut {
    pub file: String,
    pub profiles: Vec<String>,
    pub class: String,
    pub props: Vec<PropOut>,
}

#[derive(Serialize)]
pub struct RefOut {
    pub res: u32,
    pub label: String,
    pub tag: String,
}

#[derive(Serialize)]
pub struct IncomingOut {
    pub name: String,
    pub total: usize,
    pub items: Vec<RefOut>,
}

#[derive(Serialize)]
pub struct ObjectOut {
    pub res: u32,
    pub id: String,
    pub label: String,
    pub class: String,
    pub class_iri: String,
    /// Number of objects directly contained in this one.
    pub contains: usize,
    /// Containers above this object, outermost first.
    pub path: Vec<RefOut>,
    pub fragments: Vec<FragOut>,
    pub incoming: Vec<IncomingOut>,
    pub class_doc: String,
    /// False when a schema is loaded and does not have the object's class.
    pub class_known: bool,
    pub missing: Vec<MissingOut>,
    /// `IdentifiedObject.mRID` when no file writes it: the `rdf:ID` stands in
    /// for it, so it is shown with that value instead of among `missing`.
    pub implied_mrid: Option<MissingOut>,
    /// Validation findings on this object; empty until the model was validated.
    pub problems: Vec<ProblemOut>,
}

#[derive(Serialize, Default)]
pub struct DefRef {
    pub iri: String,
    pub name: String,
    pub doc: String,
    /// For classes in a line of inheritance: not to be instantiated.
    #[serde(rename = "abstract")]
    pub abstract_: bool,
    /// Objects of the loaded model that are of it or of a subclass.
    pub count: usize,
    /// How many classes inherit from it directly.
    pub subs: usize,
}

#[derive(Serialize)]
pub struct MemberOut {
    pub iri: String,
    pub name: String,
    pub owner: String,
    pub dtype: String,
    pub unit: String,
    pub mult: String,
    pub assoc: bool,
    pub profiles: Vec<String>,
    pub doc: String,
    /// Objects of the class on show that set it.
    pub set: usize,
}

/// A class next to a line of inheritance: one an association of the class on show, or of a
/// class it inherits from, leads to.
#[derive(Serialize)]
pub struct RelatedOut {
    pub class: DefRef,
    /// IRI of the class in the line of inheritance that the association is declared on.
    pub at: String,
    /// IRI and role name of the association as that class has it.
    pub iri: String,
    pub role: String,
    /// How many of `class` one object of `at` has, and the other way round.
    pub mult: String,
    pub back: String,
    /// Whether `at` is the side written to files: it carries the reference to `class`.
    pub out: bool,
}

/// Findings of one rule about one class or attribute.
#[derive(Serialize)]
pub struct AboutOut {
    pub level: &'static str,
    pub title: String,
    pub subject: String,
    pub iri: String,
    pub count: usize,
}

/// A class, attribute, association or enumeration value as the standard defines it.
#[derive(Serialize, Default)]
pub struct DefOut {
    /// "class", "attribute", "association" or "value".
    pub kind: &'static str,
    pub iri: String,
    pub name: String,
    pub doc: String,
    pub version: String,
    pub profiles: Vec<String>,
    pub package: String,
    pub stereotypes: Vec<String>,
    /// Classes: "class", "abstract class", "enumeration", "datatype" ...
    pub class_kind: &'static str,
    /// Superclasses, nearest first.
    pub parents: Vec<DefRef>,
    pub subclasses: Vec<DefRef>,
    /// Classes its own and inherited associations lead to, nearest class of the line first.
    pub related: Vec<RelatedOut>,
    /// Own and inherited attributes and associations, own first.
    pub members: Vec<MemberOut>,
    pub values: Vec<DefRef>,
    pub unit: String,
    pub primitive: String,
    /// Objects of exactly this class in the loaded model.
    pub instances: usize,
    /// Objects of this class or one of its subclasses.
    pub population: usize,
    pub domain: Option<DefRef>,
    pub dtype: Option<DefRef>,
    pub range: Option<DefRef>,
    pub mult: String,
    pub inverse: String,
    pub fixed: String,
    /// Associations: whether this side is the one written to files.
    pub used: bool,
}

#[derive(Serialize)]
pub struct ProfileOut {
    pub name: String,
    pub bit: u16,
    pub files: usize,
}

#[derive(Serialize)]
pub struct ClassOut {
    pub name: String,
    pub count: usize,
}

#[derive(Serialize)]
pub struct SearchOut {
    pub total: usize,
    pub micros: u64,
}

#[derive(Serialize)]
pub struct Summary {
    pub files: usize,
    pub bytes: usize,
    pub resources: usize,
    pub properties: usize,
    pub classes: usize,
    pub dangling: usize,
    pub hierarchy_roots: usize,
    /// CGMES version of the schema in use, if the model's namespace matched one.
    pub schema: Option<String>,
    /// Ids of the standards packages the schema was built from.
    pub schema_packages: Vec<String>,
    /// Profiles the loaded files belong to.
    pub profiles: Vec<ProfileOut>,
}
