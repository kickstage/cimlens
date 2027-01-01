//! The schema next to the model: the list of definitions, and what one class or property is.

use super::*;

impl Session {
    /// For a class of the schema: how many objects of the loaded model are of
    /// it or of a subclass, and how many of them set each attribute.
    fn usage(&self, sc: &Schema, class: u32) -> (usize, std::collections::HashMap<&str, usize>) {
        let mut population = 0;
        let mut counts: Vec<usize> = vec![0; self.store.syms.len()];
        let mut seen: Vec<u32> = Vec::new();
        for (sym, objects) in self.by_class.iter().enumerate().filter(|(_, o)| !o.is_empty()) {
            if !sc.class(&self.store.syms[sym]).is_some_and(|c| sc.lineage(c).contains(&class)) {
                continue;
            }
            population += objects.len();
            for &res in objects {
                seen.clear();
                for &fi in self.store.fragments(res) {
                    seen.extend(self.store.frag_props(fi).map(|pi| self.store.props[pi].pred & SYM_MASK));
                }
                seen.sort_unstable();
                seen.dedup();
                for &sym in &seen {
                    counts[sym as usize] += 1;
                }
            }
        }
        let set = counts.into_iter().enumerate().filter(|(_, n)| *n > 0).map(|(sym, n)| (self.store.syms[sym].as_str(), n)).collect();
        (population, set)
    }

    pub(super) fn instances(&self, iri: &str) -> usize {
        self.store.syms.iter().position(|s| s == iri).map_or(0, |c| self.by_class[c].len())
    }

    /// Fill the schema view: packages with their classes, or with a filter the
    /// classes and attributes whose name contains every word.
    pub fn schema_filter(&mut self, query: &str, profiles: u16) -> usize {
        self.schema_filter_in(query, profiles, &[])
    }

    /// The same, kept to the profiles of the schema that go by one of `sheets`: there are more of
    /// those than the data has kinds of file.
    pub fn schema_filter_in(&mut self, query: &str, profiles: u16, sheets: &[String]) -> usize {
        let Some(sc) = &self.schema else {
            return 0;
        };
        let within = sc.sheets_named(sheets);
        let terms: Vec<String> = query.split_whitespace().map(|t| t.to_ascii_lowercase()).collect();
        let hit = |name: &str| {
            let name = name.to_ascii_lowercase();
            terms.iter().all(|t| name.contains(t.as_str()))
        };
        let row = |node| Row { node, depth: 0, open: false, kids: 0 };
        let rows: Vec<Row>;
        if terms.is_empty() {
            let mut groups = std::collections::BTreeMap::<&str, Vec<u32>>::new();
            for (c, class) in sc.classes.iter().enumerate().filter(|(_, c)| c.profiles & profiles != 0 && c.sheets & within != 0) {
                groups.entry(class.package.as_str()).or_default().push(c as u32);
            }
            let mut packages: Vec<(String, Vec<u32>)> = groups.into_iter().map(|(name, members)| (name.to_string(), members)).collect();
            for (_, members) in &mut packages {
                members.sort_by_key(|&c| sc.classes[c as usize].name.to_ascii_lowercase());
            }
            rows = packages.iter().enumerate().map(|(i, (_, members))| Row { node: Node::Package(i as u32), depth: 0, open: false, kids: members.len() as u32 }).collect();
            self.packages = packages;
        } else {
            let mut classes: Vec<u32> =
                (0..sc.classes.len() as u32).filter(|&c| sc.classes[c as usize].profiles & profiles != 0 && sc.classes[c as usize].sheets & within != 0 && hit(&sc.classes[c as usize].name)).collect();
            classes.sort_by_key(|&c| sc.classes[c as usize].name.to_ascii_lowercase());
            let mut props: Vec<u32> = (0..sc.props.len() as u32)
                .filter(|&p| {
                    let prop = &sc.props[p as usize];
                    let owner = sc.classes[prop.domain as usize].kind;
                    prop.profiles & profiles != 0 && prop.sheets & within != 0 && owner != ClassKind::Datatype && hit(&prop.name)
                })
                .collect();
            props.sort_by_key(|&p| sc.props[p as usize].name.to_ascii_lowercase());
            rows = classes.into_iter().map(|c| row(Node::SchemaClass(c))).chain(props.into_iter().map(|p| row(Node::SchemaProp(p)))).collect();
        }
        self.views[ViewId::Schema as usize] = rows;
        self.views[ViewId::Schema as usize].len()
    }

    fn def_ref(&self, sc: &Schema, class: u32) -> DefRef {
        let c = &sc.classes[class as usize];
        DefRef { iri: c.iri.clone(), name: c.name.clone(), ..Default::default() }
    }

    /// Where a class of the data stands with the schema, when that is worth saying: "unknown"
    /// for one the schema does not have, "own" for one a project of the user defines.
    pub fn mark(&self, class_iri: &str) -> Option<&'static str> {
        let sc = self.schema.as_ref()?;
        match sc.class(class_iri) {
            None => Some("unknown"),
            Some(c) if sc.own_class(c) => Some("own"),
            Some(_) => None,
        }
    }

    /// The same for drawing a line of inheritance: with its kind and how many objects are of it.
    fn kin(&self, sc: &Schema, class: u32, counts: &[usize]) -> DefRef {
        let c = &sc.classes[class as usize];
        DefRef { abstract_: c.kind == ClassKind::Abstract, count: counts[class as usize], subs: c.subs.len(), ..self.def_ref(sc, class) }
    }

    /// For every class of the schema, the objects of the loaded model that are of it or of a subclass.
    fn populations(&self, sc: &Schema) -> Vec<usize> {
        let mut counts = vec![0; sc.classes.len()];
        for (sym, objects) in self.by_class.iter().enumerate().filter(|(_, o)| !o.is_empty()) {
            if let Some(c) = sc.class(&self.store.syms[sym]) {
                for up in sc.lineage(c) {
                    counts[up as usize] += objects.len();
                }
            }
        }
        counts
    }

    /// The classes next to a line of inheritance: where the associations of its classes lead.
    fn related(&self, sc: &Schema, lineage: &[u32], counts: &[usize]) -> Vec<RelatedOut> {
        let role = |p: &schema::SProp| p.name.rsplit('.').next().unwrap_or(&p.name).to_string();
        let prop = |iri: &str| match sc.find(iri) {
            Some(Entry::Prop(at)) => Some(&sc.props[at as usize]),
            _ => None,
        };
        let mut out = Vec::new();
        for &owner in lineage {
            let at = &sc.classes[owner as usize];
            for p in at.props.iter().map(|&p| &sc.props[p as usize]).filter(|p| p.assoc) {
                let Some(range) = p.range else { continue };
                out.push(RelatedOut {
                    class: self.kin(sc, range, counts),
                    at: at.iri.clone(),
                    iri: p.iri.clone(),
                    role: role(p),
                    mult: p.mult_text(),
                    back: prop(&p.inverse).map(|i| i.mult_text()).unwrap_or_default(),
                    out: p.used,
                });
            }
            // Associations a schema declares on the far side only.
            for p in sc.props.iter().filter(|p| p.assoc && p.range == Some(owner)) {
                if prop(&p.inverse).is_some_and(|i| i.domain == owner) {
                    continue;
                }
                out.push(RelatedOut { class: self.kin(sc, p.domain, counts), at: at.iri.clone(), iri: p.iri.clone(), role: role(p), mult: String::new(), back: p.mult_text(), out: !p.used });
            }
        }
        out
    }

    /// What the standard says about a class, attribute, association or enumeration value.
    pub fn define(&self, iri: &str) -> Option<DefOut> {
        let sc = self.schema.as_ref()?;
        Some(match sc.find(iri)? {
            Entry::Class(at) => {
                let c = &sc.classes[at as usize];
                let lineage = sc.lineage(at);
                let (population, set) = self.usage(sc, at);
                let counts = self.populations(sc);
                let members = lineage
                    .iter()
                    .flat_map(|&owner| sc.classes[owner as usize].props.iter().map(move |&p| (owner, p)))
                    .map(|(owner, p)| {
                        let prop = &sc.props[p as usize];
                        let (dtype, unit) = sc.type_of(prop);
                        MemberOut {
                            iri: prop.iri.clone(),
                            name: prop.name.rsplit('.').next().unwrap_or(&prop.name).to_string(),
                            owner: sc.classes[owner as usize].name.clone(),
                            dtype,
                            unit,
                            mult: prop.mult_text(),
                            assoc: prop.assoc,
                            profiles: sc.sheet_names(prop.sheets),
                            doc: prop.doc.clone(),
                            set: set.get(prop.iri.as_str()).copied().unwrap_or(0),
                        }
                    })
                    .collect();
                DefOut {
                    kind: "class",
                    iri: c.iri.clone(),
                    name: c.name.clone(),
                    doc: c.doc.clone(),
                    version: sc.version.clone(),
                    profiles: sc.sheet_names(c.sheets),
                    package: c.package.clone(),
                    stereotypes: c.stereotypes.clone(),
                    class_kind: c.kind.label(),
                    parents: lineage[1..].iter().map(|&p| self.kin(sc, p, &counts)).collect(),
                    subclasses: c.subs.iter().map(|&p| self.kin(sc, p, &counts)).collect(),
                    related: self.related(sc, &lineage, &counts),
                    members,
                    values: c
                        .values
                        .iter()
                        .map(|&v| {
                            let v = &sc.values[v as usize];
                            DefRef { iri: v.iri.clone(), name: v.name.clone(), doc: v.doc.clone(), ..Default::default() }
                        })
                        .collect(),
                    unit: c.unit.clone(),
                    primitive: c.primitive.clone(),
                    instances: self.instances(&c.iri),
                    population,
                    ..Default::default()
                }
            }
            Entry::Prop(at) => {
                let p = &sc.props[at as usize];
                DefOut {
                    kind: if p.assoc { "association" } else { "attribute" },
                    iri: p.iri.clone(),
                    name: p.name.clone(),
                    doc: p.doc.clone(),
                    version: sc.version.clone(),
                    profiles: sc.sheet_names(p.sheets),
                    stereotypes: p.stereotypes.clone(),
                    domain: Some(self.def_ref(sc, p.domain)),
                    dtype: p.datatype.map(|d| self.def_ref(sc, d)),
                    range: p.range.map(|d| self.def_ref(sc, d)),
                    unit: sc.type_of(p).1,
                    primitive: p.datatype.map(|d| sc.classes[d as usize].primitive.clone()).unwrap_or_default(),
                    values: p
                        .datatype
                        .into_iter()
                        .flat_map(|d| sc.classes[d as usize].values.iter())
                        .map(|&v| {
                            let v = &sc.values[v as usize];
                            DefRef { iri: v.iri.clone(), name: v.name.clone(), doc: v.doc.clone(), ..Default::default() }
                        })
                        .collect(),
                    mult: p.mult_text(),
                    inverse: p.inverse.rsplit('#').next().unwrap_or("").to_string(),
                    fixed: p.fixed.clone(),
                    used: p.used,
                    ..Default::default()
                }
            }
            Entry::Value(at) => {
                let v = &sc.values[at as usize];
                DefOut { kind: "value", iri: v.iri.clone(), name: v.name.clone(), doc: v.doc.clone(), version: sc.version.clone(), domain: Some(self.def_ref(sc, v.class)), ..Default::default() }
            }
        })
    }
}
