//! How a plugin that is loaded while the application runs is described and
//! spoken to: the same on both sides of the boundary.

use crate::api::{Host, Menu, Needs, Plugin};
use crate::param::Param;
use crate::tables::{Built, Frag, Prop};
use serde::{Deserialize, Serialize};

/// The version of the interface (`wit/plugin.wit`). A plugin made for another major version is not loaded.
pub const API: &str = "0.1.0";

/// One thing a plugin brings.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Described {
    pub id: String,
    pub title: String,
    pub params: Vec<Param>,
    /// Commands: the menu the entry goes into, and what must be there for it to apply.
    pub menu: Menu,
    pub needs: Needs,
    /// Formats: what their files end in.
    pub extensions: Vec<String>,
}

/// What a plugin is and brings.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Description {
    pub api: String,
    pub id: String,
    pub title: String,
    pub sources: Vec<Described>,
    pub formats: Vec<Described>,
    pub exporters: Vec<Described>,
    pub checks: Vec<Described>,
    pub commands: Vec<Described>,
}

impl Description {
    /// Ask `plugin` what it brings and write it down; the things themselves come back with it.
    pub fn of(plugin: &dyn Plugin) -> (Description, Host) {
        let mut host = Host::default();
        plugin.register(&mut host);
        let d = Description {
            api: API.into(),
            id: plugin.id().into(),
            title: plugin.title().into(),
            sources: host.sources.iter().map(|s| Described { id: s.id().into(), title: s.title().into(), params: s.params(), ..Default::default() }).collect(),
            formats: host.formats.iter().map(|f| Described { id: f.id().into(), title: f.title().into(), extensions: f.extensions(), ..Default::default() }).collect(),
            exporters: host.exporters.iter().map(|e| Described { id: e.id().into(), title: e.title().into(), params: e.params(), ..Default::default() }).collect(),
            checks: host.checks.iter().map(|c| Described { id: c.id().into(), title: c.title().into(), params: c.params(), ..Default::default() }).collect(),
            commands: host.commands.iter().map(|c| Described { id: c.id().into(), title: c.title().into(), params: c.params(), menu: c.menu(), needs: c.needs(), ..Default::default() }).collect(),
        };
        (d, host)
    }
}

const PROP: usize = 16;
const FRAG: usize = 36;

impl Built {
    /// The tables of the graph as bytes: properties and objects, as `wit/plugin.wit` says.
    pub fn tables(&self) -> (Vec<u8>, Vec<u8>) {
        let mut props = Vec::with_capacity(self.props.len() * PROP);
        for p in &self.props {
            props.extend_from_slice(&p.pred.to_le_bytes());
            props.extend_from_slice(&p.len.to_le_bytes());
            props.extend_from_slice(&p.off.to_le_bytes());
        }
        let mut frags = Vec::with_capacity(self.frags.len() * FRAG);
        for f in &self.frags {
            frags.extend_from_slice(&f.id_off.to_le_bytes());
            frags.extend_from_slice(&f.id_hash.to_le_bytes());
            for n in [f.id_len, f.class, f.prop_start, f.prop_len, f.graph] {
                frags.extend_from_slice(&n.to_le_bytes());
            }
        }
        (frags, props)
    }

    /// A graph from its parts as they crossed the boundary. It is checked: nothing in it is believed unseen.
    pub fn from_tables(name: String, values: Vec<u8>, syms: Vec<String>, frags: &[u8], props: &[u8]) -> Result<Built, String> {
        if !frags.len().is_multiple_of(FRAG) || !props.len().is_multiple_of(PROP) {
            return Err(format!("{name}: the graph is damaged (its tables are cut off)"));
        }
        let u32_at = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let u64_at = |b: &[u8], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        let props: Vec<Prop> = props.as_chunks::<PROP>().0.iter().map(|b| Prop { pred: u32_at(b, 0), len: u32_at(b, 4), off: u64_at(b, 8) }).collect();
        let frags: Vec<Frag> = frags
            .as_chunks::<FRAG>()
            .0
            .iter()
            .map(|b| Frag { id_off: u64_at(b, 0), id_hash: u64_at(b, 8), id_len: u32_at(b, 16), class: u32_at(b, 20), prop_start: u32_at(b, 24), prop_len: u32_at(b, 28), graph: u32_at(b, 32) })
            .collect();
        let mut built = Built { name, values, syms, frags, props };
        // The hash of an identifier is this side's own: the two sides of the boundary need not hash alike.
        for f in &mut built.frags {
            let id = f.id_off.checked_add(f.id_len as u64).and_then(|end| built.values.get(f.id_off as usize..end as usize));
            f.id_hash = crate::tables::id_hash(id.unwrap_or_default());
        }
        built.check()?;
        Ok(built)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::GraphBuilder;

    #[test]
    fn a_graph_crosses_as_bytes_and_is_checked() {
        let mut b = GraphBuilder::new("made_EQ.xml");
        let (line, name) = (b.sym("x#Line"), b.sym("x#name"));
        b.object(line, "l1");
        b.literal(name, "North");
        let built = b.finish();
        let (frags, props) = built.tables();
        assert_eq!(Built::from_tables(built.name.clone(), built.values.clone(), built.syms.clone(), &frags, &props).as_ref(), Ok(&built));
        assert!(Built::from_tables("x".into(), built.values.clone(), built.syms.clone(), &frags[1..], &props).is_err());
        assert!(Built::from_tables("x".into(), Vec::new(), built.syms.clone(), &frags, &props).is_err());
    }
}
