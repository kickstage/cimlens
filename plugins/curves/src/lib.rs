//! Tables and curves read as what they are.
//!
//! A tap changer table, a capability curve or a non-linear shunt compensator
//! is spread over one object per point, each referring back to its owner. Here
//! they are gathered into rows of numbers, ordered along the column the others
//! depend on, so that the UI can list and draw them.

use cimlens::parse::{EXT, REF, SYM_MASK};
use cimlens::plugin::{session, Context, Host, Plugin};
use cimlens::schema::Schema;
use cimlens::store::Store;
use cimlens::view::local;
use serde::Serialize;
use serde_json::Value;

/// Curves and tables as a plugin: one of the standard plugins of CIMlens, always there. It brings a section
/// to the page of an object that owns points.
pub struct Curves;

impl Plugin for Curves {
    fn id(&self) -> &str {
        "curves"
    }

    fn title(&self) -> &str {
        "Curves and Tables"
    }

    fn register(&self, _: &mut Host) {}

    /// What the section asks: the points of the object with the identifier `id` (`of`), nothing where it owns
    /// none, and whether a standard is loaded that says what the columns are.
    fn call(&self, cx: &Context, method: &str, payload: Value) -> Result<Value, String> {
        let s = session(cx)?;
        match method {
            "of" => {
                let id = payload.get("id").and_then(Value::as_str).ok_or("id is needed")?;
                let found = s.store.lookup(id.as_bytes()).and_then(|res| points(&s.store, s.schema.as_ref(), res));
                Ok(serde_json::json!({ "points": serde_json::to_value(found).map_err(|e| e.to_string())?, "linked": s.schema.is_some() }))
            }
            other => Err(format!("Curves and Tables has nothing called {other}")),
        }
    }
}

/// Rows sent for one owner; a table has tens of points, a schedule can have thousands.
const LIMIT: usize = 5000;

/// The columns the others are read against, in order of preference.
const AXES: &[&str] = &["step", "xvalue", "sectionNumber", "sequenceNumber"];

#[derive(Serialize)]
pub struct PointCol {
    /// Attribute name without its class: "ratio", "y1value".
    pub name: String,
    pub iri: String,
    /// From the owner (`Curve.y1Unit`) or else from the schema; may be empty.
    pub unit: String,
}

#[derive(Serialize)]
pub struct PointRow {
    pub res: u32,
    /// One per column; `None` where the point does not set it or it is not a number.
    pub values: Vec<Option<f64>>,
}

#[derive(Serialize)]
pub struct PointsOut {
    /// Class of the point objects: "RatioTapChangerTablePoint".
    pub class: String,
    /// Index of the column the rows are ordered by, if one of `AXES` is there.
    pub axis: Option<usize>,
    /// The owner asks for constant values between points (`CurveStyle.constantYValue`).
    pub stepped: bool,
    pub columns: Vec<PointCol>,
    pub rows: Vec<PointRow>,
    /// Number of points, which is more than `rows` when the list was cut off.
    pub total: usize,
}

fn is_point_class(name: &str) -> bool {
    name == "CurveData" || name.ends_with("TablePoint") || name.ends_with("ShuntCompensatorPoint") || name.ends_with("TimePoint")
}

/// The points that refer to `res`, or `None` when it is not a table or curve.
pub fn points(st: &Store, schema: Option<&Schema>, res: u32) -> Option<PointsOut> {
    let mut members: Vec<u32> = st.incoming(res).iter().map(|i| st.frag_res[i.frag as usize]).filter(|&r| is_point_class(local(&st.syms[st.class(r) as usize]))).collect();
    members.sort_unstable();
    members.dedup();
    let class = st.class(*members.first()?);
    // An owner could in principle have points of two kinds; show the first and leave the rest to "Referenced by".
    members.retain(|&r| st.class(r) == class);
    let total = members.len();
    members.truncate(LIMIT);

    let mut preds: Vec<u32> = Vec::new();
    let mut rows: Vec<PointRow> = Vec::with_capacity(members.len());
    for &r in &members {
        let mut values = vec![None; preds.len()];
        for &fi in st.fragments(r) {
            for pi in st.frag_props(fi) {
                let p = &st.props[pi];
                if p.pred & REF != 0 {
                    continue;
                }
                let Some(v) = st.value(pi).trim().parse::<f64>().ok().filter(|v| v.is_finite()) else { continue };
                let sym = p.pred & SYM_MASK;
                let at = preds.iter().position(|&s| s == sym).unwrap_or_else(|| {
                    preds.push(sym);
                    values.push(None);
                    preds.len() - 1
                });
                values[at] = Some(v);
            }
        }
        rows.push(PointRow { res: r, values });
    }
    for row in &mut rows {
        row.values.resize(preds.len(), None);
    }

    let name = |sym: u32| {
        let full = local(&st.syms[sym as usize]);
        full.rsplit('.').next().unwrap_or(full)
    };
    // The axis leads; the other columns keep the order the file has them in.
    let axis = AXES.iter().find_map(|a| preds.iter().position(|&s| name(s) == *a));
    if let Some(at) = axis {
        preds[..=at].rotate_right(1);
        for row in &mut rows {
            row.values[..=at].rotate_right(1);
        }
        rows.sort_by(|a, b| match (a.values[0], b.values[0]) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (x, y) => y.is_some().cmp(&x.is_some()),
        });
    }

    // What the owner says about a column: `Curve.y1Unit` for `CurveData.y1value`, with its multiplier if given.
    let owner_enum = |suffix: &str| -> Option<String> {
        st.fragments(res).iter().flat_map(|&fi| st.frag_props(fi)).find_map(|pi| {
            let p = &st.props[pi];
            let hit = p.pred & REF != 0 && p.pred & EXT != 0 && st.syms[(p.pred & SYM_MASK) as usize].ends_with(suffix);
            hit.then(|| {
                let raw = String::from_utf8_lossy(st.text(pi));
                local(&raw).rsplit('.').next().unwrap_or_default().to_string()
            })
        })
    };
    let columns = preds
        .iter()
        .map(|&sym| {
            let iri = &st.syms[sym as usize];
            let stem = name(sym).strip_suffix("value").filter(|s| !s.is_empty());
            let stated = stem.and_then(|s| owner_enum(&format!(".{s}Unit"))).filter(|u| u != "none").map(|unit| {
                let multiplier = stem.and_then(|s| owner_enum(&format!(".{s}Multiplier"))).filter(|m| m != "none").unwrap_or_default();
                format!("{multiplier}{unit}")
            });
            let unit = stated.unwrap_or_else(|| schema.and_then(|sc| sc.prop(iri).map(|p| sc.type_of(&sc.props[p as usize]).1)).unwrap_or_default());
            PointCol { name: name(sym).to_string(), iri: iri.clone(), unit }
        })
        .collect();

    Some(PointsOut { class: local(&st.syms[class as usize]).to_string(), axis: axis.map(|_| 0), stepped: owner_enum(".curveStyle").is_some_and(|s| s == "constantYValue"), columns, rows, total })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cimlens::input::{Buf, Source};

    fn store(doc: &str) -> Store {
        cimlens::input::build(vec![Source { name: "m_EQ.xml".into(), data: Buf::Owned(doc.as_bytes().to_vec()) }]).unwrap().0
    }

    const HEAD: &str = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/2013/CIM-schema-cim16#">"#;

    #[test]
    fn table_points_are_ordered_by_step() {
        let st = store(&format!(
            r##"{HEAD}
            <cim:RatioTapChangerTable rdf:ID="_t"/>
            <cim:RatioTapChanger rdf:ID="_rtc"><cim:RatioTapChanger.RatioTapChangerTable rdf:resource="#_t"/></cim:RatioTapChanger>
            <cim:RatioTapChangerTablePoint rdf:ID="_p2"><cim:TapChangerTablePoint.ratio>1.02</cim:TapChangerTablePoint.ratio><cim:TapChangerTablePoint.step>2</cim:TapChangerTablePoint.step><cim:RatioTapChangerTablePoint.RatioTapChangerTable rdf:resource="#_t"/></cim:RatioTapChangerTablePoint>
            <cim:RatioTapChangerTablePoint rdf:ID="_p1"><cim:TapChangerTablePoint.step>1</cim:TapChangerTablePoint.step><cim:TapChangerTablePoint.r>0.5</cim:TapChangerTablePoint.r><cim:RatioTapChangerTablePoint.RatioTapChangerTable rdf:resource="#_t"/></cim:RatioTapChangerTablePoint>
            </rdf:RDF>"##
        ));
        let p = points(&st, None, st.lookup(b"t").unwrap()).unwrap();
        assert_eq!((p.class.as_str(), p.total, p.axis, p.stepped), ("RatioTapChangerTablePoint", 2, Some(0), false));
        assert_eq!(p.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["step", "ratio", "r"]);
        let rows: Vec<_> = p.rows.iter().map(|r| r.values.clone()).collect();
        assert_eq!(rows, [vec![Some(1.0), None, Some(0.5)], vec![Some(2.0), Some(1.02), None]]);
        assert!(points(&st, None, st.lookup(b"rtc").unwrap()).is_none(), "a tap changer has no points of its own");
    }

    #[test]
    fn curve_states_its_units_and_style() {
        let st = store(&format!(
            r##"{HEAD}
            <cim:ReactiveCapabilityCurve rdf:ID="_c">
                <cim:Curve.curveStyle rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#CurveStyle.constantYValue"/>
                <cim:Curve.xUnit rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#UnitSymbol.W"/>
                <cim:Curve.xMultiplier rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#UnitMultiplier.M"/>
                <cim:Curve.y1Unit rdf:resource="http://iec.ch/TC57/2013/CIM-schema-cim16#UnitSymbol.VAr"/>
            </cim:ReactiveCapabilityCurve>
            <cim:CurveData rdf:ID="_d"><cim:CurveData.Curve rdf:resource="#_c"/><cim:CurveData.y1value>-30</cim:CurveData.y1value><cim:CurveData.xvalue>0</cim:CurveData.xvalue></cim:CurveData>
            </rdf:RDF>"##
        ));
        let p = points(&st, None, st.lookup(b"c").unwrap()).unwrap();
        let columns: Vec<_> = p.columns.iter().map(|c| (c.name.as_str(), c.unit.as_str())).collect();
        assert_eq!(columns, [("xvalue", "MW"), ("y1value", "VAr")]);
        assert!(p.stepped);
    }
}
