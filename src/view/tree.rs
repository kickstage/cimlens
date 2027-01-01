//! The lists on screen: their rows, and nodes opened, closed and revealed.

use super::*;

impl Session {
    fn raw_name(&self, res: u32) -> Option<&[u8]> {
        for &fi in self.store.fragments(res) {
            for pi in self.store.frag_props(fi) {
                let p = &self.store.props[pi];
                if p.pred & REF == 0 && self.is_name[(p.pred & SYM_MASK) as usize] {
                    return Some(self.store.text(pi));
                }
            }
        }
        None
    }

    pub(super) fn sort_by_name(&self, v: &mut [u32]) {
        v.sort_by_cached_key(|&r| self.raw_name(r).unwrap_or_else(|| self.store.id(r)).to_ascii_lowercase());
    }

    /// Objects contained in `res`, ordered by class then name.
    pub(super) fn contained(&self, res: u32) -> Vec<u32> {
        let mut v: Vec<u32> = self.store.incoming(res).iter().filter(|i| self.contains[i.pred as usize]).map(|i| self.store.frag_res[i.frag as usize]).collect();
        v.sort_unstable();
        v.dedup();
        v.sort_by_cached_key(|&r| (self.class_name(r).to_string(), self.raw_name(r).unwrap_or_else(|| self.store.id(r)).to_ascii_lowercase()));
        v
    }

    pub(super) fn hierarchy_row(&self, res: u32, depth: u8) -> Row {
        let kids = self.store.incoming(res).iter().filter(|i| self.contains[i.pred as usize]).count() as u32;
        Row { node: Node::Res(res), depth, open: false, kids }
    }

    pub fn rows(&self, view: ViewId, offset: usize, limit: usize) -> RowsOut {
        let all = &self.views[view as usize];
        let from = offset.min(all.len());
        let to = (from + limit).min(all.len());
        let rows = all[from..to]
            .iter()
            .map(|row| match row.node {
                Node::Class(c) => RowOut {
                    depth: row.depth,
                    label: local(&self.store.syms[c as usize]).to_string(),
                    // Among the palette's results it says what it is, as a class of the schema does.
                    tag: if view == ViewId::Quick { "class".to_string() } else { String::new() },
                    kids: row.kids,
                    open: row.open,
                    res: None,
                    path: match self.by_class[c as usize].len() {
                        n if view == ViewId::Quick => format!("{} {}", grouped(n as u64), if n == 1 { "object" } else { "objects" }),
                        _ => String::new(),
                    },
                    def: None,
                    level: None,
                    mark: self.mark(&self.store.syms[c as usize]),
                },
                Node::Package(p) => RowOut {
                    depth: row.depth,
                    label: self.packages[p as usize].0.clone(),
                    tag: String::new(),
                    kids: row.kids,
                    open: row.open,
                    res: None,
                    path: String::new(),
                    def: None,
                    level: None,
                    mark: None,
                },
                Node::Rule(g) => {
                    let (head, _, count) = &self.rule_groups[g as usize];
                    let problems = self.problems.as_ref().unwrap();
                    let info = problems.info(&problems.findings[*head as usize]);
                    RowOut {
                        depth: row.depth,
                        label: info.title.to_string(),
                        tag: String::new(),
                        kids: *count as u32,
                        open: row.open,
                        res: None,
                        path: String::new(),
                        def: None,
                        level: Some(info.level),
                        mark: None,
                    }
                }
                Node::Subject(g) => {
                    let (subject, items) = &self.subject_groups[g as usize];
                    let name = validate::subject_name(&self.store, self.schema.as_ref(), *subject);
                    RowOut {
                        depth: row.depth,
                        label: if name.is_empty() { "Model".to_string() } else { name.to_string() },
                        tag: String::new(),
                        kids: items.len() as u32,
                        open: row.open,
                        res: None,
                        path: String::new(),
                        def: None,
                        level: None,
                        mark: None,
                    }
                }
                Node::Finding(i) => {
                    let problems = self.problems.as_ref().unwrap();
                    let f = &problems.findings[i as usize];
                    let bound = f.res != NONE;
                    RowOut {
                        depth: row.depth,
                        label: if bound { self.label(f.res) } else { problems.notes[f.extra as usize].focus.clone() },
                        tag: if bound { self.class_name(f.res).to_string() } else { String::new() },
                        kids: 0,
                        open: false,
                        res: bound.then_some(f.res),
                        path: problems.message(&self.store, self.schema.as_ref(), &self.file_profiles, f),
                        def: None,
                        level: None,
                        mark: None,
                    }
                }
                Node::SchemaClass(c) => {
                    let class = &self.schema.as_ref().unwrap().classes[c as usize];
                    let n = self.instances(&class.iri);
                    RowOut {
                        depth: row.depth,
                        label: class.name.clone(),
                        tag: class.kind.label().to_string(),
                        kids: 0,
                        open: false,
                        res: None,
                        path: if n > 0 { format!("{} {}", grouped(n as u64), if n == 1 { "object" } else { "objects" }) } else { String::new() },
                        def: Some(class.iri.clone()),
                        level: None,
                        mark: self.schema.as_ref().unwrap().own_class(c).then_some("own"),
                    }
                }
                Node::SchemaProp(p) => {
                    let sc = self.schema.as_ref().unwrap();
                    let prop = &sc.props[p as usize];
                    RowOut {
                        depth: row.depth,
                        label: prop.name.clone(),
                        tag: if prop.assoc { "association".to_string() } else { "attribute".to_string() },
                        kids: 0,
                        open: false,
                        res: None,
                        path: sc.type_of(prop).0,
                        def: Some(prop.iri.clone()),
                        level: None,
                        mark: sc.own_prop(p).then_some("own"),
                    }
                }
                Node::Res(r) => RowOut {
                    depth: row.depth,
                    label: self.label(r),
                    tag: self.class_name(r).to_string(),
                    kids: row.kids,
                    open: row.open,
                    res: Some(r),
                    path: if matches!(view, ViewId::Search | ViewId::Quick) { self.path(r).iter().map(|&a| self.label(a)).collect::<Vec<_>>().join(" / ") } else { String::new() },
                    def: None,
                    level: None,
                    mark: self.mark(&self.store.syms[self.store.class(r) as usize]),
                },
            })
            .collect();
        RowsOut { total: all.len(), rows }
    }

    /// Expand or collapse the row at `index`; returns the new row count.
    pub fn toggle(&mut self, view: ViewId, index: usize) -> usize {
        let Some(&row) = self.views[view as usize].get(index) else {
            return self.views[view as usize].len();
        };
        if row.kids == 0 {
            return self.views[view as usize].len();
        }
        if row.open {
            let rows = &mut self.views[view as usize];
            let end = rows[index + 1..].iter().position(|r| r.depth <= row.depth).map_or(rows.len(), |p| index + 1 + p);
            rows.drain(index + 1..end);
            rows[index].open = false;
        } else {
            let depth = row.depth.saturating_add(1);
            let children: Vec<Row> = match (row.node, view) {
                (Node::Class(c), _) => self.by_class[c as usize].iter().map(|&r| Row { node: Node::Res(r), depth, open: false, kids: 0 }).collect(),
                (Node::Res(r), ViewId::Hierarchy) => self.contained(r).into_iter().map(|c| self.hierarchy_row(c, depth)).collect(),
                (Node::Rule(g), _) => self.rule_groups[g as usize].1.clone().map(|s| Row { node: Node::Subject(s as u32), depth, open: false, kids: self.subject_groups[s].1.len() as u32 }).collect(),
                (Node::Subject(g), _) => self.subject_groups[g as usize].1.iter().map(|&i| Row { node: Node::Finding(i), depth, open: false, kids: 0 }).collect(),
                (Node::Package(p), _) => self.packages[p as usize].1.iter().map(|&c| Row { node: Node::SchemaClass(c), depth, open: false, kids: 0 }).collect(),
                _ => Vec::new(),
            };
            let rows = &mut self.views[view as usize];
            rows[index].open = true;
            rows.splice(index + 1..index + 1, children);
        }
        self.views[view as usize].len()
    }

    /// The container an object sits in, if it has one.
    fn parent(&self, res: u32) -> Option<u32> {
        for &fi in self.store.fragments(res) {
            for pi in self.store.frag_props(fi) {
                let p = &self.store.props[pi];
                if p.pred & REF != 0 && self.contains[(p.pred & SYM_MASK) as usize] && self.store.targets[pi] != NONE {
                    return Some(self.store.targets[pi]);
                }
            }
        }
        None
    }

    /// The level each class has in the hierarchy: the deepest any of its
    /// objects sits. A class none of whose objects has a container (lines in
    /// most exports) is placed one above the outermost class it contains, so
    /// that a line counts as equipment and not as a peer of the regions.
    pub(super) fn class_levels(&self) -> Vec<u8> {
        let st = &self.store;
        let mut level = vec![0u8; st.syms.len()];
        for r in 0..st.resource_count() as u32 {
            let class = st.class(r) as usize;
            level[class] = level[class].max(self.path(r).len() as u8);
        }
        let mut inner = vec![u8::MAX; st.syms.len()];
        for r in 0..st.resource_count() as u32 {
            if let Some(p) = self.parent(r) {
                let above = st.class(p) as usize;
                inner[above] = inner[above].min(level[st.class(r) as usize]);
            }
        }
        for (class, at) in level.iter_mut().enumerate() {
            if *at == 0 && inner[class] != u8::MAX {
                *at = inner[class].saturating_sub(1);
            }
        }
        level
    }

    /// How far `res` is from the containment hierarchy, then the level of its
    /// kind and how deep it sits itself. Objects in the hierarchy come first,
    /// outermost first; what only refers to them (tap changer controls)
    /// follows by the number of references to the nearest one. Anything
    /// further away is last, unless it has contents of its own and so is a
    /// root (a region, a line). The level goes by class before the object's
    /// own depth, so that what is attached to equipment outside every
    /// container does not pass for a substation.
    pub(super) fn standing(&self, res: u32) -> (u8, u8, u8) {
        const REACH: u8 = 4;
        let in_tree = |r: u32| self.parent(r).is_some();
        let mut seen = vec![res];
        let mut level = vec![res];
        for hops in 0..=REACH {
            let kind = |r: u32| self.class_level[self.store.class(r) as usize];
            if let Some((kind, depth)) = level.iter().filter(|&&r| in_tree(r)).map(|&r| (kind(r), self.path(r).len() as u8)).min() {
                return (hops, kind, depth);
            }
            let mut next = Vec::new();
            for &r in &level {
                for &fi in self.store.fragments(r) {
                    for pi in self.store.frag_props(fi) {
                        let t = self.store.targets[pi];
                        if self.store.props[pi].pred & REF != 0 && t != NONE && !seen.contains(&t) && seen.len() < 256 {
                            seen.push(t);
                            next.push(t);
                        }
                    }
                }
            }
            level = next;
        }
        if self.store.incoming(res).iter().any(|i| self.contains[i.pred as usize]) {
            (0, self.class_level[self.store.class(res) as usize], 0)
        } else {
            (u8::MAX, 0, 0)
        }
    }

    /// Containers above `res`, outermost first.
    pub(super) fn path(&self, res: u32) -> Vec<u32> {
        let mut up = Vec::new();
        let mut at = res;
        while let Some(p) = self.parent(at) {
            if p == res || up.contains(&p) || up.len() >= 32 {
                break;
            }
            up.push(p);
            at = p;
        }
        up.reverse();
        up
    }

    /// Expand the hierarchy down to `res` and return its row index, or `None`
    /// when the object is not part of the containment tree.
    pub fn reveal(&mut self, res: u32) -> Option<usize> {
        if res as usize >= self.store.resource_count() {
            return None;
        }
        let mut chain = self.path(res);
        chain.push(res);
        let v = ViewId::Hierarchy;
        let is = |row: &Row, r: u32| matches!(row.node, Node::Res(x) if x == r);
        let mut at = self.views[v as usize].iter().position(|row| row.depth == 0 && is(row, chain[0]))?;
        for (level, &next) in chain.iter().enumerate().skip(1) {
            if !self.views[v as usize][at].open {
                self.toggle(v, at);
            }
            let rows = &self.views[v as usize];
            let offset = rows[at + 1..].iter().take_while(|row| row.depth as usize >= level).position(|row| row.depth as usize == level && is(row, next))?;
            at += 1 + offset;
        }
        Some(at)
    }

    /// Everything below `res` in the containment hierarchy, as a bitmap over resources.
    pub(super) fn descendants(&self, res: u32) -> Vec<bool> {
        let mut inside = vec![false; self.store.resource_count()];
        let mut todo = vec![res];
        while let Some(r) = todo.pop() {
            for i in self.store.incoming(r).iter().filter(|i| self.contains[i.pred as usize]) {
                let child = self.store.frag_res[i.frag as usize];
                if !inside[child as usize] && child != res {
                    inside[child as usize] = true;
                    todo.push(child);
                }
            }
        }
        inside
    }

    /// Classes present in the model with their object counts, by name.
    pub fn classes(&self) -> Vec<ClassOut> {
        let mut counts = std::collections::BTreeMap::<&str, usize>::new();
        for (c, members) in self.by_class.iter().enumerate().filter(|(_, m)| !m.is_empty()) {
            *counts.entry(local(&self.store.syms[c])).or_default() += members.len();
        }
        counts.into_iter().map(|(name, count)| ClassOut { name: name.to_string(), count }).collect()
    }
}
