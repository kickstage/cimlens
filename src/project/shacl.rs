//! A project written as SHACL shapes, and the export of all its files.

use super::*;

impl Project {
    /// What one definition comes to in the exported files: RDFS, then SHACL.
    pub fn preview(&self, iri: &str, schema: Option<&Schema>) -> Option<(String, String)> {
        let is_enum = |d: &str| self.class(d).map(|c| c.kind == ENUMERATION).unwrap_or_else(|| schema.is_some_and(|sc| sc.class(d).is_some_and(|c| sc.classes[c as usize].kind == ClassKind::Enum)));
        let mut rdfs = String::new();
        if let Some(c) = self.class(iri) {
            self.class_xml(c, &mut rdfs, &mut Vec::new());
            return Some((rdfs, String::new()));
        }
        if let Some(a) = self.attr(iri) {
            self.attr_xml(a, &a.mult, &is_enum, &mut rdfs);
            return Some((rdfs, self.property_shape(&a.iri, &a.mult, &a.datatype, a.assoc, &a.doc, schema)));
        }
        let o = self.overrides.iter().find(|o| o.iri == iri)?;
        Some((String::new(), self.property_shape(&o.iri, &o.mult, "", false, "", schema)))
    }

    fn property_shape(&self, iri: &str, mult: &str, datatype: &str, assoc: bool, doc: &str, schema: Option<&Schema>) -> String {
        let mut out = format!("  sh:property [\n    sh:path <{iri}> ;\n    sh:name \"{}\" ;\n", local(iri).replace('"', "'"));
        if !doc.is_empty() {
            out.push_str(&format!("    sh:description \"{}\" ;\n", doc.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ")));
        }
        if mult.starts_with('1') {
            out.push_str("    sh:minCount 1 ;\n");
        }
        if mult.ends_with("..1") {
            out.push_str("    sh:maxCount 1 ;\n");
        }
        if assoc {
            out.push_str("    sh:nodeKind sh:IRI ;\n");
        } else if let Some(own) = self.class(datatype).filter(|c| c.kind == ENUMERATION) {
            let values: Vec<String> = own.values.iter().map(|v| format!("<{}.{}>", own.iri, v.name)).collect();
            out.push_str(&format!("    sh:in ( {} ) ;\n", values.join(" ")));
        } else if let Some((sc, c)) = schema.and_then(|sc| sc.class(datatype).map(|c| (sc, &sc.classes[c as usize]))) {
            if c.kind == ClassKind::Enum {
                let values: Vec<String> = c.values.iter().map(|&v| format!("<{}>", sc.values[v as usize].iri)).collect();
                out.push_str(&format!("    sh:in ( {} ) ;\n", values.join(" ")));
            } else {
                let primitive = if c.kind == ClassKind::Datatype { c.primitive.as_str() } else { c.name.as_str() };
                let xsd = match primitive {
                    "String" => "string",
                    "Boolean" => "boolean",
                    "Integer" => "integer",
                    "Float" => "float",
                    "Decimal" => "decimal",
                    "DateTime" => "dateTime",
                    "Date" => "date",
                    _ => "",
                };
                if !xsd.is_empty() {
                    out.push_str(&format!("    sh:datatype xsd:{xsd} ;\n"));
                }
            }
        }
        out.push_str("  ]");
        out
    }

    /// The project's constraints as SHACL: per class a shape with what the project adds or makes stricter.
    pub fn shacl(&self, schema: Option<&Schema>) -> String {
        let mut by_class: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for a in &self.attributes {
            by_class.entry(a.class.clone()).or_default().push(self.property_shape(&a.iri, &a.mult, &a.datatype, a.assoc, &a.doc, schema));
        }
        for o in &self.overrides {
            // The shape goes with the class that declares the attribute.
            let class = schema.and_then(|sc| sc.prop(&o.iri).map(|p| sc.classes[sc.props[p as usize].domain as usize].iri.clone()));
            let Some(class) = class else { continue };
            by_class.entry(class).or_default().push(self.property_shape(&o.iri, &o.mult, "", false, "", schema));
        }
        let mut out = format!(
            "@prefix sh: <http://www.w3.org/ns/shacl#> .\n@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n@prefix {}: <{}> .\n\n# {}: constraints of the project, written by CIMlens.\n",
            self.prefix, self.namespace, self.title
        );
        for (class, shapes) in by_class {
            out.push_str(&format!("\n<{}{}Shape>\n  a sh:NodeShape ;\n  sh:targetClass <{class}> ;\n{} .\n", self.namespace, local(&class), shapes.join(" ;\n")));
        }
        out
    }

    /// Everything an export writes: the RDFS files, the SHACL file and the project itself.
    pub fn export(&self, schema: Option<&Schema>) -> Vec<(String, String)> {
        let is_enum = |d: &str| schema.is_some_and(|sc| sc.class(d).is_some_and(|c| sc.classes[c as usize].kind == ClassKind::Enum));
        let mut files: Vec<(String, String)> = self.rdfs(&is_enum).into_iter().map(|(name, text)| (format!("{}_{}", self.id, name), text)).collect();
        files.push((format!("{}_constraints.ttl", self.id), self.shacl(schema)));
        files.push((format!("{}.project.json", self.id), serde_json::to_string_pretty(self).unwrap_or_default()));
        files
    }
}
