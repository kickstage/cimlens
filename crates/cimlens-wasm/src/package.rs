//! Plugins as files, and the ones that are installed.
//!
//! A plugin is handed around as one file, `name.cimlensplugin`: a zip with
//! `plugin.json` (the `Manifest`), the component it names as its backend,
//! and, if it brings a user interface, the files of that. Installed, it is
//! a folder of its own; which ones are switched on and what they were
//! granted is kept beside them in `state.json`.

use crate::{Grants, Runtime, WasmPlugin};
use cimlens_plugin::wire::Description;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Component as Part, Path, PathBuf};
use std::sync::Mutex;

/// What a plugin's file ends in.
pub const EXTENSION: &str = "cimlensplugin";
const MANIFEST: &str = "plugin.json";
const BRINGS: &str = "brings.json";
const STATE: &str = "state.json";

/// What a package says about itself, in its `plugin.json`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Manifest {
    pub id: String,
    pub title: String,
    pub version: String,
    pub author: String,
    pub description: String,
    /// Where to read more about it or its maker, as an `https` address; may be empty.
    pub website: String,
    /// The file of the package that is the plugin itself, a WebAssembly component.
    pub backend: String,
    /// The module of the user interface it brings, if any. It and what lies in its folder are served to the window.
    pub ui: Option<String>,
    /// What it asks to reach outside its sandbox.
    pub capabilities: Grants,
}

/// A plugin as a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub manifest: Manifest,
    /// Its files besides the manifest, by their names in the package.
    files: Vec<(String, Vec<u8>)>,
}

fn usable_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Whether `name` is a place inside a folder and nowhere else.
fn inside(name: &str) -> bool {
    !name.is_empty() && !name.contains('\\') && !name.starts_with('.') && Path::new(name).components().all(|c| matches!(c, Part::Normal(_)))
}

impl Package {
    pub fn new(manifest: Manifest, files: Vec<(String, Vec<u8>)>) -> Result<Package, String> {
        if !usable_id(&manifest.id) {
            return Err("The plugin has no usable id (letters, digits, - and _)".into());
        }
        if manifest.title.trim().is_empty() {
            return Err("The plugin has no title".into());
        }
        if let Some(bad) = files.iter().map(|f| f.0.as_str()).find(|n| !inside(n) || matches!(*n, MANIFEST | BRINGS)) {
            return Err(format!("The package has a file called \"{bad}\", which it may not have"));
        }
        let has = |name: &str| files.iter().any(|f| f.0 == name);
        if !has(&manifest.backend) {
            return Err(format!("The package names \"{}\" as the plugin and does not have it", manifest.backend));
        }
        if let Some(ui) = manifest.ui.as_deref().filter(|ui| !has(ui)) {
            return Err(format!("The package names \"{ui}\" as its user interface and does not have it"));
        }
        Ok(Package { manifest, files })
    }

    /// Read a package from the bytes of its file.
    pub fn read(zip: &[u8]) -> Result<Package, String> {
        let mut files = cimlens_model::input::zip_files(zip, |name| !name.ends_with('/')).map_err(|e| format!("This is not a plugin package: {e}"))?;
        let at = files.iter().position(|f| f.0 == MANIFEST).ok_or("This is not a plugin package: it has no plugin.json")?;
        let manifest: Manifest = serde_json::from_slice(&files.remove(at).1).map_err(|e| format!("The plugin.json of the package cannot be read: {e}"))?;
        Package::new(manifest, files)
    }

    /// The package as the bytes of its file.
    pub fn pack(&self) -> Vec<u8> {
        let manifest = serde_json::to_vec_pretty(&self.manifest).unwrap_or_default();
        zip(std::iter::once((MANIFEST, manifest.as_slice())).chain(self.files.iter().map(|f| (f.0.as_str(), f.1.as_slice()))))
    }

    fn wasm(&self) -> &[u8] {
        self.files.iter().find(|f| f.0 == self.manifest.backend).map_or(&[], |f| &f.1)
    }
}

fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 })));
    !data.iter().fold(!0u32, |c, &b| table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8))
}

/// A zip of the files, stored as they are.
fn zip<'a>(files: impl Iterator<Item = (&'a str, &'a [u8])>) -> Vec<u8> {
    let (mut out, mut directory, mut count) = (Vec::new(), Vec::new(), 0u16);
    for (name, data) in files {
        let (at, crc, len) = (out.len() as u32, crc32(data), data.len() as u32);
        // Version needed, flags (names in UTF-8), method (stored), time, date; then checksum, sizes and the length of the name.
        let mut head = vec![20, 0, 0, 8, 0, 0, 0, 0, 0x21, 0];
        for n in [crc, len, len] {
            head.extend_from_slice(&n.to_le_bytes());
        }
        head.extend_from_slice(&(name.len() as u16).to_le_bytes());
        head.extend_from_slice(&[0, 0]);
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&head);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        directory.extend_from_slice(b"PK\x01\x02\x14\x00");
        directory.extend_from_slice(&head);
        directory.extend_from_slice(&[0; 10]);
        directory.extend_from_slice(&at.to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
        count += 1;
    }
    let (at, len) = (out.len() as u32, directory.len() as u32);
    out.extend_from_slice(&directory);
    out.extend_from_slice(b"PK\x05\x06\x00\x00\x00\x00");
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

/// What is kept about an installed plugin besides its files.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct Kept {
    enabled: bool,
    granted: Grants,
}

/// A plugin as the plugin manager shows it: one that is installed, or one in a file that could be.
#[derive(Serialize, Clone, Debug, Default)]
pub struct Info {
    pub id: String,
    pub title: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub website: String,
    /// When it was installed or last replaced by another version, in seconds since 1970; 0 where that is not known.
    pub updated: u64,
    /// What it brings, each as its kind and title.
    pub brings: Vec<(String, String)>,
    /// Whether it brings a user interface: code that runs in the window, outside the sandbox.
    pub ui: bool,
    /// What it asks to reach outside its sandbox, and is granted once installed.
    pub asks: Grants,
    pub enabled: bool,
    /// Why it does not run, if it does not.
    pub error: Option<String>,
    /// For a file: the version of the same plugin that is installed now.
    pub replaces: Option<String>,
}

fn brings(d: &Description) -> Vec<(String, String)> {
    let of = |kind: &str, all: &[cimlens_plugin::wire::Described]| all.iter().map(|x| (kind.to_string(), x.title.clone())).collect::<Vec<_>>();
    [of("source", &d.sources), of("format", &d.formats), of("exporter", &d.exporters), of("check", &d.checks), of("command", &d.commands)].concat()
}

fn info(manifest: &Manifest, brings: Vec<(String, String)>) -> Info {
    let m = manifest.clone();
    Info { id: m.id, title: m.title, version: m.version, author: m.author, description: m.description, website: m.website, brings, ui: m.ui.is_some(), asks: m.capabilities, ..Info::default() }
}

/// The installed plugins: a folder each under `dir`. Without a folder nothing is kept and nothing can be installed.
pub struct Library {
    dir: Option<PathBuf>,
    runtime: Runtime,
    state: Mutex<BTreeMap<String, Kept>>,
    /// Why a plugin could not be loaded, by id.
    errors: Mutex<HashMap<String, String>>,
}

impl Library {
    pub fn open(dir: Option<PathBuf>, runtime: Runtime) -> Library {
        let state = dir.as_ref().and_then(|d| std::fs::read(d.join(STATE)).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Library { dir, runtime, state: Mutex::new(state), errors: Mutex::default() }
    }

    fn folder(&self, id: &str) -> Option<PathBuf> {
        self.dir.as_ref().filter(|_| usable_id(id)).map(|d| d.join(id))
    }

    fn manifest(&self, id: &str) -> Option<Manifest> {
        serde_json::from_slice(&std::fs::read(self.folder(id)?.join(MANIFEST)).ok()?).ok()
    }

    fn save(&self) -> Result<(), String> {
        let dir = self.dir.as_ref().ok_or("There is no folder to keep plugins in")?;
        let text = serde_json::to_vec_pretty(&*self.state.lock().unwrap()).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(dir).and_then(|_| std::fs::write(dir.join(STATE), text)).map_err(|e| format!("The plugins could not be kept: {e}"))
    }

    /// The installed plugins, by title.
    pub fn list(&self) -> Vec<Info> {
        let Some(dir) = &self.dir else { return Vec::new() };
        let (state, errors) = (self.state.lock().unwrap(), self.errors.lock().unwrap());
        let ids = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned());
        let mut out: Vec<Info> = ids
            .filter_map(|id| {
                let manifest = self.manifest(&id).filter(|m| m.id == id)?;
                let brings = std::fs::read(dir.join(&id).join(BRINGS)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
                let kept = state.get(&id).cloned().unwrap_or_default();
                // Installing writes the manifest anew: its age is the plugin's.
                let updated = std::fs::metadata(dir.join(&id).join(MANIFEST)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                Some(Info { enabled: kept.enabled, asks: kept.granted, error: errors.get(&id).cloned(), updated, ..info(&manifest, brings) })
            })
            .collect();
        out.sort_by_key(|i| i.title.to_lowercase());
        out
    }

    /// The ids of the plugins that are switched on.
    pub fn enabled(&self) -> Vec<String> {
        self.list().into_iter().filter(|i| i.enabled).map(|i| i.id).collect()
    }

    /// Look at a package without keeping anything of it: what it is, what it brings and what it asks for.
    /// It is run for that, granted nothing.
    pub fn inspect(&self, zip: &[u8]) -> Result<Info, String> {
        let package = Package::read(zip)?;
        let described = self.described(&package)?;
        Ok(Info { replaces: self.manifest(&package.manifest.id).map(|m| m.version), ..info(&package.manifest, brings(&described)) })
    }

    fn described(&self, package: &Package) -> Result<Description, String> {
        let plugin = self.runtime.load(package.wasm(), Grants::default())?;
        let described = plugin.description().clone();
        if described.id != package.manifest.id {
            return Err(format!("The package says it is \"{}\" and the plugin in it says \"{}\"", package.manifest.id, described.id));
        }
        Ok(described)
    }

    /// Install the package, in place of the same plugin if it is installed. It is switched on and granted what it asks for:
    /// the user was shown that (`inspect`) and said yes.
    pub fn install(&self, zip: &[u8]) -> Result<Info, String> {
        let package = Package::read(zip)?;
        let described = self.described(&package)?;
        let id = package.manifest.id.clone();
        let (dir, folder) = (self.dir.as_ref().ok_or("There is no folder to keep plugins in")?, self.folder(&id).ok_or("The plugin has no usable id")?);
        let failed = |e: std::io::Error| format!("The plugin could not be installed: {e}");
        // Written beside its place first, so that half a plugin is never taken for a whole one.
        let incoming = dir.join(format!(".incoming-{id}"));
        let _ = std::fs::remove_dir_all(&incoming);
        for (name, data) in package
            .files
            .iter()
            .map(|f| (f.0.clone(), f.1.clone()))
            .chain([(MANIFEST.to_string(), serde_json::to_vec_pretty(&package.manifest).unwrap_or_default()), (BRINGS.to_string(), serde_json::to_vec(&brings(&described)).unwrap_or_default())])
        {
            let at = incoming.join(&name);
            std::fs::create_dir_all(at.parent().unwrap_or(&incoming)).and_then(|_| std::fs::write(&at, data)).map_err(failed)?;
        }
        if folder.exists() {
            std::fs::remove_dir_all(&folder).map_err(failed)?;
        }
        std::fs::rename(&incoming, &folder).map_err(failed)?;
        self.state.lock().unwrap().insert(id.clone(), Kept { enabled: true, granted: package.manifest.capabilities.clone() });
        self.errors.lock().unwrap().remove(&id);
        self.save()?;
        Ok(Info { enabled: true, ..info(&package.manifest, brings(&described)) })
    }

    /// Switch the plugin `id` on or off.
    pub fn enable(&self, id: &str, on: bool) -> Result<(), String> {
        self.manifest(id).ok_or_else(|| format!("There is no plugin \"{id}\" installed"))?;
        self.state.lock().unwrap().entry(id.to_string()).or_default().enabled = on;
        if !on {
            self.errors.lock().unwrap().remove(id);
        }
        self.save()
    }

    /// Take the plugin `id` away, with all that was kept for it.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let folder = self.folder(id).filter(|f| f.is_dir()).ok_or_else(|| format!("There is no plugin \"{id}\" installed"))?;
        std::fs::remove_dir_all(folder).map_err(|e| format!("The plugin could not be removed: {e}"))?;
        self.state.lock().unwrap().remove(id);
        self.errors.lock().unwrap().remove(id);
        self.save()
    }

    /// The installed plugin `id`, ready to run with what it was granted. Why not is remembered for the list.
    pub fn load(&self, id: &str) -> Result<WasmPlugin, String> {
        let loaded = (|| {
            let (manifest, folder) = (self.manifest(id).ok_or("Its files are gone")?, self.folder(id).ok_or("Its files are gone")?);
            let wasm = std::fs::read(folder.join(&manifest.backend)).map_err(|e| format!("{}: {e}", manifest.backend))?;
            let granted = self.state.lock().unwrap().get(id).cloned().unwrap_or_default().granted;
            let plugin = self.runtime.load_kept(&wasm, &folder, granted)?;
            if plugin.description().id != id {
                return Err(format!("The plugin in it says it is \"{}\"", plugin.description().id));
            }
            Ok(plugin)
        })();
        let mut errors = self.errors.lock().unwrap();
        match &loaded {
            Ok(_) => errors.remove(id),
            Err(e) => errors.insert(id.to_string(), e.clone()),
        };
        loaded
    }

    /// Note why the plugin `id` does not run, for the list.
    pub fn failed(&self, id: &str, why: String) {
        self.errors.lock().unwrap().insert(id.to_string(), why);
    }

    /// Where the window finds the user interface of the plugin `id`, below the plugin's own address: the path of
    /// its module and when it was installed, so that a newer one is not taken for the one before.
    pub fn ui(&self, id: &str) -> Option<(String, u64)> {
        let ui = self.manifest(id)?.ui?;
        let installed = std::fs::metadata(self.folder(id)?.join(&ui)).and_then(|m| m.modified()).ok()?;
        Some((ui, installed.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())))
    }

    /// A file of the user interface of the plugin `id`, which is switched on: the module the package names or what lies in its folder.
    pub fn ui_file(&self, id: &str, path: &str) -> Option<Vec<u8>> {
        if !self.state.lock().unwrap().get(id).is_some_and(|k| k.enabled) || !inside(path) {
            return None;
        }
        let ui = self.manifest(id)?.ui?;
        let within = Path::new(&ui).parent().unwrap_or(Path::new(""));
        if !Path::new(path).starts_with(within) || path.ends_with(".wasm") || path.ends_with(".cwasm") {
            return None;
        }
        std::fs::read(self.folder(id)?.join(path)).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest { id: "x".into(), title: "X".into(), version: "1.0".into(), backend: "plugin.wasm".into(), ui: Some("ui/index.js".into()), ..Manifest::default() }
    }

    #[test]
    fn a_package_is_a_zip_with_what_its_manifest_names() {
        let files = vec![("plugin.wasm".to_string(), b"\0asm".to_vec()), ("ui/index.js".to_string(), b"export default {}".to_vec())];
        let package = Package::new(manifest(), files.clone()).unwrap();
        assert_eq!(Package::read(&package.pack()).unwrap(), package);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);

        assert!(Package::read(b"not a zip").is_err());
        assert!(Package::new(manifest(), files[..1].to_vec()).unwrap_err().contains("user interface"));
        assert!(Package::new(manifest(), files[1..].to_vec()).unwrap_err().contains("as the plugin"));
        assert!(Package::new(Manifest { id: "../x".into(), ..manifest() }, files.clone()).is_err());
        // Nothing in a package lands outside the plugin's folder.
        for name in ["../up", "/abs", "a/../../b", ".hidden", "plugin.json", "a\\b"] {
            let mut with = files.clone();
            with.push((name.to_string(), Vec::new()));
            assert!(Package::new(manifest(), with).is_err(), "{name}");
        }
    }
}
