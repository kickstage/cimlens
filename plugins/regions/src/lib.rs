//! A part of the model as a model of its own: what belongs to one
//! geographical region, written as the files the model came in.
//!
//! What belongs is decided for substations, their voltage levels and bays,
//! for equipment and for nodes; everything else follows from those:
//!
//! - A substation is in when its region is the chosen one or a subregion of
//!   it; voltage levels, bays and the nodes in them go with their substation.
//! - Equipment goes with the substation it stands in. Equipment in a line, or
//!   in no container, is in when every node it connects to is in. Equipment
//!   that connects a node inside with one outside is a tie: left out, or kept
//!   together with the nodes it ends on outside and the substations those
//!   stand in.
//! - What describes a kept object comes along: terminals, transformer ends,
//!   limits, measurements, state values and so on, as long as it does not
//!   also point at something that was left out.
//! - What a kept object needs comes along too: base voltages, regions, lines,
//!   limit types, curves with their points.

use cimlens::names::file_name;
use cimlens::parse::{EXT, NONE, REF, SYM_MASK};
use cimlens::plugin::{session, Context, Exporter, File, Host, Param, Plugin};
use cimlens::source::Values;
use cimlens::store::Store;
use cimlens::view::{local, Session};
use serde::Serialize;
use serde_json::Value;
use std::io::{self, Write};
use std::path::Path;

/// The region export as a plugin: one of the standard plugins of CIMlens, always there.
pub struct Regions;

/// How the choice of what to do with ties reads where the export is asked for by a form.
const KEEP_TIES: &str = "Keep them, with what they end on outside";

impl Plugin for Regions {
    fn id(&self) -> &str {
        "regions"
    }

    fn title(&self) -> &str {
        "Region Export"
    }

    fn register(&self, host: &mut Host) {
        host.exporter(Region);
    }

    /// What the dialog asks: the regions there are (`regions`), what exporting one would write (`preview`), and the
    /// export itself, of one region (`export`) or of each into a folder of its own (`split`), into the folder `path`.
    fn call(&self, cx: &Context, method: &str, payload: Value) -> Result<Value, String> {
        let s = session(cx)?;
        let region = || payload.get("res").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|&r| (r as usize) < s.store.resource_count()).ok_or("res is needed");
        let flag = |name: &str| payload.get(name).and_then(Value::as_bool).unwrap_or(false);
        let path = || payload.get("path").and_then(Value::as_str).map(Path::new).ok_or("path is needed");
        let told = |value: Result<Value, serde_json::Error>| value.map_err(|e| e.to_string());
        match method {
            "regions" => told(serde_json::to_value(regions(s))),
            "preview" => told(serde_json::to_value(select(&s.store, region()?, flag("ties")).counts)),
            "export" => told(serde_json::to_value(export(&s.store, region()?, flag("ties"), path()?).map_err(|e| format!("{}: {e}", path().unwrap().display()))?)),
            "split" => told(serde_json::to_value(split(s, flag("whole"), flag("ties"), path()?).map_err(|e| format!("{}: {e}", path().unwrap().display()))?)),
            other => Err(format!("Region Export has nothing called {other}")),
        }
    }
}

/// One region as files, for where the export is asked for without the dialog: by name, as a form or another program gives it.
struct Region;

impl Exporter for Region {
    fn id(&self) -> &str {
        "region"
    }

    fn title(&self) -> &str {
        "Region…"
    }

    fn params(&self) -> Vec<Param> {
        vec![Param::text("region", "Region or subregion, by name", ""), Param::choice("ties", "Equipment that connects the region with what lies outside", &["Leave it out", KEEP_TIES])]
    }

    fn export(&self, cx: &Context, values: &Values) -> Result<Vec<File>, String> {
        let s = session(cx)?;
        let name = values.get("region").map(|v| v.trim()).filter(|v| !v.is_empty()).ok_or("Which region is to be exported?")?;
        let all = regions(s);
        let region = all.iter().find(|r| r.name == name).or_else(|| all.iter().find(|r| r.name.eq_ignore_ascii_case(name))).ok_or_else(|| format!("There is no region called {name}"))?;
        // The files are written as the model's own are, which is to a folder; from there they are handed on.
        let dir = std::env::temp_dir().join(format!("cimlens-region-{}-{}", std::process::id(), region.res));
        let written = export(&s.store, region.res, values.get("ties").is_some_and(|v| v == KEEP_TIES), &dir)
            .and_then(|out| out.files.iter().map(|(file, _)| Ok(File { name: file.clone(), data: std::fs::read(dir.join(file))? })).collect::<io::Result<Vec<File>>>());
        let _ = std::fs::remove_dir_all(&dir);
        written.map_err(|e| e.to_string())
    }
}

const GEO: &str = "GeographicalRegion";
const SUB: &str = "SubGeographicalRegion";

#[derive(Serialize)]
pub struct RegionOut {
    pub res: u32,
    pub name: String,
    /// "GeographicalRegion" or "SubGeographicalRegion".
    pub kind: String,
    /// The region a subregion is part of.
    pub parent: Option<u32>,
    pub substations: usize,
}

#[derive(Serialize, Default, Clone, Debug, PartialEq)]
pub struct Counts {
    pub objects: usize,
    pub substations: usize,
    /// Equipment that connects the region with what lies outside.
    pub ties: usize,
    /// References of kept objects to objects that were left out.
    pub dangling: usize,
}

pub struct Selection {
    pub keep: Vec<bool>,
    pub counts: Counts,
}

#[derive(Serialize, Debug)]
pub struct ExportOut {
    pub counts: Counts,
    /// The files written, each with the number of objects in it.
    pub files: Vec<(String, usize)>,
}

#[derive(Serialize, Debug)]
pub struct SplitOut {
    /// The folders written, each with the number of objects in it.
    pub regions: Vec<(String, usize)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Other,
    Container,
    Equipment,
    Node,
}

fn class(st: &Store, res: u32) -> &str {
    local(&st.syms[st.class(res) as usize])
}

/// Per symbol: whether it is the attribute with this name.
fn attr(st: &Store, name: &str) -> Vec<bool> {
    st.syms.iter().map(|s| local(s) == name).collect()
}

/// The objects `res` points to, with the attribute that does.
fn refs(st: &Store, res: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
    st.fragments(res).iter().flat_map(move |&fi| st.frag_props(fi)).filter_map(move |pi| {
        let p = &st.props[pi];
        (p.pred & REF != 0 && p.pred & EXT == 0 && st.targets[pi] != NONE).then(|| (p.pred & SYM_MASK, st.targets[pi]))
    })
}

fn target(st: &Store, res: u32, of: &[bool]) -> Option<u32> {
    refs(st, res).find(|&(sym, _)| of[sym as usize]).map(|(_, t)| t)
}

/// The regions of the model: each geographical region followed by its subregions.
pub fn regions(s: &Session) -> Vec<RegionOut> {
    let st = &s.store;
    let (sub_region, station_region) = (attr(st, "SubGeographicalRegion.Region"), attr(st, "Substation.Region"));
    let mut stations = vec![0usize; st.resource_count()];
    let mut geos = Vec::new();
    let mut subs = Vec::new();
    for res in 0..st.resource_count() as u32 {
        match class(st, res) {
            "Substation" => {
                if let Some(sub) = target(st, res, &station_region) {
                    stations[sub as usize] += 1;
                }
            }
            GEO => geos.push(res),
            SUB => subs.push((target(st, res, &sub_region), res)),
            _ => {}
        }
    }
    let out = |res: u32, kind: &str, parent, substations| RegionOut { res, name: s.label(res), kind: kind.to_string(), parent, substations };
    let mut list = Vec::new();
    geos.sort_by_cached_key(|&g| s.label(g).to_lowercase());
    subs.sort_by_cached_key(|&(_, r)| s.label(r).to_lowercase());
    for &geo in &geos {
        let own: Vec<u32> = subs.iter().filter(|(parent, _)| *parent == Some(geo)).map(|&(_, r)| r).collect();
        list.push(out(geo, GEO, None, own.iter().map(|&r| stations[r as usize]).sum()));
        list.extend(own.iter().map(|&r| out(r, SUB, Some(geo), stations[r as usize])));
    }
    // Subregions of no region the model has.
    list.extend(subs.iter().filter(|(parent, _)| parent.is_none_or(|p| !geos.contains(&p))).map(|&(_, r)| out(r, SUB, None, stations[r as usize])));
    list
}

/// What of the model belongs to `region`, a geographical region or a subregion.
pub fn select(st: &Store, region: u32, ties: bool) -> Selection {
    let n = st.resource_count();
    let sub_region = attr(st, "SubGeographicalRegion.Region");
    let station_region = attr(st, "Substation.Region");
    let level_station = attr(st, "VoltageLevel.Substation");
    let bay_level = attr(st, "Bay.VoltageLevel");
    let line_region = attr(st, "Line.Region");
    let eq_container = attr(st, "Equipment.EquipmentContainer");
    let node_container: Vec<bool> = st.syms.iter().map(|s| local(s).ends_with(".ConnectivityNodeContainer")).collect();
    let term_eq = attr(st, "Terminal.ConductingEquipment");
    let term_cn = attr(st, "Terminal.ConnectivityNode");
    let term_tn = attr(st, "Terminal.TopologicalNode");
    let cn_tn = attr(st, "ConnectivityNode.TopologicalNode");

    let mut subs = vec![false; n];
    if class(st, region) == SUB {
        subs[region as usize] = true;
    } else {
        (0..n as u32).filter(|&r| class(st, r) == SUB && target(st, r, &sub_region) == Some(region)).for_each(|r| subs[r as usize] = true);
    }

    // What kind each object is, and which terminals there are.
    let mut kind = vec![Kind::Other; n];
    let mut terminals = Vec::new();
    for res in 0..n as u32 {
        kind[res as usize] = match class(st, res) {
            "Substation" | "VoltageLevel" | "Bay" => Kind::Container,
            "ConnectivityNode" | "TopologicalNode" => Kind::Node,
            "Terminal" => {
                terminals.push(res);
                Kind::Other
            }
            _ if st.fragments(res).iter().flat_map(|&fi| st.frag_props(fi)).any(|pi| eq_container[(st.props[pi].pred & SYM_MASK) as usize]) => Kind::Equipment,
            _ => Kind::Other,
        };
    }
    // The nodes each piece of equipment connects to.
    let mut ends: Vec<(u32, u32)> = Vec::new();
    for &t in &terminals {
        let Some(eq) = target(st, t, &term_eq) else { continue };
        if kind[eq as usize] == Kind::Other {
            kind[eq as usize] = Kind::Equipment;
        }
        ends.extend([&term_cn, &term_tn].into_iter().filter_map(|of| target(st, t, of)).filter(|&node| kind[node as usize] == Kind::Node).map(|node| (eq, node)));
    }
    ends.sort_unstable();
    ends.dedup();

    // Substations of the region, and what stands in them.
    let mut keep = vec![false; n];
    let of_kind = |kind: &[Kind], k: Kind, name: &'static str| (0..n as u32).filter(move |&r| kind[r as usize] == k && (name.is_empty() || class(st, r) == name)).collect::<Vec<_>>();
    let mut substations = 0;
    for r in of_kind(&kind, Kind::Container, "Substation") {
        keep[r as usize] = target(st, r, &station_region).is_some_and(|s| subs[s as usize]);
        substations += keep[r as usize] as usize;
    }
    for (name, parent) in [("VoltageLevel", &level_station), ("Bay", &bay_level)] {
        for r in of_kind(&kind, Kind::Container, name) {
            keep[r as usize] = target(st, r, parent).is_some_and(|p| keep[p as usize]);
        }
    }

    // Nodes: with their substation; in a line with a region, by that region; otherwise by what connects to them.
    const PENDING: u8 = 0;
    const IN: u8 = 1;
    const OUT: u8 = 2;
    let in_region = |container: u32| target(st, container, &line_region).map(|r| subs[r as usize]);
    let mut state = vec![PENDING; n];
    for r in of_kind(&kind, Kind::Node, "") {
        state[r as usize] = match target(st, r, &node_container) {
            Some(c) if kind[c as usize] == Kind::Container => {
                if keep[c as usize] {
                    IN
                } else {
                    OUT
                }
            }
            Some(c) => in_region(c).map_or(PENDING, |inside| if inside { IN } else { OUT }),
            None => PENDING,
        };
    }
    // Equipment whose nodes are all on one side takes its undecided nodes to that side, until nothing moves.
    loop {
        let mut moved = false;
        for group in ends.chunk_by(|a, b| a.0 == b.0) {
            let has = |s: u8| group.iter().any(|&(_, node)| state[node as usize] == s);
            let side = match (has(IN), has(OUT)) {
                (true, false) => IN,
                (false, true) => OUT,
                _ => continue,
            };
            for &(_, node) in group {
                if state[node as usize] == PENDING {
                    state[node as usize] = side;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    for r in of_kind(&kind, Kind::Node, "") {
        keep[r as usize] = state[r as usize] == IN;
    }

    // Equipment: a tie where it connects both sides; otherwise with its substation, or with its nodes.
    let mut tie = Vec::new();
    for eq in of_kind(&kind, Kind::Equipment, "") {
        let from = ends.partition_point(|&(e, _)| e < eq);
        let nodes = &ends[from..from + ends[from..].partition_point(|&(e, _)| e == eq)];
        let has = |s: u8| nodes.iter().any(|&(_, node)| state[node as usize] == s);
        let container = target(st, eq, &eq_container);
        keep[eq as usize] = if has(IN) && has(OUT) {
            tie.push(eq);
            false
        } else if let Some(c) = container.filter(|&c| kind[c as usize] == Kind::Container) {
            keep[c as usize]
        } else if !nodes.is_empty() {
            has(IN)
        } else {
            container.and_then(in_region).unwrap_or(false)
        };
    }
    if ties {
        // A tie comes with the nodes it ends on outside, and those with where they stand.
        for &eq in &tie {
            keep[eq as usize] = true;
            let from = ends.partition_point(|&(e, _)| e < eq);
            for &(_, node) in ends[from..].iter().take_while(|&&(e, _)| e == eq) {
                let mut far = vec![node];
                far.extend(target(st, node, &cn_tn));
                for node in far {
                    keep[node as usize] = true;
                    let mut at = target(st, node, &node_container);
                    while let Some(c) = at.filter(|&c| kind[c as usize] == Kind::Container && !keep[c as usize]) {
                        keep[c as usize] = true;
                        at = target(st, c, &bay_level).or(target(st, c, &level_station));
                    }
                }
            }
        }
    }

    // What describes a kept object comes along, unless it also points at something left out.
    let mut blocked: Vec<Option<bool>> = vec![None; n];
    let mut is_blocked = |keep: &[bool], r: u32| *blocked[r as usize].get_or_insert_with(|| refs(st, r).any(|(_, t)| kind[t as usize] != Kind::Other && !keep[t as usize]));
    let mut queue: Vec<u32> = (0..n as u32).filter(|&r| keep[r as usize]).collect();
    let mut core = queue.clone();
    while let Some(k) = queue.pop() {
        for inc in st.incoming(k) {
            let r = st.frag_res[inc.frag as usize];
            if !keep[r as usize] && kind[r as usize] == Kind::Other && !is_blocked(&keep, r) {
                keep[r as usize] = true;
                queue.push(r);
                core.push(r);
            }
        }
    }
    // What a kept object needs comes along, and with it the points that make it up.
    let mut queue = core;
    while let Some(k) = queue.pop() {
        for (_, t) in refs(st, k) {
            if !keep[t as usize] && kind[t as usize] == Kind::Other && !is_blocked(&keep, t) {
                keep[t as usize] = true;
                queue.push(t);
                for inc in st.incoming(t) {
                    let r = st.frag_res[inc.frag as usize];
                    let name = class(st, r);
                    if !keep[r as usize] && kind[r as usize] == Kind::Other && (name.ends_with("Point") || name.ends_with("Data")) && !is_blocked(&keep, r) {
                        keep[r as usize] = true;
                        queue.push(r);
                    }
                }
            }
        }
    }

    let objects = keep.iter().filter(|&&k| k).count();
    let dangling = (0..n as u32).filter(|&r| keep[r as usize]).map(|r| refs(st, r).filter(|&(_, t)| !keep[t as usize]).count()).sum();
    // Every file says what model it is.
    (0..n as u32).filter(|&r| class(st, r).ends_with("Model")).for_each(|r| keep[r as usize] = true);
    Selection { keep, counts: Counts { objects, substations, ties: tie.len(), dangling } }
}

/// Write the kept objects into `dir`, as the files they came in: each element as it stands, edits in place.
pub fn write(st: &Store, keep: &[bool], dir: &Path) -> io::Result<Vec<(String, usize)>> {
    use rayon::prelude::*;
    std::fs::create_dir_all(dir)?;
    let mut by_file: Vec<Vec<u32>> = vec![Vec::new(); st.graphs.len()];
    for (fi, frag) in st.frags.iter().enumerate() {
        by_file[frag.graph as usize].push(fi as u32);
    }
    by_file
        .par_iter()
        .enumerate()
        .map(|(file, frags)| {
            let name = file_name(&st.graphs[file].name).to_string();
            let Some(data) = st.graphs[file].text() else {
                // A graph that was put together is written afresh, with what is kept.
                let written = frags.iter().filter(|&&fi| keep[st.frag_res[fi as usize] as usize]).count();
                std::fs::write(dir.join(&name), cimlens::codec::write::graph(st, file, &|res| keep[res as usize]))?;
                return Ok((name, written));
            };
            // The file's own objects in the order they stand in, with what changed in place; then what was added.
            let Some(mut text) = cimlens::codec::text::Text::new(st, file, cimlens::codec::write::Mode::Now) else {
                std::fs::write(dir.join(&name), data)?;
                return Ok((name, frags.len()));
            };
            let mut elements: Vec<(usize, u32)> = frags.iter().map(|&fi| (text.range(&st.frags[fi as usize]).map_or(usize::MAX, |r| r.0), fi)).collect();
            elements.sort_unstable();
            // An element begins with the white space it stands indented by.
            let line = |start: usize| start - data[..start].iter().rev().take_while(|&&b| b == b' ' || b == b'\t').count();
            let mut body = Vec::new();
            let (mut written, mut end) = (0, 0);
            for &(start, fi) in &elements {
                // An object written inside another went out with it.
                if start < end || !keep[st.frag_res[fi as usize] as usize] {
                    continue;
                }
                let Some((at, bytes)) = text.element(fi as usize) else { continue };
                match at {
                    Some(at) => {
                        body.extend_from_slice(&data[line(at)..at]);
                        body.extend_from_slice(&bytes);
                        end = text.range(&st.frags[fi as usize]).map_or(end, |r| r.1);
                    }
                    None => {
                        let indent = text.indent.clone();
                        for row in bytes.split(|&b| b == b'\n') {
                            body.extend_from_slice(indent.as_bytes());
                            body.extend_from_slice(row);
                            body.push(b'\n');
                        }
                        body.pop();
                    }
                }
                body.push(b'\n');
                written += 1;
            }
            let mut w = io::BufWriter::new(std::fs::File::create(dir.join(&name))?);
            // Up to the first object: the declaration and the root element with its namespaces.
            w.write_all(&text.head())?;
            match elements.first().filter(|e| e.0 != usize::MAX) {
                Some(&(start, _)) => w.write_all(&data[text.body_start()..line(start)])?,
                None => w.write_all(b"\n")?,
            }
            w.write_all(&body)?;
            // The root's own name, as the file wrote it, closes the document.
            let close = text.close();
            w.write_all(close)?;
            if !close.ends_with(b"\n") {
                w.write_all(b"\n")?;
            }
            w.flush()?;
            Ok((name, written))
        })
        .collect()
}

/// Write what belongs to `region` into `dir`.
pub fn export(st: &Store, region: u32, ties: bool, dir: &Path) -> io::Result<ExportOut> {
    let selection = select(st, region, ties);
    Ok(ExportOut { files: write(st, &selection.keep, dir)?, counts: selection.counts })
}

/// Write every region that has substations into a folder of its own in `dir`:
/// the subregions, or with `whole` the geographical regions.
pub fn split(s: &Session, whole: bool, ties: bool, dir: &Path) -> io::Result<SplitOut> {
    use rayon::prelude::*;
    let mut names: Vec<String> = Vec::new();
    let mut parts = Vec::new();
    for region in regions(s).into_iter().filter(|r| r.substations > 0 && (r.kind == GEO) == whole) {
        let clean: String = region.name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
        let clean = if clean.trim().is_empty() { "Region" } else { clean.trim() };
        let mut name = clean.to_string();
        let mut n = 2;
        while names.iter().any(|taken| taken.eq_ignore_ascii_case(&name)) {
            name = format!("{clean} {n}");
            n += 1;
        }
        names.push(name.clone());
        parts.push((name, region.res));
    }
    let regions = parts
        .into_par_iter()
        .map(|(name, res)| {
            let selection = select(&s.store, res, ties);
            write(&s.store, &selection.keep, &dir.join(&name))?;
            Ok((name, selection.counts.objects))
        })
        .collect::<io::Result<_>>()?;
    Ok(SplitOut { regions })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cimlens_cimxml::fixtures::store;

    const HEAD: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
"##;

    /// Two substations, one in each subregion, joined by a line; the east one has a breaker and a load.
    fn model() -> String {
        let mut body = String::from(
            r##"  <cim:GeographicalRegion rdf:ID="_g"><cim:IdentifiedObject.name>G</cim:IdentifiedObject.name></cim:GeographicalRegion>
  <cim:BaseVoltage rdf:ID="_bv"><cim:BaseVoltage.nominalVoltage>380</cim:BaseVoltage.nominalVoltage></cim:BaseVoltage>
  <cim:Line rdf:ID="_line"><cim:IdentifiedObject.name>L</cim:IdentifiedObject.name></cim:Line>
  <cim:ACLineSegment rdf:ID="_seg"><cim:Equipment.EquipmentContainer rdf:resource="#_line"/><cim:ConductingEquipment.BaseVoltage rdf:resource="#_bv"/></cim:ACLineSegment>
  <cim:Terminal rdf:ID="_seg_t1"><cim:Terminal.ConductingEquipment rdf:resource="#_seg"/><cim:Terminal.ConnectivityNode rdf:resource="#_east_n"/></cim:Terminal>
  <cim:Terminal rdf:ID="_seg_t2"><cim:Terminal.ConductingEquipment rdf:resource="#_seg"/><cim:Terminal.ConnectivityNode rdf:resource="#_west_n"/></cim:Terminal>
  <cim:TopologicalIsland rdf:ID="_island"><cim:TopologicalIsland.Nodes rdf:resource="#_east_n"/><cim:TopologicalIsland.Nodes rdf:resource="#_west_n"/></cim:TopologicalIsland>
"##,
        );
        for side in ["east", "west"] {
            body.push_str(&format!(
                r##"  <cim:SubGeographicalRegion rdf:ID="_{side}"><cim:IdentifiedObject.name>{side}</cim:IdentifiedObject.name><cim:SubGeographicalRegion.Region rdf:resource="#_g"/></cim:SubGeographicalRegion>
  <cim:Substation rdf:ID="_{side}_s"><cim:Substation.Region rdf:resource="#_{side}"/></cim:Substation>
  <cim:VoltageLevel rdf:ID="_{side}_v"><cim:VoltageLevel.Substation rdf:resource="#_{side}_s"/><cim:VoltageLevel.BaseVoltage rdf:resource="#_bv"/></cim:VoltageLevel>
  <cim:ConnectivityNode rdf:ID="_{side}_n"><cim:ConnectivityNode.ConnectivityNodeContainer rdf:resource="#_{side}_v"/></cim:ConnectivityNode>
  <cim:Breaker rdf:ID="_{side}_b"><cim:Equipment.EquipmentContainer rdf:resource="#_{side}_v"/></cim:Breaker>
  <cim:Terminal rdf:ID="_{side}_b_t"><cim:Terminal.ConductingEquipment rdf:resource="#_{side}_b"/><cim:Terminal.ConnectivityNode rdf:resource="#_{side}_n"/></cim:Terminal>
"##
            ));
        }
        format!("{HEAD}{body}</rdf:RDF>\n")
    }

    fn kept(st: &Store, keep: &[bool]) -> Vec<String> {
        let mut ids: Vec<String> = (0..st.resource_count() as u32).filter(|&r| keep[r as usize]).map(|r| String::from_utf8_lossy(st.id(r)).into_owned()).collect();
        ids.sort();
        ids
    }

    #[test]
    fn a_region_takes_what_stands_in_it_and_ties_on_request() {
        let ssh = format!("{HEAD}  <cim:Breaker rdf:about=\"#_east_b\"><cim:Switch.open>true</cim:Switch.open></cim:Breaker>\n  <cim:Breaker rdf:about=\"#_west_b\"><cim:Switch.open>false</cim:Switch.open></cim:Breaker>\n</rdf:RDF>\n");
        let st = store(&[("m_EQ.xml", &model()), ("m_SSH.xml", &ssh)]);
        let east = st.lookup(b"east").unwrap();

        let alone = select(&st, east, false);
        assert_eq!(kept(&st, &alone.keep), ["bv", "east", "east_b", "east_b_t", "east_n", "east_s", "east_v", "g"]);
        assert_eq!(alone.counts, Counts { objects: 8, substations: 1, ties: 1, dangling: 0 });

        // The tie brings its line, its terminals and the node it ends on in the west, with where that stands.
        // The island comes along because every node it names is kept now.
        let tied = select(&st, east, true);
        assert_eq!(kept(&st, &tied.keep), ["bv", "east", "east_b", "east_b_t", "east_n", "east_s", "east_v", "g", "island", "line", "seg", "seg_t1", "seg_t2", "west", "west_n", "west_s", "west_v"]);
        assert_eq!(tied.counts.dangling, 0);

        // The whole region is the whole model, the island included.
        let all = select(&st, st.lookup(b"g").unwrap(), false);
        assert_eq!((all.counts.objects, all.counts.ties), (st.resource_count(), 0));

        // The files written load again as a model with just those objects.
        let dir = std::env::temp_dir().join(format!("cimlens-partition-{}", std::process::id()));
        let out = export(&st, east, false, &dir).unwrap();
        assert_eq!(out.files, [("m_EQ.xml".to_string(), 8), ("m_SSH.xml".to_string(), 1)]);
        let eq = std::fs::read_to_string(dir.join("m_EQ.xml")).unwrap();
        let ssh = std::fs::read_to_string(dir.join("m_SSH.xml")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(eq.starts_with(HEAD) && eq.ends_with("</rdf:RDF>\n"));
        let again = store(&[("m_EQ.xml", &eq), ("m_SSH.xml", &ssh)]);
        assert_eq!(kept(&again, &vec![true; again.resource_count()]), kept(&st, &alone.keep));
        assert_eq!(again.dangling(), 0);
        assert_eq!(again.literal(again.lookup(b"east_b").unwrap(), "Switch.open").as_deref(), Some("true"));
    }
}
