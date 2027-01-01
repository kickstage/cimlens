//! The tools that need nothing but the model: its data, its problems, the schema it is read against.
//! Objects go in and out by their identifiers, never by the numbers the store gives them.

use crate::{input, Scope, Scopes, Tool};
use cimlens::plugin::Model;
use cimlens::view::{local, Session};
use cimlens_query::Cell;
use serde::Serialize;
use serde_json::{json, Map, Value};
use spareval::CancellationToken;
use std::collections::HashMap;
use std::time::Duration;

/// How long a query may take before it is ended: the window waits for as long.
const QUERY_SECONDS: u64 = 30;

/// A text argument, where it is given and not empty.
pub fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)?.as_str().map(str::trim).filter(|s| !s.is_empty())
}

pub fn need<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    text(args, key).ok_or_else(|| format!("{key} is needed"))
}

/// A number argument, `usual` where it is not given, `most` at most.
pub fn count(args: &Value, key: &str, usual: usize, most: usize) -> usize {
    args.get(key).and_then(Value::as_u64).map_or(usual, |n| n as usize).min(most)
}

pub fn flag(args: &Value, key: &str) -> Option<bool> {
    args.get(key)?.as_bool()
}

pub fn strings(args: &Value, key: &str) -> Vec<String> {
    args.get(key).and_then(Value::as_array).map(|list| list.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// What is said, without what says nothing: empty text and lists, and switches that are off.
pub fn lean(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, lean(v)))
                .filter(|(_, v)| !matches!(v, Value::Null | Value::Bool(false)) && v.as_str() != Some("") && v.as_array().is_none_or(|a| !a.is_empty()))
                .collect::<Map<String, Value>>(),
        ),
        Value::Array(list) => Value::Array(list.into_iter().map(lean).collect()),
        other => other,
    }
}

/// Something the application answers its own windows with, as a client gets it.
pub fn told(out: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(out).map(lean).map_err(|e| e.to_string())
}

pub fn id_of(s: &Session, res: u32) -> String {
    String::from_utf8_lossy(s.store.id(res)).into_owned()
}

/// The object a client names: by its mRID, however it is written.
pub fn res_of(s: &Session, id: &str) -> Result<u32, String> {
    let given = id.trim().trim_start_matches('#');
    let bare = given.strip_prefix("urn:uuid:").or(given.strip_prefix('_')).unwrap_or(given);
    [given, bare].iter().find_map(|id| s.store.lookup(id.as_bytes())).ok_or_else(|| format!("There is no object {id} in the model. search_objects finds objects by name."))
}

/// An object in a few words.
pub fn brief(s: &Session, res: u32) -> Value {
    json!({ "id": id_of(s, res), "name": s.label(res), "class": local(&s.store.syms[s.store.class(res) as usize]) })
}

pub fn list() -> Vec<Tool> {
    vec![
        Tool::reads("model_summary", "Model summary", "The window in front: the schema its model is read against and, as far as the user shares it, the model in numbers: its profiles, the classes with how many objects each has, how many problems validation finds, whether it has changes that are not saved, and its files. Says what the user keeps to themselves. Start here.", input(&[], &[])).under(&[Scope::Standards]),
        Tool::reads(
            "search_objects",
            "Search objects",
            "Find objects by a part of their name, description or mRID. Returns id, name and class of each.",
            input(&[("query", "string", "Text the name, description or mRID has in it"), ("class", "string", "Only objects of this class, by its name: ACLineSegment"), ("limit", "integer", "How many at most; 25 unless said, 200 at most")], &["query"]),
        ),
        Tool::reads(
            "list_objects",
            "List objects of a class",
            "The objects of one class as a table: for each its id and the values of the attributes asked for. Good for looking over a class; for conditions across classes use query.",
            input(
                &[
                    ("class", "string", "The class, by its name: PowerTransformer. Subclasses are not included."),
                    ("attributes", "strings", "Attributes to show, by name: IdentifiedObject.name, ConductingEquipment.BaseVoltage. Only the name unless said."),
                    ("offset", "integer", "How many objects to skip"),
                    ("limit", "integer", "How many at most; 50 unless said, 500 at most"),
                ],
                &["class"],
            ),
        ),
        Tool::reads(
            "get_object",
            "Get an object",
            "Everything about one object: its class, where it lies, its attributes as each file states them (with units, and for references the id of the object pointed at), what refers to it, the attributes the standard has for it that are not set, and the problems validation finds on it.",
            input(&[("id", "string", "The object's mRID")], &["id"]),
        ),
        Tool::reads(
            "query",
            "Query with SPARQL",
            "Answer a SPARQL SELECT or ASK query from the model. Classes and attributes are IRIs of the CIM namespace, for which the prefix cim: is set, as are rdf: and the others model_summary lists: `?x a cim:ACLineSegment ; cim:IdentifiedObject.name ?name ; cim:ConductingEquipment.BaseVoltage ?bv`. References point at objects, so they can be followed. Cells that are objects come back as their mRIDs, for get_object. Ended after 30 seconds.",
            input(&[("sparql", "string", "The query"), ("limit", "integer", "Rows at most; 200 unless said, 5000 at most")], &["sparql"]),
        ),
        Tool::reads(
            "list_problems",
            "List problems",
            "What validation finds in the model: the checks against the schema, and the findings of rule sets that were run (run_rules). Gives the numbers by level and by rule, and the findings themselves a page at a time, each with its object and what is wrong.",
            input(
                &[
                    ("level", "string", "Only this level: error, warning or info"),
                    ("rule", "string", "Only rules whose title has this text in it"),
                    ("object", "string", "Only the findings on this object, by its mRID"),
                    ("offset", "integer", "How many findings to skip"),
                    ("limit", "integer", "How many at most; 50 unless said, 500 at most"),
                ],
                &[],
            ),
        ),
        Tool::reads(
            "describe_schema",
            "Describe a class or attribute",
            "What the schema says about a class, an attribute, an association or an enumeration: documentation, the line of inheritance, own and inherited attributes with types, units and multiplicities, the values of an enumeration, and how many objects of the model use it. The schema is the standard the model is read against together with the profiles of the studio that are switched on.",
            input(&[("name", "string", "The name as the standard writes it (ACLineSegment, ACLineSegment.r) or the IRI")], &["name"]),
        )
        .under(&[Scope::Standards]),
        Tool::reads(
            "search_schema",
            "Search the schema",
            "Classes, attributes and associations of the schema whose name has some text in it, with the first words of what the standard says about each.",
            input(&[("query", "string", "Text the name has in it"), ("limit", "integer", "How many at most; 40 unless said, 200 at most")], &["query"]),
        )
        .under(&[Scope::Standards]),
        Tool::reads("list_changes", "List changes", "What was changed in the model since it was loaded and is not saved: values set, with what the file says, and objects added, deleted or given other references.", input(&[], &[])),
    ]
}

/// Run one of the tools above on the model; `None` for a name that is not one of them.
/// Run one of these tools on a model, for a client that was granted `granted`.
pub fn call(s: &mut Session, name: &str, args: &Value, granted: Scopes) -> Option<Result<Value, String>> {
    Some(match name {
        "model_summary" => summary(s, granted),
        "search_objects" => search(s, args),
        "list_objects" => objects(s, args),
        "get_object" => object(s, args),
        "query" => query(s, args),
        "list_problems" => problems(s, args),
        "describe_schema" => describe(s, args),
        "search_schema" => search_schema(s, args),
        "list_changes" => changes(s),
        _ => return None,
    })
}

/// What the user lets clients do beyond reading the standards, and what they keep to themselves.
fn sharing(granted: Scopes) -> Value {
    let kept: Vec<&str> = [Scope::Outline, Scope::Read, Scope::Change, Scope::Run].into_iter().filter(|s| !granted.has(*s)).map(Scope::label).collect();
    json!({ "allowed": granted.list().into_iter().map(Scope::label).collect::<Vec<_>>(), "kept_from_you": kept })
}

fn summary(s: &mut Session, granted: Scopes) -> Result<Value, String> {
    let full = told(s.summary())?;
    let schema = json!({ "schema": full["schema"], "schema_packages": full["schema_packages"] });
    let with = |mut out: Value, more: Value| {
        if let (Some(out), Value::Object(more)) = (out.as_object_mut(), more) {
            out.extend(more);
        }
        out
    };
    if !s.has_model() {
        return Ok(with(
            schema,
            json!({ "model": false, "sharing": sharing(granted), "note": "The window in front has no model open. The schema can still be read (describe_schema, search_schema) and the studio worked in." }),
        ));
    }
    if !granted.has(Scope::Outline) {
        return Ok(with(
            schema,
            json!({ "model": true, "sharing": sharing(granted), "note": "A model is open, and the user keeps it to themselves: nothing of it is shown here. The schema can be read (describe_schema, search_schema)." }),
        ));
    }
    let validation = s.validate();
    let mut classes = Model::classes(s);
    classes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut out = with(
        full,
        json!({
            "model": true,
            "sharing": sharing(granted),
            "classes": classes.iter().map(|(iri, n)| json!({ "class": local(iri), "objects": n })).collect::<Vec<_>>(),
            "problems": { "errors": validation.errors, "warnings": validation.warnings, "infos": validation.infos, "from_rule_sets": validation.from_rules },
            "changes": s.store.edit_state(),
            "prefixes": cimlens_query::prefixes(&s.store).into_iter().map(|(prefix, space)| format!("{prefix}: <{space}>")).collect::<Vec<_>>(),
        }),
    );
    // File names say whose model it is and of when: they are data.
    if granted.has(Scope::Read) {
        out["files"] = json!(Model::files(s));
    }
    Ok(out)
}

fn search(s: &mut Session, args: &Value) -> Result<Value, String> {
    let (query, class, limit) = (need(args, "query")?, text(args, "class"), count(args, "limit", 25, 200));
    // With a class asked for, more are looked at than are wanted: the search does not know classes.
    let found = Model::search(s, query, if class.is_some() { 20_000 } else { limit });
    let objects: Vec<Value> = found.iter().filter(|o| class.is_none_or(|c| local(&o.class) == c)).take(limit).map(|o| json!({ "id": o.id, "name": o.name, "class": local(&o.class) })).collect();
    Ok(json!({ "objects": objects }))
}

fn objects(s: &mut Session, args: &Value) -> Result<Value, String> {
    let class = need(args, "class")?;
    let (offset, limit) = (count(args, "offset", 0, usize::MAX), count(args, "limit", 50, 500));
    let mut attributes = strings(args, "attributes");
    if attributes.is_empty() {
        attributes.push("IdentifiedObject.name".into());
    }
    let wanted: Vec<&str> = attributes.iter().map(String::as_str).collect();
    let rows = Model::scan(s, Some(class), &wanted);
    if rows.is_empty() {
        return Err(format!("The model has no objects of a class {class}. model_summary lists the classes it has."));
    }
    let objects: Vec<Value> = rows
        .iter()
        .skip(offset)
        .take(limit)
        .map(|row| {
            let values: Map<String, Value> = wanted.iter().zip(&row.values).filter_map(|(name, value)| value.as_ref().map(|v| (name.to_string(), json!(v)))).collect();
            json!({ "id": row.id, "values": values })
        })
        .collect();
    Ok(json!({ "class": class, "total": rows.len(), "offset": offset, "objects": objects }))
}

fn object(s: &mut Session, args: &Value) -> Result<Value, String> {
    let res = res_of(s, need(args, "id")?)?;
    s.validate();
    let o = s.object(res).ok_or("The object is gone")?;
    let files: Vec<Value> = o
        .fragments
        .iter()
        .map(|f| {
            let attributes: Vec<Value> = f
                .props
                .iter()
                .map(|p| {
                    json!({
                        "name": p.name,
                        "value": p.value,
                        "kind": match p.kind { "ref" => "reference", "dangling" => "reference to an object that is not in the model", "enum" => "enumeration value", kind => kind },
                        "target": p.target.map(|t| id_of(s, t)),
                        "unit": p.unit,
                        "file_says": p.was,
                        "not_in_schema": !p.known,
                    })
                })
                .collect();
            json!({ "file": f.file, "profiles": f.profiles, "attributes": attributes })
        })
        .collect();
    let referenced_by: Vec<Value> = o.incoming.iter().map(|i| json!({ "as": i.name, "total": i.total, "objects": i.items.iter().take(25).map(|r| brief(s, r.res)).collect::<Vec<_>>() })).collect();
    let (required, optional): (Vec<_>, Vec<_>) = o.missing.iter().partition(|m| m.required);
    let names = |list: Vec<&cimlens::view::MissingOut>| list.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    Ok(lean(json!({
        "id": o.id,
        "name": o.label,
        "class": o.class,
        "class_not_in_schema": !o.class_known,
        "lies_in": o.path.iter().map(|r| brief(s, r.res)).collect::<Vec<_>>(),
        "contains": o.contains,
        "files": files,
        "referenced_by": referenced_by,
        "not_set": { "required": names(required), "optional": names(optional) },
        "problems": o.problems.iter().map(|p| json!({ "level": p.level, "rule": p.title, "about": p.subject, "message": p.message })).collect::<Vec<_>>(),
    })))
}

fn query(s: &mut Session, args: &Value) -> Result<Value, String> {
    let (text, limit) = (need(args, "sparql")?, count(args, "limit", 200, 5000));
    let token = CancellationToken::new();
    // Someone ends the query when it takes too long, and goes when it is done before.
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let answer = std::thread::scope(|scope| {
        let watch = token.clone();
        scope.spawn(move || {
            if wait.recv_timeout(Duration::from_secs(QUERY_SECONDS)).is_err() {
                watch.cancel();
            }
        });
        let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cimlens_query::run(&s.store, s.schema.as_ref(), text, limit, &token)));
        let _ = done.send(());
        answer
    });
    let answer = answer.map_err(|_| "The query could not be run".to_string())??;
    let rows: Vec<Value> = answer
        .rows
        .iter()
        .map(|row| {
            Value::Array(
                row.iter()
                    .map(|cell| match cell {
                        Cell::Empty => Value::Null,
                        Cell::Res(res) => json!(id_of(s, *res)),
                        Cell::Iri(v) | Cell::Lit(v) => json!(v),
                    })
                    .collect(),
            )
        })
        .collect();
    Ok(json!({ "columns": answer.columns, "rows": rows, "more_than_limit": answer.more }))
}

fn problems(s: &mut Session, args: &Value) -> Result<Value, String> {
    let (offset, limit) = (count(args, "offset", 0, usize::MAX), count(args, "limit", 50, 500));
    let (level, rule) = (text(args, "level"), text(args, "rule").map(str::to_lowercase));
    let only = text(args, "object").map(|id| res_of(s, id)).transpose()?;
    let validation = s.validate();
    let found = s.problems().ok_or("The model could not be validated")?;
    let objects = s.store.resource_count() as u32;
    let wanted: Vec<&cimlens::validate::Finding> = found
        .findings
        .iter()
        .filter(|f| {
            let info = found.info(f);
            level.is_none_or(|l| info.level == l) && rule.as_ref().is_none_or(|r| info.title.to_lowercase().contains(r)) && only.is_none_or(|res| f.res == res)
        })
        .collect();
    // What is wrong with an object is said where the object is described: each object is looked at once,
    // and its findings of one rule are taken in the order they come in.
    let mut seen: HashMap<u32, Vec<(String, String, bool)>> = HashMap::new();
    let page: Vec<Value> = wanted
        .iter()
        .skip(offset)
        .take(limit)
        .map(|f| {
            let info = found.info(f);
            if f.res >= objects {
                let note = found.notes.get(f.extra as usize);
                return lean(json!({ "level": info.level, "rule": info.title, "about": note.map(|n| n.focus.clone()), "message": note.map(|n| n.message.clone()) }));
            }
            let said = seen.entry(f.res).or_insert_with(|| s.object(f.res).map(|o| o.problems.into_iter().map(|p| (p.title, p.message, false)).collect()).unwrap_or_default());
            let message = said.iter_mut().find(|(title, _, taken)| !taken && title == info.title).map(|entry| {
                entry.2 = true;
                entry.1.clone()
            });
            lean(json!({ "level": info.level, "rule": info.title, "object": brief(s, f.res), "message": message }))
        })
        .collect();
    Ok(json!({
        "errors": validation.errors,
        "warnings": validation.warnings,
        "infos": validation.infos,
        "checked_against_schema": validation.schema,
        "rules": validation.rules.iter().map(|r| json!({ "rule": r.title, "level": r.level, "findings": r.count })).collect::<Vec<_>>(),
        "matching": wanted.len(),
        "offset": offset,
        "problems": page,
    }))
}

/// The IRI of what a client names in the schema: an IRI as it is, a name as the standard writes it.
fn schema_iri(s: &Session, name: &str) -> Result<String, String> {
    let sc = s.schema.as_ref().ok_or("The model is read without a schema: its namespace matched none of the standards (Settings → Standards).")?;
    if name.contains("://") || name.starts_with("urn:") {
        return Ok(name.to_string());
    }
    let name = name.rsplit(':').next().unwrap_or(name);
    let class = sc.classes.iter().find(|c| c.name == name).map(|c| c.iri.clone());
    let attribute = || sc.props.iter().find(|p| p.name == name).or_else(|| sc.props.iter().find(|p| p.name.rsplit('.').next() == Some(name))).map(|p| p.iri.clone());
    class.or_else(attribute).ok_or_else(|| format!("The schema has no class or attribute {name}. search_schema finds them by a part of the name."))
}

fn describe(s: &mut Session, args: &Value) -> Result<Value, String> {
    let iri = schema_iri(s, need(args, "name")?)?;
    told(s.define(&iri).ok_or_else(|| format!("The schema has nothing at {iri}"))?)
}

fn search_schema(s: &mut Session, args: &Value) -> Result<Value, String> {
    let (query, limit) = (need(args, "query")?.to_lowercase(), count(args, "limit", 40, 200));
    let sc = s.schema.as_ref().ok_or("The model is read without a schema: its namespace matched none of the standards (Settings → Standards).")?;
    let short = |doc: &str| doc.chars().take(160).collect::<String>();
    let classes = sc.classes.iter().filter(|c| c.name.to_lowercase().contains(&query)).map(|c| json!({ "kind": c.kind.label(), "name": c.name, "says": short(&c.doc) }));
    let attributes = sc
        .props
        .iter()
        .filter(|p| p.name.to_lowercase().contains(&query))
        .map(|p| json!({ "kind": if p.range.is_some() { "association" } else { "attribute" }, "name": p.name, "says": short(&p.doc) }));
    let all: Vec<Value> = classes.chain(attributes).collect();
    Ok(json!({ "matching": all.len(), "found": all.into_iter().take(limit).map(lean).collect::<Vec<_>>() }))
}

fn changes(s: &mut Session) -> Result<Value, String> {
    let values: Vec<Value> = s
        .changes()
        .iter()
        .map(|c| json!({ "object": { "id": id_of(s, c.res), "name": c.label, "class": c.class }, "attribute": c.attribute, "file": c.file, "file_says": c.before, "now": c.after }))
        .collect();
    let objects = told(cimlens::structure::changes(s))?;
    Ok(json!({ "state": s.store.edit_state(), "values": values, "objects": objects }))
}
