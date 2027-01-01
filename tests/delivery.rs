//! A whole delivery through the store and out again. Run it with the path of
//! a delivery (a folder, a zip or files, separated by `:`) in `CIMLENS_DELIVERY`:
//!
//!     CIMLENS_DELIVERY=… cargo test --release --test delivery -- --ignored --nocapture

use cimlens::codec::{changed, render};
use cimlens::parse::{EXT, REF, SYM_MASK};
use cimlens::store::Store;
use cimlens::structure::{add_attribute, copy, delete, set_reference, travel};
use cimlens::view::Session;
use std::time::Instant;

fn class(st: &Store, res: u32) -> &str {
    let iri = &st.syms[st.class(res) as usize];
    &iri[iri.rfind('#').map_or(0, |at| at + 1)..]
}

fn first(st: &Store, name: &str, skip: usize) -> u32 {
    (0..st.resource_count() as u32).filter(|&r| class(st, r) == name).nth(skip).unwrap_or_else(|| panic!("no {name}"))
}

fn ok<T>(r: Result<T, (Session, String)>) -> T {
    r.map_err(|(_, e)| e).unwrap()
}

#[test]
#[ignore]
fn a_delivery_goes_out_as_it_came_in_but_for_what_was_changed() {
    let Ok(paths) = std::env::var("CIMLENS_DELIVERY") else { return };
    let sources = cimlens::input::load(&paths.split(':').map(Into::into).collect::<Vec<_>>()).unwrap();
    let loaded: Vec<Vec<u8>> = sources.iter().map(|s| s.data.to_vec()).collect();
    let (store, _) = cimlens::input::build(sources).unwrap();
    let graphs = store.graphs.len();
    let same = |st: &Store| (0..graphs).filter(|&g| render(st, g) != loaded[g]).count();
    assert_eq!(same(&store), 0, "untouched, every file is written as it was read");
    assert!((0..graphs).all(|g| !changed(&store, g)));
    let (objects, dangling) = (store.resource_count(), store.dangling());

    // A value: only its file differs, and by no more than the value.
    let mut s = Session::new(store);
    let name = (0..s.store.props.len()).find(|&p| s.store.syms[(s.store.props[p].pred & SYM_MASK) as usize].ends_with("IdentifiedObject.name") && s.store.props[p].len > 3).unwrap();
    let len = s.store.props[name].len as usize;
    s.store.set(vec![(name as u32, "x".repeat(len))]).unwrap();
    let g = s.store.prop_graph(name);
    assert_eq!(same(&s.store), 1);
    let out = render(&s.store, g);
    assert_eq!(out.len(), loaded[g].len());
    assert!(out.iter().zip(&loaded[g]).filter(|(a, b)| a != b).count() <= len);
    s.store.undo();

    // One of each change to the structure, on objects of the delivery.
    let st = &s.store;
    let level = first(st, "VoltageLevel", 0);
    let reference = (0..st.props.len()).find(|&p| st.props[p].pred & (REF | EXT) == REF && st.syms[(st.props[p].pred & SYM_MASK) as usize].ends_with("VoltageLevel.Substation")).unwrap();
    let other = (0..).map(|n| first(st, "Substation", n)).find(|&r| r != st.targets[reference]).unwrap();
    let clock = Instant::now();
    let (s, _) = ok(set_reference(s, reference as u32, other));
    eprintln!("set reference: {:?}", clock.elapsed());
    let touched: Vec<usize> = (0..graphs).filter(|&g| changed(&s.store, g)).collect();
    assert_eq!(touched.len(), 1);
    let out = render(&s.store, touched[0]);
    let before = &loaded[touched[0]];
    assert!(
        out.len().abs_diff(before.len()) < 8
            && out.iter().zip(before).take_while(|(a, b)| a == b).count() + 64 + out.iter().rev().zip(before.iter().rev()).take_while(|(a, b)| a == b).count() >= before.len(),
        "only the reference differs"
    );

    let clock = Instant::now();
    let breaker = first(&s.store, "Breaker", 0);
    let (s, _) = ok(add_attribute(s, breaker, "http://example.org/ext#Breaker.note", "a < b", None, "x"));
    eprintln!("add attribute: {:?}", clock.elapsed());
    let clock = Instant::now();
    let (s, copied) = ok(copy(s, level, true, "copy"));
    eprintln!("copy with what belongs to it: {:?}, {} objects more", clock.elapsed(), s.store.resource_count() - objects);
    assert!(copied.is_some() && s.store.resource_count() > objects);
    assert_eq!(s.store.dangling(), dangling);
    let clock = Instant::now();
    let (s, _) = ok(delete(s, level, true));
    eprintln!("delete with what belongs to it: {:?}, {} objects now", clock.elapsed(), s.store.resource_count());
    assert_eq!(s.store.dangling(), dangling);

    // Written, it reads as the model it is.
    let clock = Instant::now();
    let written: Vec<_> = (0..graphs).map(|g| cimlens::input::Source { name: s.store.graphs[g].name.clone(), data: cimlens::input::Buf::Owned(render(&s.store, g)) }).collect();
    eprintln!("written: {:?}, {} of {graphs} files differ from what was loaded", clock.elapsed(), written.iter().zip(&loaded).filter(|(w, l)| w.data[..] != l[..]).count());
    let (read, _) = cimlens::input::build(written).unwrap();
    assert_eq!((read.resource_count(), read.frags.len(), read.props.len(), read.dangling()), (s.store.resource_count(), s.store.frags.len(), s.store.props.len(), dangling));

    // Taken back, every file is as it was read.
    let mut s = s;
    for _ in 0..4 {
        s = ok(travel(s, true)).0;
    }
    assert_eq!(same(&s.store), 0);
    assert_eq!((s.store.resource_count(), s.store.edit_state().changes), (objects, 0));
}
