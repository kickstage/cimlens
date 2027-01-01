//! Definitions worked out from a model: what it uses that no schema knows.

use super::*;

/// A class or attribute the loaded model uses and the schema does not have.
#[derive(Serialize, Clone, Debug)]
pub struct Undefined {
    pub iri: String,
    pub name: String,
    /// "class" or "attribute".
    pub kind: &'static str,
    /// Objects of the class, or places the attribute is set.
    pub uses: usize,
}

/// What the model uses that the schema lacks, from the findings of the schema checks.
pub fn undefined(store: &Store, problems: &Problems) -> Vec<Undefined> {
    let mut counts: BTreeMap<(bool, u32), usize> = BTreeMap::new();
    for f in &problems.findings {
        match f.rule {
            Rule::UnknownClass => *counts.entry((false, f.subject)).or_default() += 1,
            Rule::UnknownAttribute => *counts.entry((true, f.subject)).or_default() += 1,
            _ => {}
        }
    }
    counts
        .into_iter()
        // What describes the files themselves (rdf:, md:) is no extension of the model.
        .filter(|((_, sym), _)| !store.syms[*sym as usize].starts_with("http://www.w3.org/"))
        .map(|((attr, sym), uses)| {
            let iri = store.syms[sym as usize].clone();
            Undefined { name: local(&iri).to_string(), iri, kind: if attr { "attribute" } else { "class" }, uses }
        })
        .collect()
}

fn primitive(schema: &Schema, name: &str) -> String {
    schema.classes.iter().find(|c| c.kind == ClassKind::Primitive && c.name == name).map(|c| c.iri.clone()).unwrap_or_default()
}

fn profile_of(bits: u16) -> &'static str {
    schema::PROFILES.iter().enumerate().find(|(i, _)| bits & (1 << i) != 0).map_or("EQ", |(_, p)| *p)
}

/// Definitions for classes and attributes the model uses and the schema lacks,
/// worked out from how the model uses them. `wanted` narrows it to some IRIs;
/// empty takes all. The definitions are added to the project.
pub fn infer(project: &mut Project, store: &Store, schema: &Schema, problems: &Problems, wanted: &[String]) -> Result<usize, String> {
    let take = |iri: &str| (wanted.is_empty() || wanted.iter().any(|w| w == iri)) && !iri.starts_with("http://www.w3.org/");
    let mut next = project.clone();
    let mut added = 0;

    // Classes first: an attribute may sit on one of them.
    let mut class_objects: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut attr_uses: BTreeMap<u32, Vec<&validate::Finding>> = BTreeMap::new();
    for f in &problems.findings {
        match f.rule {
            Rule::UnknownClass => class_objects.entry(f.subject).or_default().push(f.res),
            Rule::UnknownAttribute => attr_uses.entry(f.subject).or_default().push(f),
            _ => {}
        }
    }
    for (sym, objects) in &class_objects {
        let iri = &store.syms[*sym as usize];
        if !take(iri) || next.class(iri).is_some() {
            continue;
        }
        // The class inherits from the most specific class whose attributes its objects carry.
        let mut domains: HashMap<u32, usize> = HashMap::new();
        for &res in objects.iter().take(200) {
            for &fi in store.fragments(res) {
                for pi in store.frag_props(fi) {
                    if let Some(p) = schema.prop(&store.syms[(store.props[pi].pred & SYM_MASK) as usize]) {
                        *domains.entry(schema.props[p as usize].domain).or_default() += 1;
                    }
                }
            }
        }
        let parent = domains
            .keys()
            .map(|&d| {
                let lineage = schema.lineage(d);
                (domains.keys().filter(|e| lineage.contains(e)).count(), lineage.len(), d)
            })
            .max()
            .map(|(_, _, d)| schema.classes[d as usize].iri.clone())
            .unwrap_or_default();
        let profile = objects.first().map_or("EQ", |&res| profile_of(problems.of(res).find(|f| f.rule == Rule::UnknownClass).map_or(0, |f| f.profiles)));
        next.classes.push(PClass { iri: iri.clone(), name: local(iri).to_string(), kind: CLASS.into(), parent, package: next.title.clone(), profile: profile.into(), ..Default::default() });
        added += 1;
    }

    for (sym, uses) in &attr_uses {
        let iri = &store.syms[*sym as usize];
        if !take(iri) || next.attr(iri).is_some() {
            continue;
        }
        let name = local(iri);
        let (class_name, attr_name) = name.rsplit_once('.').unwrap_or(("", name));
        // "Class.attribute" names the class; failing that, the class of an object that carries it.
        let first_class = store.syms[store.class(uses[0].res) as usize].clone();
        let class = schema
            .classes
            .iter()
            .find(|c| c.name == class_name && c.iri.rsplit_once('#').map(|(ns, _)| ns) == first_class.rsplit_once('#').map(|(ns, _)| ns))
            .or_else(|| schema.classes.iter().find(|c| c.name == class_name))
            .map(|c| c.iri.clone())
            .or_else(|| next.classes.iter().find(|c| c.name == class_name).map(|c| c.iri.clone()))
            .unwrap_or(first_class);

        let sample: Vec<usize> = uses.iter().take(500).map(|f| f.prop as usize).collect();
        let refs = sample.iter().filter(|&&pi| store.props[pi].pred & REF != 0).count();
        let (mut datatype, mut assoc) = (String::new(), false);
        if refs == sample.len() && refs > 0 {
            let target = sample.iter().map(|&pi| store.targets[pi]).find(|&t| t != NONE);
            let outside: Vec<String> = sample.iter().filter(|&&pi| store.props[pi].pred & EXT != 0).map(|&pi| String::from_utf8_lossy(store.text(pi)).into_owned()).collect();
            if let Some(target) = target {
                assoc = true;
                datatype = store.syms[store.class(target) as usize].clone();
            } else if !outside.is_empty() && outside.iter().all(|v| local(v).contains('.')) {
                // References out of the model that read "Kind.value": an enumeration.
                let kind = outside[0].rsplit_once('.').map_or("", |(k, _)| k).to_string();
                if schema.class(&kind).is_none() && next.class(&kind).is_none() {
                    let mut values: Vec<String> = outside.iter().filter_map(|v| v.strip_prefix(kind.as_str())?.strip_prefix('.')).map(str::to_string).collect();
                    values.sort();
                    values.dedup();
                    next.classes.push(PClass {
                        iri: kind.clone(),
                        name: local(&kind).to_string(),
                        kind: ENUMERATION.into(),
                        package: next.title.clone(),
                        profile: profile_of(uses[0].profiles).into(),
                        values: values.into_iter().filter(|v| valid_name(v)).map(|name| PValue { name, doc: String::new() }).collect(),
                        ..Default::default()
                    });
                }
                datatype = kind;
            }
        } else if refs == 0 {
            let texts: Vec<&str> = sample.iter().map(|&pi| std::str::from_utf8(store.text(pi)).unwrap_or("").trim()).collect();
            let kind = if texts.iter().all(|t| matches!(*t, "true" | "false")) {
                "Boolean"
            } else if texts.iter().all(|t| t.parse::<i64>().is_ok()) {
                "Integer"
            } else if texts.iter().all(|t| t.parse::<f64>().is_ok()) {
                "Float"
            } else {
                "String"
            };
            datatype = primitive(schema, kind);
        }
        next.attributes.push(PAttr { iri: iri.clone(), class, name: attr_name.to_string(), datatype, assoc, mult: "0..1".into(), profile: profile_of(uses[0].profiles).into(), ..Default::default() });
        added += 1;
    }
    next.check()?;
    *project = next;
    Ok(added)
}
