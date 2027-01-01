//! Make a plugin package of a folder: `cimlens-pack <folder> <out.cimlensplugin>`.
//!
//! The folder holds `plugin.json` and the files it names, laid out as in the
//! package. The plugin is looked at as it would be on installing, so that
//! what comes out is known to load.

use cimlens_wasm::{Library, Manifest, Package, Runtime};
use std::path::Path;

fn files(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("{}: {e}", dir.display());
    let mut entries: Vec<_> = std::fs::read_dir(dir).map_err(failed)?.collect::<Result<_, _>>().map_err(failed)?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            files(root, &path, out)?;
        } else {
            let name = path.strip_prefix(root).unwrap_or(&path).components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            if name != "plugin.json" && !name.starts_with('.') {
                out.push((name, std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?));
            }
        }
    }
    Ok(())
}

fn pack(folder: &Path, out: &Path) -> Result<String, String> {
    let manifest = std::fs::read(folder.join("plugin.json")).map_err(|e| format!("{}: {e}", folder.join("plugin.json").display()))?;
    let manifest: Manifest = serde_json::from_slice(&manifest).map_err(|e| format!("plugin.json: {e}"))?;
    let mut all = Vec::new();
    files(folder, folder, &mut all)?;
    let packed = Package::new(manifest, all)?.pack();
    let info = Library::open(None, Runtime::new()?).inspect(&packed)?;
    std::fs::write(out, &packed).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(format!("{} {} ({} kB): {}", info.title, info.version, packed.len() / 1000, info.brings.iter().map(|b| format!("{} \"{}\"", b.0, b.1)).collect::<Vec<_>>().join(", ")))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, out] = args.as_slice() else {
        eprintln!("usage: cimlens-pack <folder> <out.cimlensplugin>");
        std::process::exit(2);
    };
    match pack(Path::new(folder), Path::new(out)) {
        Ok(said) => println!("{said}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
