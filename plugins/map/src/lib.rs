//! The model on a map.
//!
//! The geographical location profile gives a power system resource a
//! `Location` with one `PositionPoint` (a place) or several (a route). Places
//! are gathered per substation. A line segment without a route of its own is
//! drawn straight between the places its terminals lead to, so that a model
//! that only locates its stations still shows a network.

use cimlens::parse::{EXT, NONE, REF, SYM_MASK};
use cimlens::plugin::{session, Context, Host, Plugin};
use cimlens::store::Store;
use cimlens::view::{local, Session};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// The map as a plugin: one of the standard plugins of CIMlens, always there.
pub struct Map;

impl Plugin for Map {
    fn id(&self) -> &str {
        "map"
    }

    fn title(&self) -> &str {
        "Map"
    }

    fn register(&self, host: &mut Host) {
        host.page("map", "Map");
    }

    /// What the view asks: the stations and lines that have a place (`geo`), or nothing where the model locates none.
    fn call(&self, cx: &Context, method: &str, _: Value) -> Result<Value, String> {
        match method {
            "geo" => serde_json::to_value(geo(session(cx)?)).map_err(|e| e.to_string()),
            other => Err(format!("Map has nothing called {other}")),
        }
    }
}

#[derive(Serialize)]
pub struct SiteOut {
    /// The substation, or the located object itself where it belongs to none.
    pub res: u32,
    pub name: String,
    pub class: String,
    /// Highest nominal voltage found there, 0 when unknown.
    pub kv: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Serialize)]
pub struct LineOut {
    pub res: u32,
    pub name: String,
    pub class: String,
    pub kv: f64,
    pub dc: bool,
    /// The route is the model's own; otherwise a straight link between the ends.
    pub routed: bool,
    /// An end has no place of its own and sits between its neighbours (a tee point, a boundary point).
    pub approx: bool,
    /// x and y in turn.
    pub pts: Vec<f64>,
}

#[derive(Serialize)]
pub struct GeoOut {
    /// All coordinates are within the bounds of longitude and latitude.
    pub geographic: bool,
    /// `CoordinateSystem.crsUrn` values the locations refer to.
    pub crs: Vec<String>,
    pub sites: Vec<SiteOut>,
    pub lines: Vec<LineOut>,
    pub locations: usize,
    /// Substations in the model, placed or not.
    pub substations: usize,
    /// Line segments in the model, and those that could not be drawn.
    pub segments: usize,
    pub segments_unplaced: usize,
}

const SEGMENTS: &[&str] = &["ACLineSegment", "DCLineSegment", "EquivalentBranch", "SeriesCompensator"];

/// The first local reference of `res` whose predicate is `name` ("VoltageLevel.Substation").
fn out(st: &Store, res: u32, name: &str) -> Option<u32> {
    st.fragments(res).iter().flat_map(|&fi| st.frag_props(fi)).find_map(|pi| {
        let p = &st.props[pi];
        let hit = p.pred & REF != 0 && p.pred & EXT == 0 && st.targets[pi] != NONE && local(&st.syms[(p.pred & SYM_MASK) as usize]) == name;
        hit.then(|| st.targets[pi])
    })
}

/// The objects referring to `res` through the predicate `name`.
fn inc<'a>(st: &'a Store, res: u32, name: &'a str) -> impl Iterator<Item = u32> + 'a {
    st.incoming(res).iter().filter(move |i| local(&st.syms[i.pred as usize]) == name).map(|i| st.frag_res[i.frag as usize])
}

fn class(st: &Store, res: u32) -> &str {
    local(&st.syms[st.class(res) as usize])
}

fn number(st: &Store, res: u32, suffix: &str) -> Option<f64> {
    st.literal(res, suffix)?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

fn nominal(st: &Store, res: u32, pred: &str) -> f64 {
    out(st, res, pred).and_then(|bv| number(st, bv, "BaseVoltage.nominalVoltage")).unwrap_or(0.0)
}

/// The substation an object belongs to, going up through bay and voltage level.
fn substation(st: &Store, mut res: u32) -> Option<u32> {
    for _ in 0..5 {
        res = match class(st, res) {
            "Substation" => return Some(res),
            "VoltageLevel" => out(st, res, "VoltageLevel.Substation")?,
            "Bay" => out(st, res, "Bay.VoltageLevel")?,
            "DCConverterUnit" => out(st, res, "DCConverterUnit.Substation")?,
            "Line" | "DCLine" => return None,
            _ => out(st, res, "Equipment.EquipmentContainer")?,
        };
    }
    None
}

/// Where a terminal of a line segment ends: the substation, or failing that the node itself.
fn end_of(st: &Store, terminal: u32) -> Option<u32> {
    const NODES: &[(&str, &str)] = &[
        ("Terminal.ConnectivityNode", "ConnectivityNode.ConnectivityNodeContainer"),
        ("Terminal.TopologicalNode", "TopologicalNode.ConnectivityNodeContainer"),
        ("DCBaseTerminal.DCNode", "DCNode.DCEquipmentContainer"),
        ("DCBaseTerminal.DCTopologicalNode", "DCTopologicalNode.DCEquipmentContainer"),
    ];
    let mut node = None;
    for (to_node, to_container) in NODES {
        let Some(n) = out(st, terminal, to_node) else { continue };
        if let Some(sub) = out(st, n, to_container).and_then(|c| substation(st, c)) {
            return Some(sub);
        }
        node.get_or_insert(n);
    }
    node
}

/// Sites and lines of the loaded model, or `None` when it has no locations.
pub fn geo(s: &Session) -> Option<GeoOut> {
    let st = &s.store;
    // 1 location, 2 line segment, 3 substation.
    let kind: Vec<u8> = st
        .syms
        .iter()
        .map(|iri| match local(iri) {
            "Location" => 1,
            "Substation" => 3,
            name if SEGMENTS.contains(&name) => 2,
            _ => 0,
        })
        .collect();
    let kind = &kind;
    let all = 0..st.resource_count() as u32;
    let of_kind = |k: u8| all.clone().filter(move |&r| kind[st.class(r) as usize] == k);

    struct Place {
        sum: (f64, f64),
        n: u32,
        /// The substation's own location wins over those of its voltage levels.
        own: Option<(f64, f64)>,
    }
    let mut places: HashMap<u32, Place> = HashMap::new();
    let mut routes: Vec<(u32, Vec<f64>)> = Vec::new();
    let mut crs: Vec<String> = Vec::new();
    let mut locations = 0;
    let mut geographic = true;

    for loc in of_kind(1) {
        let mut pts: Vec<(f64, f64, f64)> = inc(st, loc, "PositionPoint.Location")
            .filter_map(|p| {
                let x = number(st, p, "PositionPoint.xPosition")?;
                let y = number(st, p, "PositionPoint.yPosition")?;
                Some((number(st, p, "PositionPoint.sequenceNumber").unwrap_or(0.0), x, y))
            })
            .collect();
        if pts.is_empty() {
            continue;
        }
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        // CGMES points from the location to the resource, distribution models the other way round.
        let subjects: Vec<u32> = out(st, loc, "Location.PowerSystemResources").into_iter().chain(inc(st, loc, "PowerSystemResource.Location")).collect();
        if subjects.is_empty() {
            continue;
        }
        locations += 1;
        geographic &= pts.iter().all(|&(_, x, y)| x.abs() <= 180.0 && y.abs() <= 90.0);
        if let Some(urn) = out(st, loc, "Location.CoordinateSystem").and_then(|c| st.literal(c, "CoordinateSystem.crsUrn")) {
            if !crs.iter().any(|c| *c == *urn) {
                crs.push(urn.into_owned());
            }
        }
        for psr in subjects {
            if pts.len() > 1 {
                routes.push((psr, pts.iter().flat_map(|&(_, x, y)| [x, y]).collect()));
                continue;
            }
            let (_, x, y) = pts[0];
            let sub = substation(st, psr);
            let place = places.entry(sub.unwrap_or(psr)).or_insert(Place { sum: (0.0, 0.0), n: 0, own: None });
            if sub == Some(psr) {
                place.own = Some((x, y));
            }
            place.sum = (place.sum.0 + x, place.sum.1 + y);
            place.n += 1;
        }
    }
    if locations == 0 {
        return None;
    }

    let mut at: HashMap<u32, (f64, f64)> = places.iter().map(|(&r, p)| (r, p.own.unwrap_or((p.sum.0 / p.n as f64, p.sum.1 / p.n as f64)))).collect();
    let mut sites: Vec<SiteOut> = at
        .iter()
        .map(|(&res, &(x, y))| {
            let kv = match class(st, res) {
                "Substation" => inc(st, res, "VoltageLevel.Substation").map(|vl| nominal(st, vl, "VoltageLevel.BaseVoltage")).fold(0.0, f64::max),
                "VoltageLevel" => nominal(st, res, "VoltageLevel.BaseVoltage"),
                _ => nominal(st, res, "ConductingEquipment.BaseVoltage"),
            };
            SiteOut { res, name: s.label(res), class: class(st, res).to_string(), kv, x, y }
        })
        .collect();
    sites.sort_by_key(|site| site.res);

    // A segment need not state its base voltage; the voltage levels at its ends do.
    let segment_kv = |res: u32| match nominal(st, res, "ConductingEquipment.BaseVoltage") {
        kv if kv > 0.0 => kv,
        _ => inc(st, res, "Terminal.ConductingEquipment")
            .filter_map(|t| {
                out(st, t, "Terminal.ConnectivityNode")
                    .and_then(|n| out(st, n, "ConnectivityNode.ConnectivityNodeContainer"))
                    .or_else(|| out(st, t, "Terminal.TopologicalNode").and_then(|n| out(st, n, "TopologicalNode.ConnectivityNodeContainer")))
            })
            .map(|vl| nominal(st, vl, "VoltageLevel.BaseVoltage"))
            .fold(0.0, f64::max),
    };
    let is_dc = |res: u32| class(st, res).starts_with("DC");
    let mut lines: Vec<LineOut> = Vec::new();
    let routed: HashSet<u32> = routes.iter().map(|(r, _)| *r).collect();
    for (res, pts) in routes {
        let members: Vec<u32> = inc(st, res, "Equipment.EquipmentContainer").collect();
        let mut kv = members.iter().map(|&m| segment_kv(m)).fold(segment_kv(res), f64::max);
        if kv == 0.0 {
            // A boundary line holds no equipment, only the node that the tie line of each side ends in.
            kv = inc(st, res, "ConnectivityNode.ConnectivityNodeContainer")
                .flat_map(|n| inc(st, n, "Terminal.ConnectivityNode"))
                .filter_map(|t| out(st, t, "Terminal.ConductingEquipment"))
                .map(segment_kv)
                .chain(inc(st, res, "TopologicalNode.ConnectivityNodeContainer").map(|n| nominal(st, n, "TopologicalNode.BaseVoltage")))
                .fold(0.0, f64::max);
        }
        let dc = is_dc(res) || members.iter().any(|&m| is_dc(m));
        lines.push(LineOut { res, name: s.label(res), class: class(st, res).to_string(), kv, dc, routed: true, approx: false, pts });
    }

    // Straight links for the segments that have no route, between the places their terminals lead to.
    let mut links: Vec<(u32, u32, u32)> = Vec::new();
    let mut segments = 0;
    let mut unplaced = 0;
    for seg in of_kind(2) {
        segments += 1;
        if routed.contains(&seg) || out(st, seg, "Equipment.EquipmentContainer").is_some_and(|c| routed.contains(&c)) {
            continue;
        }
        let ends: Vec<u32> = inc(st, seg, "Terminal.ConductingEquipment").chain(inc(st, seg, "DCTerminal.DCConductingEquipment")).filter_map(|t| end_of(st, t)).collect();
        match ends[..] {
            // Both terminals in one station: nothing to draw, and nothing missing.
            [a, b] if a == b => {}
            [a, b] => links.push((seg, a, b)),
            _ => unplaced += 1,
        }
    }
    // An end without a place sits between its neighbours, if at least two of them have one.
    // Two rounds reach a tee point next to a boundary point without smearing unplaced regions over the map.
    let mut between: HashSet<u32> = HashSet::new();
    for _ in 0..2 {
        let mut sums: HashMap<u32, (f64, f64, u32)> = HashMap::new();
        for &(_, a, b) in &links {
            for (free, fixed) in [(a, b), (b, a)] {
                if let (false, Some(&(x, y))) = (at.contains_key(&free), at.get(&fixed)) {
                    let sum = sums.entry(free).or_default();
                    *sum = (sum.0 + x, sum.1 + y, sum.2 + 1);
                }
            }
        }
        for (node, (x, y, n)) in sums {
            if n >= 2 {
                at.insert(node, (x / n as f64, y / n as f64));
                between.insert(node);
            }
        }
    }
    for (seg, a, b) in links {
        let (Some(&(ax, ay)), Some(&(bx, by))) = (at.get(&a), at.get(&b)) else {
            unplaced += 1;
            continue;
        };
        lines.push(LineOut {
            res: seg,
            name: s.label(seg),
            class: class(st, seg).to_string(),
            kv: segment_kv(seg),
            dc: is_dc(seg),
            routed: false,
            approx: between.contains(&a) || between.contains(&b),
            pts: vec![ax, ay, bx, by],
        });
    }
    lines.sort_by_key(|line| line.res);

    Some(GeoOut { geographic, crs, sites, lines, locations, substations: of_kind(3).count(), segments, segments_unplaced: unplaced })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cimlens::input::{Buf, Source};

    const HEAD: &str = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">"#;

    fn session(doc: &str) -> Session {
        Session::new(cimlens::input::build(vec![Source { name: "m_EQ.xml".into(), data: Buf::Owned(doc.as_bytes().to_vec()) }]).unwrap().0)
    }

    fn station(id: &str, kv: u32, x: f64, y: f64) -> String {
        format!(
            r##"<cim:Substation rdf:ID="_{id}"><cim:IdentifiedObject.name>{id}</cim:IdentifiedObject.name></cim:Substation>
            <cim:VoltageLevel rdf:ID="_{id}vl"><cim:VoltageLevel.Substation rdf:resource="#_{id}"/><cim:VoltageLevel.BaseVoltage rdf:resource="#_bv{kv}"/></cim:VoltageLevel>
            <cim:ConnectivityNode rdf:ID="_{id}cn"><cim:ConnectivityNode.ConnectivityNodeContainer rdf:resource="#_{id}vl"/></cim:ConnectivityNode>
            <cim:Location rdf:ID="_{id}loc"><cim:Location.PowerSystemResources rdf:resource="#_{id}vl"/><cim:Location.CoordinateSystem rdf:resource="#_crs"/></cim:Location>
            <cim:PositionPoint rdf:ID="_{id}pp"><cim:PositionPoint.Location rdf:resource="#_{id}loc"/><cim:PositionPoint.xPosition>{x}</cim:PositionPoint.xPosition><cim:PositionPoint.yPosition>{y}</cim:PositionPoint.yPosition></cim:PositionPoint>"##
        )
    }

    fn segment(id: &str, from: &str, to: &str) -> String {
        format!(
            r##"<cim:ACLineSegment rdf:ID="_{id}"><cim:ConductingEquipment.BaseVoltage rdf:resource="#_bv380"/><cim:Equipment.EquipmentContainer rdf:resource="#_line{id}"/></cim:ACLineSegment>
            <cim:Terminal rdf:ID="_{id}t1"><cim:Terminal.ConductingEquipment rdf:resource="#_{id}"/><cim:Terminal.ConnectivityNode rdf:resource="#_{from}"/></cim:Terminal>
            <cim:Terminal rdf:ID="_{id}t2"><cim:Terminal.ConductingEquipment rdf:resource="#_{id}"/><cim:Terminal.ConnectivityNode rdf:resource="#_{to}"/></cim:Terminal>"##
        )
    }

    const COMMON: &str = r##"<cim:BaseVoltage rdf:ID="_bv380"><cim:BaseVoltage.nominalVoltage>380</cim:BaseVoltage.nominalVoltage></cim:BaseVoltage>
        <cim:BaseVoltage rdf:ID="_bv110"><cim:BaseVoltage.nominalVoltage>110</cim:BaseVoltage.nominalVoltage></cim:BaseVoltage>
        <cim:CoordinateSystem rdf:ID="_crs"><cim:CoordinateSystem.crsUrn>urn:ogc:def:crs:EPSG::4326</cim:CoordinateSystem.crsUrn></cim:CoordinateSystem>"##;

    #[test]
    fn stations_are_places_and_segments_link_them() {
        let s = session(&format!(
            r##"{HEAD}{COMMON}{}{}{}
            <cim:Line rdf:ID="_tee"/><cim:ConnectivityNode rdf:ID="_x"><cim:ConnectivityNode.ConnectivityNodeContainer rdf:resource="#_tee"/></cim:ConnectivityNode>
            {}{}{}{}
            </rdf:RDF>"##,
            station("A", 380, 10.0, 50.0),
            station("B", 110, 12.0, 52.0),
            station("C", 380, 14.0, 50.0),
            segment("ab", "Acn", "Bcn"),
            segment("ax", "Acn", "x"),
            segment("cx", "Ccn", "x"),
            segment("far", "Bcn", "nowhere"),
        ));
        let g = geo(&s).unwrap();
        assert!(g.geographic);
        assert_eq!(g.crs, ["urn:ogc:def:crs:EPSG::4326"]);
        let sites: Vec<_> = g.sites.iter().map(|p| (p.name.as_str(), p.class.as_str(), p.kv, p.x, p.y)).collect();
        assert_eq!(sites, [("A", "Substation", 380.0, 10.0, 50.0), ("B", "Substation", 110.0, 12.0, 52.0), ("C", "Substation", 380.0, 14.0, 50.0)]);
        let id = |res: u32| String::from_utf8_lossy(s.store.id(res)).into_owned();
        let mut lines: Vec<_> = g.lines.iter().map(|l| (id(l.res), l.approx, l.routed, l.kv)).collect();
        lines.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(lines, [("ab".to_string(), false, false, 380.0), ("ax".to_string(), true, false, 380.0), ("cx".to_string(), true, false, 380.0)]);
        // The tee point lies between A and C.
        let ax = g.lines.iter().find(|l| id(l.res) == "ax").unwrap();
        assert!(ax.pts.chunks(2).any(|p| p == [12.0, 50.0]), "{:?}", ax.pts);
        assert_eq!((g.segments, g.segments_unplaced, g.substations, g.locations), (4, 1, 3, 3));
    }

    #[test]
    fn a_route_replaces_the_straight_link() {
        let s = session(&format!(
            r##"{HEAD}{COMMON}{}{}{}
            <cim:Line rdf:ID="_lineab"><cim:IdentifiedObject.name>A-B</cim:IdentifiedObject.name></cim:Line>
            <cim:Location rdf:ID="_route"><cim:Location.PowerSystemResources rdf:resource="#_lineab"/></cim:Location>
            <cim:PositionPoint rdf:ID="_r2"><cim:PositionPoint.Location rdf:resource="#_route"/><cim:PositionPoint.sequenceNumber>2</cim:PositionPoint.sequenceNumber><cim:PositionPoint.xPosition>11</cim:PositionPoint.xPosition><cim:PositionPoint.yPosition>51.5</cim:PositionPoint.yPosition></cim:PositionPoint>
            <cim:PositionPoint rdf:ID="_r1"><cim:PositionPoint.Location rdf:resource="#_route"/><cim:PositionPoint.sequenceNumber>1</cim:PositionPoint.sequenceNumber><cim:PositionPoint.xPosition>10</cim:PositionPoint.xPosition><cim:PositionPoint.yPosition>50</cim:PositionPoint.yPosition></cim:PositionPoint>
            <cim:PositionPoint rdf:ID="_r3"><cim:PositionPoint.Location rdf:resource="#_route"/><cim:PositionPoint.sequenceNumber>3</cim:PositionPoint.sequenceNumber><cim:PositionPoint.xPosition>12</cim:PositionPoint.xPosition><cim:PositionPoint.yPosition>52</cim:PositionPoint.yPosition></cim:PositionPoint>
            </rdf:RDF>"##,
            station("A", 380, 10.0, 50.0),
            station("B", 110, 12.0, 52.0),
            segment("ab", "Acn", "Bcn"),
        ));
        let g = geo(&s).unwrap();
        assert_eq!(g.lines.len(), 1);
        let line = &g.lines[0];
        assert_eq!((line.name.as_str(), line.class.as_str(), line.routed, line.kv), ("A-B", "Line", true, 380.0));
        assert_eq!(line.pts, [10.0, 50.0, 11.0, 51.5, 12.0, 52.0]);
        assert_eq!(g.segments_unplaced, 0);
    }

    #[test]
    fn a_model_without_locations_has_no_map() {
        assert!(geo(&session(&format!("{HEAD}{COMMON}</rdf:RDF>"))).is_none());
    }
}
