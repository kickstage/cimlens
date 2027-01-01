//! Load CGMES files and report how long each stage took.
//!
//!   cargo run --release --example cimbench -- [--threads N] [--search TEXT]... [--show] PATH...

use cimlens::{input, view::Session};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn ms(d: Duration) -> String {
    format!("{:8.1} ms", d.as_secs_f64() * 1e3)
}

fn local(iri: &str) -> &str {
    iri.rsplit(['#', '/']).next().unwrap_or(iri)
}

fn main() {
    let mut paths = Vec::new();
    let mut searches = Vec::new();
    let mut show = false;
    let mut validate = false;
    let mut nt: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--threads" => {
                let n = args.next().and_then(|v| v.parse().ok()).expect("--threads N");
                rayon::ThreadPoolBuilder::new().num_threads(n).build_global().unwrap();
            }
            "--search" => searches.push(args.next().expect("--search TEXT")),
            "--show" => show = true,
            "--validate" => validate = true,
            "--nt" => nt = Some(PathBuf::from(args.next().expect("--nt FILE"))),
            _ => paths.push(PathBuf::from(a)),
        }
    }
    if paths.is_empty() {
        eprintln!("usage: cimbench [--threads N] [--search TEXT]... [--show] PATH...");
        std::process::exit(2);
    }

    let start = Instant::now();
    let sources = input::load(&paths).unwrap_or_else(|e| {
        eprintln!("load failed: {e}");
        std::process::exit(1);
    });
    let read = start.elapsed();
    let bytes: usize = sources.iter().map(|s| s.data.len()).sum();
    let files = sources.len();

    let (store, t) = cimlens::input::build(sources).unwrap_or_else(|e| {
        eprintln!("parse failed: {e}");
        std::process::exit(1);
    });
    let total = start.elapsed();

    let mb = bytes as f64 / 1e6;
    println!("{files} files, {mb:.1} MB of XML, {} threads", rayon::current_num_threads());
    println!("  read / inflate   {}", ms(read));
    println!("  parse            {}   ({:.0} MB/s)", ms(t.parse), mb / t.parse.as_secs_f64());
    println!("  merge            {}", ms(t.merge));
    println!("  group by id      {}", ms(t.resources));
    println!("  resolve refs     {}", ms(t.resolve));
    println!("  reverse index    {}", ms(t.reverse));
    println!("  search text      {}", ms(t.search_index));
    println!("  TOTAL            {}   ({:.0} MB/s)", ms(total), mb / total.as_secs_f64());
    println!();
    println!("{} resources, {} fragments, {} properties, {} classes+properties", store.resource_count(), store.frags.len(), store.props.len(), store.syms.len());
    println!("index memory {:.1} MB on top of the XML", store.heap_bytes() as f64 / 1e6);

    let clock = Instant::now();
    let dangling = store.dangling();
    println!("dangling references: {dangling}   ({})", ms(clock.elapsed()).trim());

    let clock = Instant::now();
    let hist = store.class_histogram();
    let took = clock.elapsed();
    let mut top: Vec<(u32, &str)> = hist.iter().zip(&store.syms).filter(|(c, _)| **c > 0).map(|(c, s)| (*c, local(s))).collect();
    top.sort_by_key(|t| std::cmp::Reverse(t.0));
    println!("class tree counts: {} classes   ({})", top.len(), ms(took).trim());
    for (count, name) in top.iter().take(8) {
        println!("  {count:>9}  {name}");
    }

    // Containment hierarchy, walked through the reverse index.
    let contains: Vec<bool> = store
        .syms
        .iter()
        .map(|s| ["#SubGeographicalRegion.Region", "#Substation.Region", "#VoltageLevel.Substation", "#Bay.VoltageLevel", "#Equipment.EquipmentContainer"].iter().any(|p| s.ends_with(p)))
        .collect();
    let clock = Instant::now();
    let mut level: Vec<u32> = (0..store.resource_count() as u32).filter(|&r| store.syms[store.class(r) as usize].ends_with("#GeographicalRegion")).collect();
    let mut sizes = Vec::new();
    while !level.is_empty() {
        sizes.push(level.len());
        level = level.iter().flat_map(|&r| store.incoming(r).iter().filter(|i| contains[i.pred as usize]).map(|i| store.frag_res[i.frag as usize])).collect();
    }
    println!("containment tree, nodes per level {sizes:?}   ({})", ms(clock.elapsed()).trim());

    for q in &searches {
        let mut best = Duration::MAX;
        let mut result = (0, Vec::new());
        for _ in 0..5 {
            let clock = Instant::now();
            result = store.search(q, 50);
            best = best.min(clock.elapsed());
        }
        println!("search {q:?}: {} hits   ({})", result.0, ms(best).trim());
        if show {
            for &r in result.1.iter().take(10) {
                println!("  {}  {}  {}", local(&store.syms[store.class(r) as usize]), store.literal(r, "#IdentifiedObject.name").unwrap_or_default(), String::from_utf8_lossy(store.id(r)));
            }
        }
    }

    if let Some(path) = nt {
        let clock = Instant::now();
        let schema = cimlens::schema::Schema::detect(&store.syms);
        let mut out = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&path).expect("create --nt file"));
        let n = cimlens::export::ntriples(&store, schema.as_ref(), &mut out).expect("write N-Triples");
        println!("wrote {n} triples to {}   ({})", path.display(), ms(clock.elapsed()).trim());
        return;
    }

    if validate {
        let mut session = Session::new(store);
        let v = session.validate();
        println!("validation: {} errors, {} warnings   ({:.1} ms)", v.errors, v.warnings, v.micros as f64 / 1e3);
        let n = session.rows(cimlens::view::ViewId::Problems, 0, 100).rows.len();
        for i in (0..n).rev() {
            session.toggle(cimlens::view::ViewId::Problems, i);
        }
        let rows = session.rows(cimlens::view::ViewId::Problems, 0, 2000).rows;
        let groups: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| r.depth == 1).map(|(i, _)| i).collect();
        for r in &rows {
            println!("  {}{:>8}  {} {}", "  ".repeat(r.depth as usize), r.kids, r.label, r.level.unwrap_or(""));
        }
        if show {
            for &g in groups.iter().rev() {
                session.toggle(cimlens::view::ViewId::Problems, g);
            }
            let rows = session.rows(cimlens::view::ViewId::Problems, 0, 2000).rows;
            let mut shown = 0;
            for r in &rows {
                if r.depth < 2 {
                    shown = 0;
                    println!("  {}{} ({})", "  ".repeat(r.depth as usize), r.label, r.kids);
                } else if shown < 2 {
                    shown += 1;
                    println!("        {} [{}]: {}", r.label, r.tag, r.path);
                }
            }
        }
        return;
    }

    if let Ok(out) = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output() {
        if let Ok(kb) = String::from_utf8_lossy(&out.stdout).trim().parse::<f64>() {
            println!("resident memory {:.0} MB", kb / 1024.0);
        }
    }
}
