//! One object in full: its values, what it points at and what points at it.

use super::*;

pub(super) const MRID: &str = "IdentifiedObject.mRID";

/// Whether a written mRID names the same object as its `rdf:ID`, whichever of
/// the usual spellings (`_x`, `urn:uuid:x`, upper case) either one uses.
pub(super) fn same_id(mrid: &[u8], id: &[u8]) -> bool {
    let bare = |v: &'_ [u8]| -> Vec<u8> {
        let v = v.trim_ascii();
        let v = v.strip_prefix(b"urn:uuid:").or(v.strip_prefix(b"#_")).or(v.strip_prefix(b"_")).unwrap_or(v);
        v.to_ascii_lowercase()
    };
    bare(mrid) == bare(id)
}

impl Session {
    pub fn object(&self, res: u32) -> Option<ObjectOut> {
        if res as usize >= self.store.resource_count() {
            return None;
        }
        let st = &self.store;
        let fragments = st
            .fragments(res)
            .iter()
            .map(|&fi| {
                let f = &st.frags[fi as usize];
                let props = st
                    .frag_props(fi)
                    .map(|pi| {
                        let p = &st.props[pi];
                        let iri = &st.syms[(p.pred & SYM_MASK) as usize];
                        let raw = || String::from_utf8_lossy(st.text(pi)).into_owned();
                        let (kind, value, target, tag) = if p.pred & REF == 0 {
                            ("literal", st.value(pi).into_owned(), None, String::new())
                        } else if p.pred & EXT != 0 {
                            ("enum", local(&raw()).to_string(), None, String::new())
                        } else if st.targets[pi] == NONE {
                            ("dangling", raw(), None, String::new())
                        } else {
                            let t = st.targets[pi];
                            ("ref", self.label(t), Some(t), self.class_name(t).to_string())
                        };
                        let def = self.schema.as_ref().and_then(|sc| sc.prop(iri).map(|p| (sc, &sc.props[p as usize])));
                        let (dtype, unit) = def.map(|(sc, d)| sc.type_of(d)).unwrap_or_default();
                        PropOut {
                            name: local(iri).to_string(),
                            iri: iri.clone(),
                            kind,
                            value,
                            target,
                            tag,
                            dtype,
                            unit,
                            mult: def.map(|(_, d)| d.mult_in(self.file_profiles[f.graph as usize]).to_string()).unwrap_or_default(),
                            doc: def.map(|(_, d)| d.doc.clone()).unwrap_or_default(),
                            known: def.is_some() || self.schema.is_none(),
                            mismatch: p.pred & REF == 0 && local(iri) == MRID && !same_id(st.value(pi).as_bytes(), st.id(res)),
                            prop: pi as u32,
                            editable: st.editable(pi),
                            raw: if p.pred & REF == 0 { st.value(pi).into_owned() } else { raw() },
                            was: st.edits.current(pi).map(|_| if p.pred & REF == 0 { st.original(pi).into_owned() } else { local(&String::from_utf8_lossy(st.bytes(p.off, p.len))).to_string() }),
                            choices: def.map(|(sc, d)| sc.choices(d)).unwrap_or_default(),
                        }
                    })
                    .collect();
                FragOut {
                    file: file_label(&st.graphs[f.graph as usize].name).to_string(),
                    profiles: self.names(self.file_profiles[f.graph as usize]),
                    class: local(&st.syms[f.class as usize]).to_string(),
                    props,
                }
            })
            .collect();

        let mut refs: Vec<(u32, u32)> = st.incoming(res).iter().map(|i| (i.pred, st.frag_res[i.frag as usize])).collect();
        refs.sort_unstable();
        refs.dedup();
        let incoming = refs
            .chunk_by(|a, b| a.0 == b.0)
            .map(|group| IncomingOut {
                name: local(&st.syms[group[0].0 as usize]).to_string(),
                total: group.len(),
                items: group.iter().take(INCOMING_LIMIT).map(|&(_, r)| RefOut { res: r, label: self.label(r), tag: self.class_name(r).to_string() }).collect(),
            })
            .collect();

        let class_iri = &st.syms[st.class(res) as usize];
        let class_def = self.schema.as_ref().and_then(|sc| sc.class(class_iri).map(|c| (sc, c)));
        let mut missing = Vec::new();
        let mut implied_mrid = None;
        if let Some((sc, class)) = class_def {
            let set: std::collections::HashSet<&str> = st.fragments(res).iter().flat_map(|&fi| st.frag_props(fi)).map(|pi| st.syms[(st.props[pi].pred & SYM_MASK) as usize].as_str()).collect();
            let present = self.res_profiles[res as usize];
            for &owner in sc.lineage(class).iter().rev() {
                for &p in &sc.classes[owner as usize].props {
                    let prop = &sc.props[p as usize];
                    if prop.profiles & present == 0 || (prop.assoc && !prop.used) || set.contains(prop.iri.as_str()) {
                        continue;
                    }
                    let (dtype, unit) = sc.type_of(prop);
                    let choices = sc.choices(prop);
                    let enumeration = prop.datatype.or(prop.range).is_some_and(|d| !prop.assoc && sc.classes[d as usize].kind == schema::ClassKind::Enum);
                    let out = MissingOut {
                        name: prop.name.clone(),
                        iri: prop.iri.clone(),
                        doc: prop.doc.clone(),
                        dtype,
                        unit,
                        mult: prop.mult_in(present).to_string(),
                        required: prop.required_in() & present & !schema::OTHER != 0 && self.parts[prop.part as usize],
                        assoc: prop.assoc,
                        profiles: sc.names(prop.profiles & present),
                        kind: if prop.assoc {
                            "ref"
                        } else if enumeration {
                            "enum"
                        } else {
                            "literal"
                        },
                        choices,
                    };
                    if out.name == MRID {
                        implied_mrid = Some(out);
                    } else {
                        missing.push(out);
                    }
                }
            }
        }

        let problems = self.problems.as_ref().map_or(Vec::new(), |problems| {
            problems
                .of(res)
                .map(|f| {
                    let info = problems.info(f);
                    ProblemOut {
                        level: info.level,
                        title: info.title.to_string(),
                        doc: info.doc.to_string(),
                        subject: validate::subject_name(st, self.schema.as_ref(), f.subject).to_string(),
                        iri: validate::subject_iri(st, self.schema.as_ref(), f.subject).to_string(),
                        message: problems.message(st, self.schema.as_ref(), &self.file_profiles, f),
                    }
                })
                .collect()
        });

        Some(ObjectOut {
            problems,
            class_doc: class_def.map(|(sc, c)| sc.classes[c as usize].doc.clone()).unwrap_or_default(),
            class_known: class_def.is_some() || self.schema.is_none(),
            missing,
            implied_mrid,
            res,
            id: String::from_utf8_lossy(st.id(res)).into_owned(),
            label: self.label(res),
            class: self.class_name(res).to_string(),
            class_iri: st.syms[st.class(res) as usize].clone(),
            contains: self.contained(res).len(),
            path: self.path(res).into_iter().map(|a| RefOut { res: a, label: self.label(a), tag: self.class_name(a).to_string() }).collect(),
            fragments,
            incoming,
        })
    }
}
