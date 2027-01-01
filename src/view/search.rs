//! Search: objects by what is typed, ranked by their place in the hierarchy, and definitions by name.

use super::*;

impl Session {
    /// Fill a result view (`Search` or `Quick`).
    ///
    /// Every whitespace-separated term must occur in the name, description or
    /// mRID. A term starting with `:` restricts to classes whose name contains
    /// it (`:breaker`). mRIDs may be pasted as written in files (`_x`, `#_x`,
    /// `urn:uuid:x`). `class` restricts to one exact class and `within` to the
    /// contents of a container, `profiles` to objects that appear in a file of
    /// one of those profiles. With filters but no text, everything passing the
    /// filters is listed.
    pub fn search(&mut self, view: ViewId, query: &str, class: Option<&str>, within: Option<u32>, profiles: Option<u16>) -> SearchOut {
        let clock = Instant::now();
        let mut terms: Vec<String> = Vec::new();
        let mut class_parts: Vec<String> = Vec::new();
        // Text in double quotes is looked for in every value and reference, not just in names and ids.
        let mut anywhere: Vec<String> = Vec::new();
        let mut plain = String::new();
        // Text fields of the system may turn typed quotes into typographic ones.
        let query = query.replace(['“', '”', '„', '«', '»'], "\"");
        for (i, part) in query.split('"').enumerate() {
            if i % 2 == 1 && !part.is_empty() {
                anywhere.push(part.to_ascii_lowercase());
            } else if i % 2 == 0 {
                plain.push_str(part);
                plain.push(' ');
            }
        }
        anywhere.sort_by_key(|t| std::cmp::Reverse(t.len()));
        for t in plain.split_whitespace() {
            let t = t.to_ascii_lowercase();
            if let Some(c) = t.strip_prefix(':') {
                if !c.is_empty() {
                    class_parts.push(c.to_string());
                }
                continue;
            }
            let bare = t.strip_prefix("urn:uuid:").or(t.strip_prefix("#_")).or(t.strip_prefix('_')).unwrap_or(&t);
            if !bare.is_empty() {
                terms.push(bare.to_string());
            }
        }
        let typed = terms.join(" ");
        let first = terms.first().cloned().unwrap_or_default();
        terms.sort_by_key(|t| std::cmp::Reverse(t.len()));
        let exact = class.filter(|c| !c.is_empty());
        let wanted: Option<Vec<bool>> = (exact.is_some() || !class_parts.is_empty()).then(|| {
            self.store
                .syms
                .iter()
                .map(|s| {
                    let name = local(s).to_ascii_lowercase();
                    exact.is_none_or(|c| name.eq_ignore_ascii_case(c)) && class_parts.iter().all(|p| name.contains(p.as_str()))
                })
                .collect()
        });
        let scope = within.filter(|&r| (r as usize) < self.store.resource_count()).map(|r| self.descendants(r));

        let mut hits: Vec<u32> = if let Some(first) = terms.first() {
            self.store.search(first, usize::MAX).1
        } else if let Some(first) = anywhere.first() {
            self.store.search_values(first)
        } else if let Some(w) = &wanted {
            (0..w.len()).filter(|&c| w[c]).flat_map(|c| self.by_class[c].iter().copied()).collect()
        } else if let Some(s) = &scope {
            (0..s.len() as u32).filter(|&r| s[r as usize]).collect()
        } else if let Some(mask) = profiles {
            let mut all: Vec<u32> = (0..self.store.resource_count() as u32).filter(|&r| self.res_profiles[r as usize] & mask != 0).collect();
            all.sort_by_cached_key(|&r| self.class_name(r).to_string());
            all
        } else {
            Vec::new()
        };
        let rest: Vec<memchr::memmem::Finder> = terms.iter().skip(1).map(|t| memchr::memmem::Finder::new(t.as_bytes())).collect();
        hits.retain(|&r| {
            wanted.as_ref().is_none_or(|w| w[self.store.class(r) as usize])
                && scope.as_ref().is_none_or(|s| s[r as usize])
                && profiles.is_none_or(|mask| self.res_profiles[r as usize] & mask != 0)
                && rest.iter().all(|f| f.find(self.store.search_text(r)).is_some())
                && anywhere.iter().skip(terms.is_empty() as usize).all(|t| self.store.says(r, t.as_bytes()))
        });
        // The palette is for jumping: exact names first, then by place in the hierarchy
        // (a substation before the nodes in it), names starting with the text ahead of the rest, then by name.
        let mut exact = 0;
        if view == ViewId::Quick && !terms.is_empty() && hits.len() <= 50_000 {
            if self.class_level.is_empty() {
                self.class_level = self.class_levels();
            }
            let (typed, first) = (typed.as_bytes(), first.as_bytes());
            hits.sort_by_cached_key(|&r| {
                let text = self.store.search_text(r);
                let name = &text[..text.iter().position(|&b| b == 0x1f || b == b'\n').unwrap_or(text.len())];
                // Hits on the name before hits on the description or mRID only.
                let on_name = |t: &String| memchr::memmem::find(name, t.as_bytes()).is_some();
                let tier = if name == typed {
                    0
                } else if terms.iter().all(on_name) {
                    1
                } else {
                    2
                };
                let prefix = if name.starts_with(typed) {
                    0
                } else if name.starts_with(first) {
                    1
                } else {
                    2
                };
                (tier, self.standing(r), prefix, name.to_vec())
            });
            exact = hits.iter().take_while(|&&r| self.store.search_text(r).split(|&b| b == 0x1f || b == b'\n').next() == Some(typed)).count();
        }
        // The palette also finds the standard's classes and attributes by name; a class filter asks for objects only.
        // They follow the objects named exactly as typed: `t1` is a transformer first and an attribute of many controllers second.
        let defs = if view == ViewId::Quick && class_parts.is_empty() { self.definitions(&terms) } else { Vec::new() };
        let total = defs.len() + hits.len();
        let row = |node| Row { node, depth: 0, open: false, kids: 0 };
        let objects = |part: &[u32]| part.iter().map(|&r| row(Node::Res(r))).collect::<Vec<_>>();
        let (named, others) = hits.split_at(exact);
        self.views[view as usize] = [objects(named), defs.into_iter().map(row).collect(), objects(others)].concat();
        SearchOut { total, micros: clock.elapsed().as_micros() as u64 }
    }

    /// The schema's classes and attributes whose name contains every term, the best
    /// few: a name or attribute name that is a term, then one starting with a term,
    /// classes before attributes. The schema tab lists all of them.
    ///
    /// Classes the model has objects of but the schema does not know are found the same way:
    /// they have no definition to go to, but a table.
    fn definitions(&self, terms: &[String]) -> Vec<Node> {
        if terms.is_empty() {
            return Vec::new();
        }
        let rank = |name: &str, prop: bool| {
            let name = name.to_ascii_lowercase();
            if !terms.iter().all(|t| name.contains(t.as_str())) {
                return None;
            }
            let own = name.rsplit('.').next().unwrap_or("");
            let tier = if terms.iter().any(|t| *t == name || t == own) {
                0
            } else if terms.iter().any(|t| name.starts_with(t.as_str()) || own.starts_with(t.as_str())) {
                1
            } else {
                2
            };
            Some((tier, prop, name))
        };
        let sc = self.schema.as_ref();
        let classes = sc.iter().flat_map(|sc| sc.classes.iter().enumerate()).filter_map(|(c, class)| Some((rank(&class.name, false)?, Node::SchemaClass(c as u32))));
        let props = sc
            .iter()
            .flat_map(|sc| sc.props.iter().enumerate().filter(|(_, p)| sc.classes[p.domain as usize].kind != ClassKind::Datatype))
            .filter_map(|(p, prop)| Some((rank(&prop.name, true)?, Node::SchemaProp(p as u32))));
        let undefined = self
            .by_class
            .iter()
            .enumerate()
            .filter(|(sym, objects)| !objects.is_empty() && sc.is_none_or(|sc| sc.class(&self.store.syms[*sym]).is_none()))
            .filter_map(|(sym, _)| Some((rank(local(&self.store.syms[sym]), false)?, Node::Class(sym as u32))));
        let mut found: Vec<_> = classes.chain(props).chain(undefined).collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found.truncate(DEFINITIONS_SHOWN);
        found.into_iter().map(|(_, node)| node).collect()
    }
}
