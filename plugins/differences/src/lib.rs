//! The edits made to a model, on their way out as difference models
//! (IEC 61970-552).
//!
//! One of the standard plugins of CIMlens: a part of it that comes as a
//! plugin, by the same means anyone else's exports do, and is always there.
//! The changed files in full are CIMXML's to write (`cimlens-cimxml`).

use cimlens::plugin::{session, Context, Exporter, File, Host, Plugin};
use cimlens::source::Values;
use cimlens::stamp::{new_uuid, now_utc};
use cimlens::structure::difference_models;

/// `differences/models`: one difference model per loaded file that has changes.
pub const MODELS: &str = "differences/models";

pub struct Differences;

impl Plugin for Differences {
    fn id(&self) -> &str {
        "differences"
    }

    fn title(&self) -> &str {
        "Differences"
    }

    fn register(&self, host: &mut Host) {
        host.exporter(Models);
    }
}

struct Models;

impl Exporter for Models {
    fn id(&self) -> &str {
        "models"
    }

    fn title(&self) -> &str {
        "Difference Models"
    }

    fn export(&self, cx: &Context, _: &Values) -> Result<Vec<File>, String> {
        Ok(difference_models(&session(cx)?.store, &now_utc(), new_uuid).into_iter().map(|f| File { name: f.name, data: f.text.into_bytes() }).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cimlens::plugin::Plugins;
    use cimlens::view::Session;
    use cimlens_cimxml::fixtures::{prop, store, EQ};
    use cimlens_cimxml::{Cimxml, FILES};

    #[test]
    fn edits_go_out_as_difference_models_or_as_files() {
        let plugins = Plugins::new(vec![Box::new(Cimxml), Box::new(Differences)], Vec::new());
        let mut st = store(&[("m_EQ.xml", EQ)]);
        st.set(vec![(prop(&st, "l1", ".r"), "2.5".to_string())]).unwrap();
        let session = Session::new(st);
        let quiet = |_: &str| {};
        let cx = cimlens::plugin::context(&session, None, &quiet);
        let models = plugins.export(MODELS, &cx, &Values::new()).unwrap();
        assert_eq!(models[0].name, "m_EQ_DIFF.xml");
        assert_eq!(cimlens::diff::parse(&String::from_utf8_lossy(&models[0].data)).unwrap().forward.len(), 1);
        let files = plugins.export(FILES, &cx, &Values::new()).unwrap();
        assert_eq!((files.len(), files[0].name.as_str()), (1, "m_EQ.xml"));
    }
}
