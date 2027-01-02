//! Run a folder of rule files on CGMES files and report how long each took.
//!
//!   cargo run --release -p cimlens-rules --example rulebench -- [--only TEXT]... [--steps] [--stop-after SECONDS] [--findings FILE] RULES_DIR PATH...
//!
//! `--steps` also prints how far the rule at work is, and `--stop-after` stops the run as the Stop button does.
//! `--findings` writes the findings to a file, sorted, to compare two runs.

use cimlens::view::Session;
use cimlens_rules::{self as rules, RuleFile};
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let mut only: Vec<String> = Vec::new();
    let mut paths: Vec<PathBuf> = Vec::new();
    let (mut steps, mut stop_after, mut findings) = (false, None, None);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--only" => only.push(args.next().expect("--only TEXT")),
            "--steps" => steps = true,
            "--findings" => findings = Some(PathBuf::from(args.next().expect("--findings FILE"))),
            "--stop-after" => stop_after = Some(args.next().and_then(|s| s.parse::<f64>().ok()).expect("--stop-after SECONDS")),
            _ => paths.push(PathBuf::from(a)),
        }
    }
    if paths.len() < 2 {
        eprintln!("usage: rulebench [--only TEXT]... [--steps] [--stop-after SECONDS] [--findings FILE] RULES_DIR PATH...");
        std::process::exit(2);
    }
    let dir = paths.remove(0);
    let ms = |clock: Instant| format!("{:.1} ms", clock.elapsed().as_secs_f64() * 1e3);
    let sources = cimlens::input::load(&paths).expect("the files to load");
    let (store, _) = cimlens::input::build(sources).expect("a model");
    let mut session = Session::new(store);

    let mut files: Vec<RuleFile> = std::fs::read_dir(&dir)
        .expect("RULES_DIR")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "ttl"))
        .map(|e| RuleFile { name: e.file_name().to_string_lossy().into_owned(), text: std::fs::read_to_string(e.path()).unwrap_or_default() })
        .collect();
    files.sort_by(|a, b| a.name.cmp(&b.name));
    let clock = Instant::now();
    let infos: Vec<rules::FileInfo> = files.iter().map(rules::inspect).collect();
    println!("{} rule files read in {}", files.len(), ms(clock));
    let shared: Vec<_> = files.iter().zip(&infos).filter(|(_, i)| i.shared).collect();
    let chosen: Vec<_> = files.iter().zip(&infos).filter(|(_, i)| !i.shared && (only.is_empty() || only.iter().any(|o| i.name.contains(o.as_str())))).collect();
    let types: Vec<(String, String)> = infos.iter().flat_map(|i| i.datatypes.iter().cloned()).collect();
    let clock = Instant::now();
    let mut last = Instant::now();
    let out = rules::run(
        &chosen,
        &shared,
        &mut |scope| session.rule_data(scope, &types),
        &|class| session.subclasses(class),
        &mut |p| {
            // How far a rule is comes several times a second: too much for a list of times.
            if !p.rule.is_empty() {
                if steps {
                    println!("          {:<60} {} of {}", p.rule, p.rule_done, p.rule_total);
                }
                return;
            }
            println!("  [{:>3}/{}] {:<5} {:<60} +{}   {} findings", p.done, p.total, p.stage, p.file, ms(last), p.findings);
            last = Instant::now();
        },
        &|| stop_after.is_some_and(|after| clock.elapsed().as_secs_f64() >= after),
    );
    println!("rules: {} results in {}; {} skipped, {} failed, {} cut off", out.results.len(), ms(clock), out.skipped.len(), out.failed.len(), out.truncated.len());
    if out.cancelled {
        println!("stopped");
    }
    if let Some(file) = findings {
        let mut lines: Vec<String> = out.results.iter().map(|r| format!("{}\t{}\t{}\t{}\t{}\t{}", r.set, r.rule, r.level, r.focus, r.path, r.message)).collect();
        lines.sort();
        std::fs::write(&file, lines.join("\n") + "\n").expect("the findings file to be written");
    }
    for (file, why) in &out.failed {
        println!("  failed {file}: {}", why.chars().take(200).collect::<String>());
    }
    let v = session.set_rule_results(&out.results);
    println!("problems: {} errors, {} warnings", v.errors, v.warnings);
}
