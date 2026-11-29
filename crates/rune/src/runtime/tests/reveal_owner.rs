//! A reveal resolves its key once, to the list or element that owns it, and every pass places
//! that: keys that also name something in another list or viewport move nothing there.
use super::*;
use crate::el::{GrowthSpec, ScrollSpec, row};

fn offset_at<S: 'static>(rt: &Runtime<S>, path: &str) -> f64 {
    let id = rt.nodes.iter().find(|n| n.path == path).unwrap_or_else(|| panic!("no node {path}")).id;
    rt.scrolls.get(&id).map_or(0.0, |s| s.offset)
}

/// A list whose row 2, in view, holds a second virtual list in its own viewport.
struct Nested;

fn nested(_: &Nested, _: &mut Cx<Nested>) -> El {
    col().key("root").w_full().h_full().child(col().key("outer").w_full().h(300.0).scroll(ScrollSpec { stick_bottom: false })
        .child(col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(60, 40.0,
            |_: &Nested, i| format!("r{i}").into(),
            |_: &Nested, i| {
                if i != 2 { return col().w_full().h(40.0).child(crate::text(format!("row {i}"))); }
                col().w_full().h(120.0).child(col().key("inner").w_full().h(100.0).scroll(ScrollSpec { stick_bottom: false })
                    .child(col().key("items").w_full().growth(GrowthSpec::default()).virtual_rows(1000, 20.0,
                        |_: &Nested, i| format!("i{i}").into(), |_: &Nested, i| row().h(20.0).child(crate::text(format!("item {i}"))))))
            })))
}

#[test]
fn a_full_path_reveals_the_inner_lists_row_not_the_outer_row_holding_it() {
    let mut rt = Runtime::new(Nested, nested, (300.0, 400.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    rt.update(|_, tx| tx.scroll_into_view("root/outer/rows/r2/inner/items/i700"));
    for _ in 0..6 { rt.frame(0.0); }
    assert!(offset_at(&rt, "root/outer/rows/r2/inner") > 1000.0, "the inner list showed its row");
    assert_eq!(offset_at(&rt, "root/outer"), 0.0, "the outer row holding it was in view already");
}

/// Two viewports side by side: the left one's header, stuck at its top, is keyed with the right
/// list's full path to its row r700.
struct Stuck;

fn stuck(_: &Stuck, _: &mut Cx<Stuck>) -> El {
    let left = col().key("left").w(150.0).h(100.0).scroll(ScrollSpec { stick_bottom: false })
        .child(el().key("both/#1/#0/r700").w_full().h(20.0).sticky_top(0.0))
        .children((0..30).map(|i| el().key(format!("l{i}")).w_full().h(20.0)));
    let right = col().w(150.0).h(100.0).scroll(ScrollSpec { stick_bottom: false })
        .child(col().w_full().growth(GrowthSpec::default()).virtual_rows(1000, 20.0,
            |_: &Stuck, i| format!("r{i}").into(), |_: &Stuck, i| row().h(20.0).child(crate::text(format!("row {i}")))));
    row().key("both").w_full().child(left).child(right)
}

#[test]
fn a_header_stuck_in_another_viewport_doesnt_stand_in_for_an_unbuilt_row() {
    let mut rt = Runtime::new(Stuck, stuck, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    rt.update(|_, tx| tx.scroll_to_instant("left", 0.0, 200.0));
    for _ in 0..4 { rt.frame(0.0); }
    assert!(rt.nodes.iter().position(|n| n.path == "both/left/both/#1/#0/r700").is_some_and(|i| rt.stuck[i] != 0.0), "the left header is stuck");
    rt.update(|_, tx| tx.scroll_into_view("both/#1/#0/r700"));
    for _ in 0..6 { rt.frame(0.0); }
    assert!(offset_at(&rt, "both/#1") > 1000.0, "the right list showed its row");
}

/// One list with rows keyed `folder` and, far below, `folder/file`.
struct Folders;

fn folders(_: &Folders, _: &mut Cx<Folders>) -> El {
    let key = |i: usize| match i { 0 => "folder".to_owned(), 600 => "folder/file".to_owned(), i => format!("r{i}") };
    col().key("scroll").w_full().h(100.0).scroll(ScrollSpec { stick_bottom: false })
        .child(col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(1000, 20.0,
            move |_: &Folders, i| key(i).into(), |_: &Folders, i| row().h(20.0).child(crate::text(format!("row {i}")))))
}

#[test]
fn a_mark_inside_an_unbuilt_row_names_the_longest_row_key_that_leads_it() {
    let mut rt = Runtime::new(Folders, folders, (300.0, 100.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    rt.update(|_, tx| tx.scroll_into_view("folder/file/mark"));
    for _ in 0..6 { rt.frame(0.0); }
    assert!(offset_at(&rt, "scroll") > 10_000.0, "row folder/file, not row folder: {}", offset_at(&rt, "scroll"));
}

/// A viewport `left` with an element at path `root/left/items/button` far down, and a viewport
/// `right` whose list has, far down, a row keyed `root`.
struct Scoped;

fn scoped(_: &Scoped, _: &mut Cx<Scoped>) -> El {
    let left = col().key("left").w(150.0).h(100.0).scroll(ScrollSpec { stick_bottom: false })
        .child(col().key("items").w_full().children((0..30).map(|i| el().key(format!("l{i}")).w_full().h(20.0))).child(el().key("button").w_full().h(20.0)));
    let key = |i: usize| if i == 500 { "root".to_owned() } else { format!("r{i}") };
    let right = col().key("right").w(150.0).h(100.0).scroll(ScrollSpec { stick_bottom: false })
        .child(col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(1000, 20.0,
            move |_: &Scoped, i| key(i).into(), |_: &Scoped, i| row().h(20.0).child(crate::text(format!("row {i}")))));
    row().key("root").w_full().child(left).child(right)
}

#[test]
fn a_reveal_scoped_to_one_viewport_never_moves_another() {
    let mut rt = Runtime::new(Scoped, scoped, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    // In `right` the key names row `root` (and a mark inside it); the element at that exact
    // path is in `left`, outside the scope.
    rt.update(|_, tx| tx.scroll_into_view_in("right", "root/left/items/button"));
    for _ in 0..6 { rt.frame(0.0); }
    assert_eq!(offset_at(&rt, "root/left"), 0.0, "the left viewport stays put");
    assert!(offset_at(&rt, "root/right") > 5000.0, "the right list showed its row: {}", offset_at(&rt, "root/right"));
}

/// A list whose row r40 holds, at its top, a child keyed `r40` too.
struct Twin;

fn twin(_: &Twin, _: &mut Cx<Twin>) -> El {
    col().key("list").w_full().h(100.0).scroll(ScrollSpec { stick_bottom: false })
        .child(col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(80, 40.0,
            |_: &Twin, i| format!("r{i}").into(),
            |_: &Twin, i| {
                let row = col().w_full().h(40.0);
                if i == 40 { row.child(el().key("r40").w_full().h(10.0)) } else { row.child(crate::text(format!("row {i}"))) }
            }))
}

#[test]
fn a_rows_key_centres_the_row_not_a_child_keyed_like_it() {
    // Unbuilt, then already built: both times the 40-point row sits centred, 30 points down.
    for built in [false, true] {
        let mut rt = Runtime::new(Twin, twin, (300.0, 100.0), Env::new(true, 1.0));
        for _ in 0..4 { rt.frame(0.0); }
        if built {
            rt.update(|_, tx| tx.scroll_into_view_in("list", "r40"));
            for _ in 0..4 { rt.frame(0.0); }
        }
        rt.update(|_, tx| tx.scroll_center_in_instant("list", "r40"));
        for _ in 0..4 { rt.frame(0.0); }
        let top = |path: &str| rt.elements().into_iter().find(|e| e.path == path).unwrap_or_else(|| panic!("no {path}")).rect[1];
        let row = top("list/rows/r40") - top("list");
        assert!((row - 30.0).abs() < 0.5, "the row is centred (built: {built}): its top at {row}");
    }
}
