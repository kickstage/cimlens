//! A project written as RDFS, the way the standard bodies publish theirs.

use super::*;

fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// File name that tells the schema layer the profile.
fn file_name(profile: &str) -> String {
    if profile == "MD" {
        "FileHeader.rdf".into()
    } else {
        format!("{profile}.rdf")
    }
}

impl Project {
    /// How an IRI is written in a file whose `xml:base` is the project's namespace.
    fn about(&self, iri: &str) -> String {
        match iri.strip_prefix(self.namespace.as_str()) {
            Some(name) => format!("#{}", esc(name)),
            None => esc(iri),
        }
    }

    pub(super) fn class_xml(&self, c: &PClass, out: &mut String, packages: &mut Vec<String>) {
        let stereotype = match c.kind.as_str() {
            ENUMERATION => "enumeration",
            ABSTRACT => "abstract",
            _ => "concrete",
        };
        let package = format!("{}Package_{}", self.namespace, c.package.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' }).collect::<String>());
        out.push_str(&format!("  <rdf:Description rdf:about=\"{}\">\n    <rdfs:label xml:lang=\"en\">{}</rdfs:label>\n", self.about(&c.iri), esc(&c.name)));
        if !c.doc.is_empty() {
            out.push_str(&format!("    <rdfs:comment rdf:parseType=\"Literal\">{}</rdfs:comment>\n", esc(&c.doc)));
        }
        out.push_str(&format!("    <cims:stereotype rdf:resource=\"{UML}{stereotype}\"/>\n"));
        if !c.parent.is_empty() {
            out.push_str(&format!("    <rdfs:subClassOf rdf:resource=\"{}\"/>\n", self.about(&c.parent)));
        }
        out.push_str(&format!(
            "    <cims:belongsToCategory rdf:resource=\"{}\"/>\n    <rdf:type rdf:resource=\"http://www.w3.org/2000/01/rdf-schema#Class\"/>\n  </rdf:Description>\n",
            self.about(&package)
        ));
        if !packages.contains(&package) {
            out.push_str(&format!(
                "  <rdf:Description rdf:about=\"{}\">\n    <rdfs:label xml:lang=\"en\">{}</rdfs:label>\n    <rdf:type rdf:resource=\"{CIMS}ClassCategory\"/>\n  </rdf:Description>\n",
                self.about(&package),
                esc(&c.package)
            ));
            packages.push(package);
        }
        for v in &c.values {
            out.push_str(&format!("  <rdf:Description rdf:about=\"{}.{}\">\n    <rdfs:label xml:lang=\"en\">{}</rdfs:label>\n", self.about(&c.iri), esc(&v.name), esc(&v.name)));
            if !v.doc.is_empty() {
                out.push_str(&format!("    <rdfs:comment rdf:parseType=\"Literal\">{}</rdfs:comment>\n", esc(&v.doc)));
            }
            out.push_str(&format!("    <cims:stereotype>enum</cims:stereotype>\n    <rdf:type rdf:resource=\"{}\"/>\n  </rdf:Description>\n", self.about(&c.iri)));
        }
    }

    pub(super) fn attr_xml(&self, a: &PAttr, mult: &str, is_enum: &dyn Fn(&str) -> bool, out: &mut String) {
        out.push_str(&format!("  <rdf:Description rdf:about=\"{}\">\n    <rdfs:label xml:lang=\"en\">{}</rdfs:label>\n", self.about(&a.iri), esc(&a.name)));
        if !a.doc.is_empty() {
            out.push_str(&format!("    <rdfs:comment rdf:parseType=\"Literal\">{}</rdfs:comment>\n", esc(&a.doc)));
        }
        out.push_str(&format!("    <rdfs:domain rdf:resource=\"{}\"/>\n", self.about(&a.class)));
        if a.assoc {
            out.push_str(&format!("    <rdfs:range rdf:resource=\"{}\"/>\n    <cims:AssociationUsed>Yes</cims:AssociationUsed>\n", self.about(&a.datatype)));
        } else if !a.datatype.is_empty() {
            let tag = if is_enum(&a.datatype) { "rdfs:range" } else { "cims:dataType" };
            out.push_str(&format!("    <{tag} rdf:resource=\"{}\"/>\n    <cims:stereotype rdf:resource=\"{UML}attribute\"/>\n", self.about(&a.datatype)));
        }
        out.push_str(&format!(
            "    <cims:multiplicity rdf:resource=\"{CIMS}M:{mult}\"/>\n    <rdf:type rdf:resource=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#Property\"/>\n  </rdf:Description>\n"
        ));
    }

    /// The project as RDFS, one file per profile that has something: (file name, text).
    /// `is_enum` says whether a datatype outside the project is an enumeration.
    pub fn rdfs(&self, is_enum: &dyn Fn(&str) -> bool) -> Vec<(String, String)> {
        let own_enum = |iri: &str| self.class(iri).map(|c| c.kind == ENUMERATION);
        let is_enum = |iri: &str| own_enum(iri).unwrap_or_else(|| is_enum(iri));
        // A class is declared in its own profile and wherever one of its attributes lives.
        let mut files: BTreeMap<String, (Vec<&PClass>, Vec<&PAttr>)> = BTreeMap::new();
        for c in &self.classes {
            files.entry(self.profile_or_default(&c.profile)).or_default().0.push(c);
        }
        for a in &self.attributes {
            let entry = files.entry(self.profile_or_default(&a.profile)).or_default();
            entry.1.push(a);
            if let Some(c) = self.class(&a.class) {
                if !entry.0.iter().any(|x| x.iri == c.iri) {
                    entry.0.push(c);
                }
            }
        }
        files
            .into_iter()
            .map(|(profile, (classes, attrs))| {
                let mut out = format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\" xmlns:cims=\"{CIMS}\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\" xmlns:dcat=\"http://www.w3.org/ns/dcat#\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:{}=\"{}\" xml:base=\"{}\">\n",
                    self.prefix,
                    esc(&self.namespace),
                    esc(self.namespace.trim_end_matches('#'))
                );
                // The header the standard's files have: which profile this is, and whose.
                let own = self.profiles.iter().find(|p| p.name == profile);
                out.push_str(&format!("  <rdf:Description rdf:about=\"#Ontology_{}\">\n    <dcat:keyword>{}</dcat:keyword>\n    <dcterms:title xml:lang=\"en\">{}</dcterms:title>\n", esc(&profile), esc(&profile), esc(&match own {
                    Some(_) => format!("{} {profile}", self.title),
                    None => format!("{} additions to {profile}", self.title),
                })));
                if let Some(p) = own {
                    if !p.doc.is_empty() {
                        out.push_str(&format!("    <dcterms:description xml:lang=\"en\">{}</dcterms:description>\n", esc(&p.doc)));
                    }
                    out.push_str(&format!("    <owl:versionIRI rdf:resource=\"{}\"/>\n", esc(&p.uri)));
                }
                out.push_str("    <rdf:type rdf:resource=\"http://www.w3.org/2002/07/owl#Ontology\"/>\n  </rdf:Description>\n");
                let mut packages = Vec::new();
                for c in classes {
                    self.class_xml(c, &mut out, &mut packages);
                }
                for a in attrs {
                    self.attr_xml(a, &a.mult, &is_enum, &mut out);
                }
                out.push_str("</rdf:RDF>\n");
                (file_name(&profile), out)
            })
            .collect()
    }

    /// The RDFS as sources for the schema layer.
    pub fn sources(&self) -> Vec<Source> {
        self.rdfs(&|_| false).into_iter().map(|(name, text)| Source { name: format!("{}/{name}", self.id), data: Buf::Owned(text.into_bytes()) }).collect()
    }
}
