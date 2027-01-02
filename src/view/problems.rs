//! The problems of a model: what validation finds, what rule sets and plugins add, and the table of them.

use super::*;

impl Session {
    /// The findings, once the model was validated.
    pub fn problems(&self) -> Option<&Problems> {
        self.problems.as_ref()
    }

    /// Findings about some classes and attributes, by rule and subject, most first.
    /// Validates the model if that has not happened yet.
    pub fn findings_about(&mut self, iris: &[String]) -> Vec<AboutOut> {
        self.validate();
        let problems = self.problems.as_ref().unwrap();
        let schema = self.schema.as_ref();
        let mut groups: std::collections::BTreeMap<(Rule, u32), usize> = std::collections::BTreeMap::new();
        for f in problems.findings.iter().filter(|f| f.rule != Rule::External) {
            *groups.entry((f.rule, f.subject)).or_default() += 1;
        }
        let mut out: Vec<AboutOut> = groups
            .into_iter()
            .filter_map(|((rule, subject), count)| {
                let iri = validate::subject_iri(&self.store, schema, subject);
                let info = &RULES[rule as usize];
                iris.iter().any(|i| i == iri).then(|| AboutOut {
                    level: info.level,
                    title: info.title.to_string(),
                    subject: validate::subject_name(&self.store, schema, subject).to_string(),
                    iri: iri.to_string(),
                    count,
                })
            })
            .collect();
        out.sort_by_key(|a| (a.level != "error", std::cmp::Reverse(a.count)));
        out
    }

    pub fn validate(&mut self) -> ValidationOut {
        let clock = std::time::Instant::now();
        if self.problems.is_none() {
            self.problems = Some(validate::run(&self.store, self.schema.as_ref(), &self.file_profiles, &self.res_profiles, self.parts));
            self.problems_filter("", u16::MAX);
        }
        let problems = self.problems.as_ref().unwrap();
        let mut counts = [0usize; RULES.len()];
        let mut ext = vec![0usize; problems.ext.len()];
        for f in &problems.findings {
            match f.rule {
                Rule::External => ext[f.code as usize] += 1,
                rule => counts[rule as usize] += 1,
            }
        }
        let builtin = RULES.iter().zip(counts).map(|(r, count)| RuleOut { id: r.id.into(), title: r.title.into(), level: r.level, doc: r.doc.into(), count });
        let external = problems.ext.iter().zip(&ext).map(|(r, &count)| RuleOut { id: r.title.clone(), title: r.title.clone(), level: r.level, doc: r.doc.clone(), count });
        ValidationOut {
            errors: problems.count("error"),
            warnings: problems.count("warning"),
            infos: problems.count("info"),
            from_rules: ext.iter().sum(),
            micros: clock.elapsed().as_micros(),
            schema: self.schema.is_some(),
            rules: builtin.chain(external).filter(|r| r.count > 0).collect(),
        }
    }

    /// The model as N-Triples for the rule engine: everything (`scope` 0) or
    /// only what the files of one profile say. `None` when rules of that
    /// profile have nothing to look at.
    pub fn rule_data(&self, scope: u16, more_types: &[(String, String)]) -> Option<Vec<u8>> {
        let known = self.file_profiles.iter().any(|p| p & !schema::OTHER != 0);
        let scope = if known { scope } else { 0 };
        if scope != 0 && !self.file_profiles.iter().any(|p| p & scope != 0) {
            return None;
        }
        let st = &self.store;
        let keep = |frag: u32| scope == 0 || self.file_profiles[st.frags[frag as usize].graph as usize] & scope != 0;
        let mut out = Vec::with_capacity(1 << 20);
        crate::export::ntriples_of(st, self.schema.as_ref(), more_types, &keep, &mut out).ok()?;
        Some(out)
    }

    /// The classes that inherit from `class`, however far down. The files of a model name the
    /// class of an object and never its superclasses, so a rule that asks for an instance of
    /// `Switch` can only accept a `Breaker` when it is told of it.
    pub fn subclasses(&self, class: &str) -> Vec<String> {
        let Some(schema) = &self.schema else { return Vec::new() };
        let mut found = Vec::new();
        let mut open: Vec<u32> = schema.class(class).into_iter().collect();
        while let Some(c) = open.pop() {
            for &sub in &schema.classes[c as usize].subs {
                found.push(schema.classes[sub as usize].iri.clone());
                open.push(sub);
            }
        }
        found
    }

    /// Take over what a rule run found. Results are matched to objects by
    /// id, so they must come from this model.
    pub fn set_rule_results(&mut self, results: &[RuleResult]) -> ValidationOut {
        self.set_findings("rules", results.to_vec())
    }

    /// Take over what `source` found, in place of what it found before: the rule sets, or a
    /// check a plugin brought. The problems list shows what all of them found.
    pub fn set_findings(&mut self, source: &str, results: Vec<RuleResult>) -> ValidationOut {
        // First, so that findings an edit has done away with are not counted in again.
        self.validate();
        self.found.retain(|(from, _)| from != source);
        self.found.push((source.to_string(), results));
        let all: Vec<RuleResult> = self.found.iter().flat_map(|(_, results)| results).cloned().collect();
        self.join_findings(&all)
    }

    fn join_findings(&mut self, results: &[RuleResult]) -> ValidationOut {
        self.validate();
        let st = &self.store;
        let sym_of: std::collections::HashMap<&str, u32> = st.syms.iter().enumerate().map(|(i, s)| (s.as_str(), i as u32)).collect();
        let mut external = validate::External::default();
        let mut rule_of: std::collections::HashMap<(&str, &str), u32> = std::collections::HashMap::new();
        for r in results {
            let code = *rule_of.entry((r.set.as_str(), r.rule.as_str())).or_insert_with(|| {
                external.rules.push(validate::ExtRule { title: r.title.clone(), level: r.level, doc: r.doc.clone() });
                external.rules.len() as u32 - 1
            });
            let res = r.focus.strip_prefix("urn:uuid:").and_then(|id| st.lookup(id.as_bytes())).unwrap_or(NONE);
            let subject = match sym_of.get(r.path.as_str()) {
                Some(&sym) => sym,
                None if res != NONE => st.class(res),
                None => sym_of.get(r.focus.as_str()).copied().unwrap_or(NONE),
            };
            let profiles = if r.scope != 0 {
                r.scope
            } else if res != NONE {
                self.res_profiles[res as usize]
            } else {
                u16::MAX
            };
            let focus = if res == NONE { r.focus.rsplit(['#', '/']).next().unwrap_or(&r.focus).to_string() } else { String::new() };
            external.notes.push(validate::Note { message: r.message.clone(), focus });
            external.findings.push(validate::Finding { rule: Rule::External, code, res, prop: NONE, subject, extra: external.notes.len() as u32 - 1, profiles });
        }
        self.problems = self.problems.take().map(|p| p.with(external));
        self.problems_filter("", u16::MAX);
        self.validate()
    }

    /// Fill the problems view with the findings of the given profiles whose
    /// rule, attribute, class or object name contains every word. Returns the
    /// number of findings left.
    pub fn problems_filter(&mut self, query: &str, profiles: u16) -> usize {
        let Some(problems) = &self.problems else {
            return 0;
        };
        let terms: Vec<String> = query.split_whitespace().map(|t| t.to_ascii_lowercase()).collect();
        let schema = self.schema.as_ref();
        let keep = |f: &validate::Finding| {
            if f.profiles & profiles == 0 {
                return false;
            }
            if terms.is_empty() {
                return true;
            }
            let class = if f.res == NONE { "" } else { self.class_name(f.res) };
            let fixed = format!("{} {} {}", problems.info(f).title, validate::subject_name(&self.store, schema, f.subject), class).to_ascii_lowercase();
            if terms.iter().all(|t| fixed.contains(t.as_str())) {
                return true;
            }
            let label = if f.res == NONE { problems.notes[f.extra as usize].focus.clone() } else { self.label(f.res) };
            let all = format!("{fixed} {}", label.to_ascii_lowercase());
            terms.iter().all(|t| all.contains(t.as_str()))
        };
        let shown: Vec<u32> = (0..problems.findings.len() as u32).into_par_iter().filter(|&i| keep(&problems.findings[i as usize])).collect();
        let total = shown.len();
        let mut rule_groups: Vec<(u32, std::ops::Range<usize>, usize)> = Vec::new();
        let mut subject_groups: Vec<(u32, Vec<u32>)> = Vec::new();
        for group in shown.chunk_by(|&a, &b| {
            let (a, b) = (&problems.findings[a as usize], &problems.findings[b as usize]);
            a.rule == b.rule && a.code == b.code && a.subject == b.subject
        }) {
            let first = &problems.findings[group[0] as usize];
            match rule_groups.last_mut() {
                Some((head, range, count)) if (problems.findings[*head as usize].rule, problems.findings[*head as usize].code) == (first.rule, first.code) => {
                    range.end += 1;
                    *count += group.len();
                }
                _ => rule_groups.push((group[0], subject_groups.len()..subject_groups.len() + 1, group.len())),
            }
            subject_groups.push((first.subject, group.to_vec()));
        }
        // Largest groups first: they are usually one cause.
        for (_, range, _) in &rule_groups {
            subject_groups[range.clone()].sort_by_key(|(_, items)| std::cmp::Reverse(items.len()));
        }
        self.views[ViewId::Problems as usize] = rule_groups.iter().enumerate().map(|(i, (_, range, _))| Row { node: Node::Rule(i as u32), depth: 0, open: false, kids: range.len() as u32 }).collect();
        self.rule_groups = rule_groups;
        self.subject_groups = subject_groups;
        total
    }

    /// The findings the problems list shows with its filter as it is, in the list's order.
    pub fn shown_findings(&self) -> Vec<u32> {
        self.rule_groups.iter().flat_map(|(_, range, _)| self.subject_groups[range.clone()].iter().flat_map(|(_, items)| items.iter().copied())).collect()
    }
}
