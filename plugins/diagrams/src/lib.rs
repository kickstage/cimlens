//! Diagrams the model brings along (the diagram layout profile, DL): what is
//! drawn where, read out for a schematic view.
//!
//! A diagram object stands for one object of the model and has one point,
//! where a symbol goes, or several, which make a line or an outline. Nothing
//! is laid out here: a model without diagram layout has no diagrams.

use cimlens::parse::{EXT, NONE, REF, SYM_MASK};
use cimlens::plugin::{session, Context, Host, Plugin};
use cimlens::store::Store;
use cimlens::view::{local, Session, CONTAINMENT};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

/// The diagram view as a plugin: one of the standard plugins of CIMlens, always there.
pub struct Diagrams;

impl Plugin for Diagrams {
    fn id(&self) -> &str {
        "diagrams"
    }

    fn title(&self) -> &str {
        "Diagrams"
    }

    fn register(&self, host: &mut Host) {
        host.page("diagram", "Diagrams");
    }

    /// What the view asks: the diagrams there are (`list`), those that draw an object (`of`), and one of them as shapes (`render`).
    fn call(&self, cx: &Context, method: &str, payload: Value) -> Result<Value, String> {
        let s = session(cx)?;
        let number = |name: &str| payload.get(name).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
        let told = |value: Result<Value, serde_json::Error>| value.map_err(|e| e.to_string());
        match method {
            "list" => told(serde_json::to_value(list(s))),
            "of" => told(serde_json::to_value(of_object(s, number("res").ok_or("res is needed")?))),
            "render" => told(serde_json::to_value(render(s, number("diagram").ok_or("diagram is needed")?, number("focus")))),
            other => Err(format!("Diagrams has nothing called {other}")),
        }
    }
}

#[derive(Serialize)]
pub struct DiagramInfo {
    pub res: u32,
    pub name: String,
    pub objects: usize,
}

#[derive(Serialize)]
pub struct Shape {
    /// The object drawn; `None` for text and decoration that stand for nothing.
    pub res: Option<u32>,
    pub label: String,
    pub class: String,
    /// One point for a symbol, more for a line.
    pub points: Vec<[f64; 2]>,
    pub rotation: f64,
    pub polygon: bool,
    /// Text of a text diagram object.
    pub text: Option<String>,
    /// A switch's position, where the model says it.
    pub open: Option<bool>,
    /// Part of what the view was asked to point out.
    pub focus: bool,
    /// Not equipment but something that goes with it, such as an exciter or a governor: drawn small and without its name.
    pub minor: bool,
}

#[derive(Serialize)]
pub struct DiagramOut {
    pub res: u32,
    pub name: String,
    /// min x, min y, max x, max y of all points.
    pub bounds: [f64; 4],
    /// y grows downwards, as on a screen; otherwise upwards.
    pub y_down: bool,
    pub shapes: Vec<Shape>,
}

fn class(st: &Store, res: u32) -> &str {
    local(&st.syms[st.class(res) as usize])
}

fn attr(st: &Store, name: &str) -> Vec<bool> {
    st.syms.iter().map(|s| local(s) == name).collect()
}

fn target(st: &Store, res: u32, of: &[bool]) -> Option<u32> {
    st.fragments(res).iter().flat_map(|&fi| st.frag_props(fi)).find_map(|pi| {
        let p = &st.props[pi];
        (p.pred & REF != 0 && p.pred & EXT == 0 && of[(p.pred & SYM_MASK) as usize] && st.targets[pi] != NONE).then(|| st.targets[pi])
    })
}

fn number(st: &Store, res: u32, suffix: &str) -> Option<f64> {
    st.literal(res, suffix)?.trim().parse().ok()
}

/// Diagram objects per diagram.
fn members(st: &Store) -> HashMap<u32, Vec<u32>> {
    let of = attr(st, "DiagramObject.Diagram");
    let mut by: HashMap<u32, Vec<u32>> = HashMap::new();
    for r in 0..st.resource_count() as u32 {
        if matches!(class(st, r), "DiagramObject" | "TextDiagramObject") {
            if let Some(d) = target(st, r, &of) {
                by.entry(d).or_default().push(r);
            }
        }
    }
    by
}

/// The diagrams of the model, by name.
pub fn list(s: &Session) -> Vec<DiagramInfo> {
    let st = &s.store;
    let by = members(st);
    let mut all: Vec<DiagramInfo> =
        (0..st.resource_count() as u32).filter(|&r| class(st, r) == "Diagram").map(|r| DiagramInfo { res: r, name: s.label(r), objects: by.get(&r).map_or(0, Vec::len) }).collect();
    all.sort_by_cached_key(|d| d.name.to_lowercase());
    all
}

/// Whether `res` is `root` or stands somewhere inside it.
fn within(st: &Store, contains: &[bool], mut res: u32, root: u32) -> bool {
    for _ in 0..12 {
        if res == root {
            return true;
        }
        match target(st, res, contains) {
            Some(up) => res = up,
            None => return false,
        }
    }
    false
}

/// The diagrams that draw `res` or something inside it.
pub fn of_object(s: &Session, res: u32) -> Vec<DiagramInfo> {
    let st = &s.store;
    let contains: Vec<bool> = st.syms.iter().map(|s| CONTAINMENT.contains(&local(s))).collect();
    let drawn = attr(st, "DiagramObject.IdentifiedObject");
    let by = members(st);
    let mut all: Vec<DiagramInfo> = by
        .iter()
        .filter_map(|(&d, objects)| {
            let n = objects.iter().filter(|&&o| target(st, o, &drawn).is_some_and(|x| within(st, &contains, x, res))).count();
            (n > 0).then(|| DiagramInfo { res: d, name: s.label(d), objects: n })
        })
        .collect();
    all.sort_by_cached_key(|d| (std::cmp::Reverse(d.objects), d.name.to_lowercase()));
    all
}

/// One diagram, with what belongs to `focus` marked.
pub fn render(s: &Session, diagram: u32, focus: Option<u32>) -> Option<DiagramOut> {
    let st = &s.store;
    if diagram as usize >= st.resource_count() || class(st, diagram) != "Diagram" {
        return None;
    }
    let contains: Vec<bool> = st.syms.iter().map(|s| CONTAINMENT.contains(&local(s))).collect();
    let drawn = attr(st, "DiagramObject.IdentifiedObject");
    let point_of = attr(st, "DiagramObjectPoint.DiagramObject");
    let objects = members(st).remove(&diagram).unwrap_or_default();
    let index: HashMap<u32, usize> = objects.iter().enumerate().map(|(i, &o)| (o, i)).collect();

    // The points of each diagram object, in their order.
    let mut points: Vec<Vec<(f64, [f64; 2])>> = vec![Vec::new(); objects.len()];
    for r in 0..st.resource_count() as u32 {
        if class(st, r) != "DiagramObjectPoint" {
            continue;
        }
        let Some(&i) = target(st, r, &point_of).and_then(|o| index.get(&o)) else { continue };
        if let (Some(x), Some(y)) = (number(st, r, "DiagramObjectPoint.xPosition"), number(st, r, "DiagramObjectPoint.yPosition")) {
            points[i].push((number(st, r, "DiagramObjectPoint.sequenceNumber").unwrap_or(0.0), [x, y]));
        }
    }

    let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut shapes = Vec::with_capacity(objects.len());
    for (&o, mut pts) in objects.iter().zip(points) {
        if pts.is_empty() {
            continue;
        }
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let pts: Vec<[f64; 2]> = pts.into_iter().map(|(_, p)| p).collect();
        for p in &pts {
            bounds = [bounds[0].min(p[0]), bounds[1].min(p[1]), bounds[2].max(p[0]), bounds[3].max(p[1])];
        }
        let res = target(st, o, &drawn);
        let open = res.and_then(|r| st.literal(r, "Switch.open").or_else(|| st.literal(r, "Switch.normalOpen"))).map(|v| v.trim() == "true");
        // What the standard keeps among its dynamics is a control of a machine, not a part of the network.
        let minor = res.is_some_and(|r| {
            s.schema
                .as_ref()
                .is_some_and(|schema| schema.class(&st.syms[st.class(r) as usize]).is_some_and(|c| schema.lineage(c).iter().any(|&a| schema.classes[a as usize].name == "DynamicsFunctionBlock")))
        });
        shapes.push(Shape {
            minor,
            res,
            label: res.map_or_else(|| s.label(o), |r| s.label(r)),
            class: res.map_or("", |r| class(st, r)).to_string(),
            points: pts,
            rotation: number(st, o, "DiagramObject.rotation").unwrap_or(0.0),
            polygon: st.literal(o, "DiagramObject.isPolygon").is_some_and(|v| v.trim() == "true"),
            text: st.literal(o, "TextDiagramObject.text").map(|t| t.into_owned()),
            open,
            focus: focus.is_some_and(|f| res.is_some_and(|r| within(st, &contains, r, f))),
        });
    }
    if shapes.is_empty() {
        bounds = [0.0, 0.0, 1.0, 1.0];
    }
    // Lines first, so that symbols are drawn over them.
    shapes.sort_by_key(|sh| sh.points.len() == 1);
    let orientation = st.fragments(diagram).iter().flat_map(|&fi| st.frag_props(fi)).find(|&pi| local(&st.syms[(st.props[pi].pred & SYM_MASK) as usize]) == "Diagram.orientation");
    let y_down = orientation.is_none_or(|pi| !String::from_utf8_lossy(st.text(pi)).ends_with("positive"));
    Some(DiagramOut { res: diagram, name: s.label(diagram), bounds, y_down, shapes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cimlens_cimxml::fixtures::store;

    #[test]
    fn a_diagram_reads_as_lines_and_symbols() {
        let doc = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">
  <cim:VoltageLevel rdf:ID="_v"><cim:IdentifiedObject.name>V</cim:IdentifiedObject.name></cim:VoltageLevel>
  <cim:Breaker rdf:ID="_b"><cim:IdentifiedObject.name>Q0</cim:IdentifiedObject.name><cim:Equipment.EquipmentContainer rdf:resource="#_v"/><cim:Switch.normalOpen>true</cim:Switch.normalOpen></cim:Breaker>
  <cim:ACLineSegment rdf:ID="_l"><cim:IdentifiedObject.name>L1</cim:IdentifiedObject.name></cim:ACLineSegment>
  <cim:Diagram rdf:ID="_d"><cim:IdentifiedObject.name>380kV</cim:IdentifiedObject.name><cim:Diagram.orientation rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#OrientationKind.negative"/></cim:Diagram>
  <cim:DiagramObject rdf:ID="_ob"><cim:DiagramObject.Diagram rdf:resource="#_d"/><cim:DiagramObject.IdentifiedObject rdf:resource="#_b"/></cim:DiagramObject>
  <cim:DiagramObject rdf:ID="_ol"><cim:DiagramObject.Diagram rdf:resource="#_d"/><cim:DiagramObject.IdentifiedObject rdf:resource="#_l"/></cim:DiagramObject>
  <cim:DiagramObjectPoint rdf:ID="_p1"><cim:DiagramObjectPoint.DiagramObject rdf:resource="#_ob"/><cim:DiagramObjectPoint.xPosition>10</cim:DiagramObjectPoint.xPosition><cim:DiagramObjectPoint.yPosition>20</cim:DiagramObjectPoint.yPosition></cim:DiagramObjectPoint>
  <cim:DiagramObjectPoint rdf:ID="_p3"><cim:DiagramObjectPoint.DiagramObject rdf:resource="#_ol"/><cim:DiagramObjectPoint.sequenceNumber>2</cim:DiagramObjectPoint.sequenceNumber><cim:DiagramObjectPoint.xPosition>30</cim:DiagramObjectPoint.xPosition><cim:DiagramObjectPoint.yPosition>5</cim:DiagramObjectPoint.yPosition></cim:DiagramObjectPoint>
  <cim:DiagramObjectPoint rdf:ID="_p2"><cim:DiagramObjectPoint.DiagramObject rdf:resource="#_ol"/><cim:DiagramObjectPoint.sequenceNumber>1</cim:DiagramObjectPoint.sequenceNumber><cim:DiagramObjectPoint.xPosition>0</cim:DiagramObjectPoint.xPosition><cim:DiagramObjectPoint.yPosition>5</cim:DiagramObjectPoint.yPosition></cim:DiagramObjectPoint>
</rdf:RDF>"##;
        let s = Session::new(store(&[("m_DL.xml", doc)]));
        let all = list(&s);
        assert_eq!((all.len(), all[0].name.as_str(), all[0].objects), (1, "380kV", 2));
        let v = s.store.lookup(b"v").unwrap();
        assert_eq!(of_object(&s, v).iter().map(|d| d.objects).collect::<Vec<_>>(), [1]);
        let d = render(&s, all[0].res, Some(v)).unwrap();
        assert_eq!((d.bounds, d.y_down), ([0.0, 5.0, 30.0, 20.0], true));
        let seen: Vec<_> = d.shapes.iter().map(|sh| (sh.label.as_str(), sh.class.as_str(), sh.points.clone(), sh.open, sh.focus)).collect();
        assert_eq!(seen, [("L1", "ACLineSegment", vec![[0.0, 5.0], [30.0, 5.0]], None, false), ("Q0", "Breaker", vec![[10.0, 20.0]], Some(true), true)]);
    }
}
