use super::{BUDGET, Effect, Event, Seek, VirtualTab, step};
use crate::{Cx, El, Env, GrowthSpec, Key, KeyEvent, Mods, Runtime, ScrollSpec, TextEdit, TextStyle, col, el, text, text_input};

/// Which rows of a test list hold a control.
#[derive(Clone, Copy)]
enum Controls {
    /// Every `n`th row, from row 0.
    Every(usize),
    /// Rows from `n` on.
    From(usize),
    /// Row `n` alone.
    Only(usize),
    /// Rows `a` and `b`.
    Pair(usize, usize),
    None,
}

impl Controls {
    fn at(self, i: usize) -> bool {
        match self {
            Controls::Every(n) => i % n == 0,
            Controls::From(n) => i >= n,
            Controls::Only(n) => i == n,
            Controls::Pair(a, b) => i == a || i == b,
            Controls::None => false,
        }
    }
}

/// One or two virtual lists between buttons `before` and `after`, each in its own viewport;
/// row `i` of list `l` holds a button `{l}{i}` (`b` for the first list, `c` for the second)
/// where its `Controls` say. A field `field` sits first when there is one.
struct Rows {
    lists: Vec<(usize, Controls)>,
    edges: bool,
    field: Option<TextEdit>,
    /// `tab_index` buttons `early` (2) and `first` (1) before the lists, when on.
    ordered: bool,
}

fn button(key: &str) -> El { el().key(key).size(30.0, 30.0).focusable(true).role("button") }

fn list(name: char, count: usize, controls: Controls) -> El {
    col().key(format!("viewport-{name}")).w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false })
        .child(col().key(format!("rows-{name}")).w_full().growth(GrowthSpec::default()).virtual_rows(count, 40.0,
            move |_: &Rows, i| format!("r{i}").into(),
            move |_: &Rows, i| {
                let row = col().w_full().h(40.0);
                if controls.at(i) { row.child(button(&format!("{name}{i}"))) } else { row.child(text(format!("row {i}"))) }
            }))
}

fn view(s: &Rows, _: &mut Cx<Rows>) -> El {
    let mut root = col().key("root").w_full().h_full();
    if let Some(edit) = &s.field {
        root = root.child(text_input(edit, TextStyle::new(14.0, 400.0)).key("field").size(200.0, 30.0).on_edit(|s: &mut Rows| s.field.as_mut().unwrap()));
    }
    if s.ordered { root = root.child(button("early").tab_index(2)).child(button("first").tab_index(1)); }
    if s.edges { root = root.child(button("before")); }
    for (k, &(count, controls)) in s.lists.iter().enumerate() {
        root = root.child(list(if k == 0 { 'b' } else { 'c' }, count, controls));
    }
    if s.edges { root = root.child(button("after")); }
    root
}

fn runtime(rows: Rows) -> Runtime<Rows> {
    let mut rt = Runtime::new(rows, view, (300.0, 600.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt
}

fn one_list(count: usize, controls: Controls) -> Runtime<Rows> {
    runtime(Rows { lists: vec![(count, controls)], edges: true, field: None, ordered: false })
}

fn focused<S: 'static>(rt: &Runtime<S>) -> String {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).unwrap_or_default()
}

/// Frames until a Tab on its way through unbuilt rows lands (it reveals a few rows a frame).
fn settle(rt: &mut Runtime<Rows>) {
    for _ in 0..40 {
        rt.frame(0.0);
        if rt.focus.virtual_tab == VirtualTab::Idle { return; }
    }
    panic!("the Tab never landed");
}

fn tab(rt: &mut Runtime<Rows>, shift: bool) -> String {
    rt.key(KeyEvent { key: Key::Tab, mods: Mods { shift, ..Default::default() } });
    settle(rt);
    focused(rt)
}

#[test]
fn tab_walks_every_row_of_a_long_virtual_list_and_back() {
    let n = 1000;
    let mut rt = one_list(n, Controls::Every(1));
    assert!(rt.virtuals.values().any(|v| v.range.end < n), "the list builds only some of its rows");
    assert_eq!(tab(&mut rt, false), "before");
    for i in 0..n {
        assert_eq!(tab(&mut rt, false), format!("b{i}"), "Tab reaches row {i}");
    }
    assert_eq!(tab(&mut rt, false), "after");
    for i in (0..n).rev() {
        assert_eq!(tab(&mut rt, true), format!("b{i}"), "Shift+Tab reaches row {i}");
    }
    assert_eq!(tab(&mut rt, true), "before");
    // Shift+Tab wraps to the end, then enters the list at its last row.
    assert_eq!(tab(&mut rt, true), "after");
    assert_eq!(tab(&mut rt, true), format!("b{}", n - 1));
}

#[test]
fn tab_looks_through_rows_without_a_control_and_goes_past_its_budget() {
    let mut rt = one_list(200, Controls::Every(10));
    assert_eq!(tab(&mut rt, false), "before");
    for i in (0..200).step_by(10) {
        assert_eq!(tab(&mut rt, false), format!("b{i}"));
    }
    assert_eq!(tab(&mut rt, false), "after");
    // No control within the budget after row 0: Tab goes where it would without the list.
    let mut rt = one_list(2000, Controls::Every(BUDGET * 4));
    assert_eq!(tab(&mut rt, false), "before");
    assert_eq!(tab(&mut rt, false), "b0");
    assert_eq!(tab(&mut rt, false), "after");
}

#[test]
fn a_sparse_search_reveals_a_few_rows_a_frame() {
    let mut rt = one_list(2000, Controls::Every(BUDGET));
    assert_eq!(tab(&mut rt, false), "before");
    assert_eq!(tab(&mut rt, false), "b0");
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    rt.frame(0.0);
    assert!(matches!(rt.focus.virtual_tab, VirtualTab::Seeking(_)), "a long search goes on over frames");
    settle(&mut rt);
    assert_eq!(focused(&rt), format!("b{BUDGET}"));
}

#[test]
fn a_key_after_tab_goes_to_the_row_tab_reached() {
    let mut rt = runtime(Rows { lists: vec![(500, Controls::From(30))], edges: false, field: Some(TextEdit::default()), ordered: false });
    rt.state.field.as_mut().unwrap().focused = true;
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(focused(&rt), "field");
    // Tab into the unbuilt rows, then a letter, both before the next frame.
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.field.as_ref().unwrap().text, "", "the letter doesn't reach the field Tab left");
    assert_eq!(focused(&rt), "b30");
}

#[test]
fn tab_from_the_last_row_wraps_to_the_first() {
    let n = 300;
    let mut rt = runtime(Rows { lists: vec![(n, Controls::Every(1))], edges: false, field: None, ordered: false });
    for _ in 0..n { tab(&mut rt, false); }
    assert_eq!(focused(&rt), format!("b{}", n - 1));
    assert_eq!(tab(&mut rt, false), "b0", "round to the list's first row, not its mounted window");
    assert_eq!(tab(&mut rt, true), format!("b{}", n - 1), "and back round to its last");
}

#[test]
fn a_positive_tab_index_order_is_kept() {
    let mut rt = runtime(Rows { lists: vec![(300, Controls::Every(1))], edges: false, field: None, ordered: true });
    assert_eq!(tab(&mut rt, false), "first");
    assert_eq!(tab(&mut rt, false), "early", "index 1 then 2, though 2 comes first in the view");
    assert_eq!(tab(&mut rt, false), "b0");
}

#[test]
fn a_search_that_moves_the_window_off_the_fallback_still_lands_on_it() {
    let mut rt = one_list(600, Controls::From(500));
    rt.update(|_, tx| tx.scroll_into_view("rows-b/r500"));
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("b500")), "row 500 is in the window");
    assert_eq!(tab(&mut rt, false), "before");
    // Tab searches the list from row 0, finds nothing within the budget, and goes on to b500,
    // which the search moved out of the window.
    assert_eq!(tab(&mut rt, false), "b500");
}

#[test]
fn a_list_without_controls_passes_tab_on_to_the_next_list() {
    let mut rt = runtime(Rows { lists: vec![(20, Controls::None), (200, Controls::From(30))], edges: true, field: None, ordered: false });
    assert_eq!(tab(&mut rt, false), "before");
    assert_eq!(tab(&mut rt, false), "c30");
}

/// A modal over a background list: two buttons in the modal.
struct Modal;

fn modal_view(_: &Modal, _: &mut Cx<Modal>) -> El {
    col().key("root").w_full().h_full()
        .child(col().key("viewport").w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false })
            .child(col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(500, 40.0,
                |_: &Modal, i| format!("r{i}").into(),
                |_: &Modal, i| col().w_full().h(40.0).child(button(&format!("b{i}"))))))
        .child(col().key("modal").size(200.0, 100.0).modal(false, |_: &mut Modal| {}).child(button("m1")).child(button("m2")))
}

#[test]
fn tab_in_a_modal_leaves_a_background_list_alone() {
    let mut rt = Runtime::new(Modal, modal_view, (300.0, 600.0), Env::new(true, 2.0));
    rt.frame(0.0);
    let offset = |rt: &Runtime<Modal>| rt.scrolls.values().map(|s| s.offset).fold(0.0, f64::max);
    let before = offset(&rt);
    for shift in [false, true, true, true] {
        rt.key(KeyEvent { key: Key::Tab, mods: Mods { shift, ..Default::default() } });
        for _ in 0..10 { rt.frame(0.0); }
        assert!(["m1", "m2"].contains(&focused(&rt).as_str()), "focus stays in the modal");
    }
    assert_eq!(offset(&rt), before, "the background list didn't scroll");
}

fn only(effects: crate::machine::Effects<Effect>) -> Effect {
    let mut all: Vec<_> = effects.into_iter().collect();
    assert_eq!(all.len(), 1);
    all.remove(0)
}

#[test]
fn step_reveals_waits_moves_on_and_hands_over() {
    // A row that isn't built is revealed, a few times, then handed back.
    let mut state = VirtualTab::Seeking(Seek::for_test("list", "r50", true));
    for _ in 0..4 {
        assert_eq!(only(step(&mut state, Event::Unbuilt)), Effect::Reveal { path: "list/r50".into() });
    }
    assert!(matches!(only(step(&mut state, Event::Unbuilt)), Effect::Done(_)));
    assert_eq!(state, VirtualTab::Idle);
    // A built row with a control is where focus goes.
    let mut state = VirtualTab::Seeking(Seek::for_test("list", "r50", true));
    assert_eq!(only(step(&mut state, Event::Built { control: Some("x".into()), next: None })), Effect::Focus { path: "x".into(), back: false });
    assert_eq!(state, VirtualTab::Idle);
    // A row without one moves on to the next, until there is none.
    let mut state = VirtualTab::Seeking(Seek::for_test("list", "r98", true));
    assert_eq!(only(step(&mut state, Event::Built { control: None, next: Some("r99".into()) })), Effect::Reveal { path: "list/r99".into() });
    assert!(matches!(only(step(&mut state, Event::Built { control: None, next: None })), Effect::Done(_)));
    // An assistive client's focus looks in its one row only.
    let mut state = VirtualTab::Seeking(Seek::for_test("list", "r3", false));
    assert!(matches!(only(step(&mut state, Event::Built { control: None, next: Some("r4".into()) })), Effect::Done(_)));
    // Cancelled, nothing happens; idle, nothing does either.
    let mut state = VirtualTab::Seeking(Seek::for_test("list", "r3", true));
    assert!(step(&mut state, Event::Cancel).into_iter().next().is_none());
    assert!(step(&mut state, Event::Unbuilt).into_iter().next().is_none());
}

/// Buttons and lists in a given order: `B(key)` a button, `L(name, count, controls, inert)` a
/// virtual list in its own viewport (rows keyed `r{i}`, buttons `{name}{i}`).
#[derive(Clone)]
enum Part {
    B(&'static str),
    L(char, usize, Controls, bool),
}

struct Parts(Vec<Part>);

fn parts_view(s: &Parts, _: &mut Cx<Parts>) -> El {
    let mut root = col().key("root").w_full().h_full();
    for part in &s.0 {
        root = root.child(match part.clone() {
            Part::B(key) => button(key),
            Part::L(name, count, controls, inert) => {
                let viewport = col().key(format!("viewport-{name}")).w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false })
                    .child(col().key(format!("rows-{name}")).w_full().growth(GrowthSpec::default()).virtual_rows(count, 40.0,
                        |_: &Parts, i| format!("r{i}").into(),
                        move |_: &Parts, i| {
                            let row = col().w_full().h(40.0);
                            if controls.at(i) { row.child(button(&format!("{name}{i}"))) } else { row.child(text(format!("row {i}"))) }
                        }));
                if inert { viewport.inert() } else { viewport }
            }
        });
    }
    root
}

fn parts(list: Vec<Part>) -> Runtime<Parts> {
    let mut rt = Runtime::new(Parts(list), parts_view, (300.0, 900.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt
}

fn tab_parts(rt: &mut Runtime<Parts>, shift: bool) -> String {
    rt.key(KeyEvent { key: Key::Tab, mods: Mods { shift, ..Default::default() } });
    for _ in 0..40 {
        rt.frame(0.0);
        if rt.focus.virtual_tab == VirtualTab::Idle { break; }
    }
    focused(rt)
}

#[test]
fn a_fallback_the_search_moved_off_is_landed_before_any_later_list() {
    let mut rt = parts(vec![Part::B("before"), Part::L('b', 600, Controls::From(500), false), Part::L('c', 200, Controls::From(20), false)]);
    rt.update(|_, tx| tx.scroll_into_view("rows-b/r500"));
    rt.frame(0.0);
    assert_eq!(tab_parts(&mut rt, false), "before");
    assert_eq!(tab_parts(&mut rt, false), "b500", "not the later list's row");
}

#[test]
fn a_wrap_passes_on_to_a_list_at_the_start() {
    // Tab from the last mounted stop wraps; the control-free list at the end is searched, then
    // the list at the start, whose control isn't built yet.
    let mut rt = parts(vec![Part::L('b', 200, Controls::Only(20), false), Part::B("mid"), Part::L('c', 20, Controls::None, false)]);
    assert_eq!(tab_parts(&mut rt, false), "b20");
    assert_eq!(tab_parts(&mut rt, false), "mid");
    assert_eq!(tab_parts(&mut rt, false), "b20", "round the end, past the empty list, into the first");
}

#[test]
fn a_wrap_from_a_list_lands_on_a_control_before_it() {
    let mut rt = parts(vec![Part::B("before"), Part::L('b', 300, Controls::Every(1), false)]);
    assert_eq!(tab_parts(&mut rt, false), "before");
    for i in 0..300 { assert_eq!(tab_parts(&mut rt, false), format!("b{i}")); }
    assert_eq!(tab_parts(&mut rt, false), "before", "round the end to the button before the list, not the list's first row");
    // And the mirror: a button after the list, Shift+Tab from the first row.
    let mut rt = parts(vec![Part::L('b', 300, Controls::Every(1), false), Part::B("after")]);
    assert_eq!(tab_parts(&mut rt, false), "b0");
    assert_eq!(tab_parts(&mut rt, true), "after", "round the start to the button after the list");
}

#[test]
fn an_inert_list_is_passed_over() {
    let mut rt = parts(vec![Part::B("before"), Part::L('b', 500, Controls::Every(1), true), Part::B("after")]);
    let offsets = |rt: &Runtime<Parts>| rt.scrolls.values().map(|s| s.offset).fold(0.0, f64::max);
    assert_eq!(tab_parts(&mut rt, false), "before");
    assert_eq!(tab_parts(&mut rt, false), "after");
    assert_eq!(offsets(&rt), 0.0, "the inert list didn't scroll");
}

/// A field in each row; a label above the list says which row's field has focus.
struct Fields(Vec<TextEdit>);

fn fields_view(s: &Fields, _: &mut Cx<Fields>) -> El {
    let editing = s.0.iter().position(|e| e.focused).map_or("none".to_owned(), |i| format!("editing {i}"));
    col().key("root").w_full().h_full()
        .child(text(editing.clone()).key(format!("label-{editing}")))
        .child(button("before"))
        .child(col().key("viewport").w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false })
            .child(col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(s.0.len(), 40.0,
                |_: &Fields, i| format!("r{i}").into(),
                |s: &Fields, i| {
                    let row = col().w_full().h(40.0);
                    if i < 30 { return row.child(text(format!("row {i}"))); }
                    row.child(text_input(&s.0[i], TextStyle::new(14.0, 400.0)).key(format!("f{i}")).size(200.0, 30.0).on_edit(move |s: &mut Fields| &mut s.0[i]))
                })))
}

#[test]
fn a_view_that_reads_focus_sees_where_tab_landed() {
    let mut rt = Runtime::new(Fields((0..300).map(|_| TextEdit::default()).collect()), fields_view, (300.0, 600.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    rt.frame(0.0);
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    for _ in 0..20 { rt.frame(0.0); }
    assert_eq!(focused(&rt), "f30");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("label-editing 30")), "the view ran again with the field focused");
}

/// A list, then selectable plain text and a button after it, focus following the pointer.
struct Web;

fn web_view(_: &Web, cx: &mut Cx<Web>) -> El {
    cx.web_focus();
    col().key("root").w_full().h_full()
        .child(col().key("viewport").w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false })
            .child(col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(500, 40.0,
                |_: &Web, i| format!("r{i}").into(),
                |_: &Web, i| col().w_full().h(40.0).child(button(&format!("b{i}"))))))
        .child(text("plain").key("plain").selectable(true).size(200.0, 40.0))
        .child(button("next"))
}

#[test]
fn tab_after_a_press_on_plain_content_goes_on_from_there() {
    let mut rt = Runtime::new(Web, web_view, (300.0, 600.0), Env::new(true, 2.0));
    rt.frame(0.0);
    let (x, y) = rt.find("plain").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    for _ in 0..20 { rt.frame(0.0); }
    assert_eq!(focused(&rt), "next", "on from the press, not back into the list above it");
}

#[test]
fn a_wrap_inside_one_list_goes_round_to_its_own_first_rows() {
    // Nothing but the list: its two controls are the whole Tab order, and only one is built.
    // Within the search budget of each other going round, as Tab looks so far past a window.
    let mut rt = parts(vec![Part::L('b', 60, Controls::Pair(0, 30), false)]);
    assert_eq!(tab_parts(&mut rt, false), "b0");
    assert_eq!(tab_parts(&mut rt, false), "b30");
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("b0")), "row 0 isn't built now");
    assert_eq!(tab_parts(&mut rt, false), "b0", "round the end to the list's first rows, not back to the one built stop");
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("b30")), "row 30 isn't built now");
    assert_eq!(tab_parts(&mut rt, true), "b30", "and back round the start to its last");
}

#[test]
fn a_wrap_goes_round_to_its_own_list_past_another_without_controls() {
    // After the list with the two controls, one with rows not built and nothing to focus.
    let mut rt = parts(vec![Part::L('b', 60, Controls::Pair(0, 30), false), Part::L('c', 300, Controls::None, false)]);
    assert_eq!(tab_parts(&mut rt, false), "b0");
    assert_eq!(tab_parts(&mut rt, false), "b30");
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("b0")), "row 0 isn't built now");
    assert_eq!(tab_parts(&mut rt, false), "b0", "round the end, past the list without controls, to the first list's first rows");
}

/// A list whose row 30 holds a second virtual list, of one row, in its own viewport: the only
/// stop built there, `b30`, is inside the inner list (keyed by the string held). Row 0 holds `b0`.
struct Nest(String);

fn nest(_: &Nest, _: &mut Cx<Nest>) -> El {
    col().key("root").w_full().h_full().child(col().key("viewport-b").w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false })
        .child(col().key("rows-b").w_full().growth(GrowthSpec::default()).virtual_rows(60, 40.0,
            |_: &Nest, i| format!("r{i}").into(),
            |s: &Nest, i| {
                let row = col().w_full().h(40.0);
                match i {
                    0 => row.child(button("b0")),
                    30 => row.child(col().key("viewport-i").w_full().h(40.0).scroll(ScrollSpec { stick_bottom: false })
                        .child(col().key(s.0.clone()).w_full().growth(GrowthSpec::default()).virtual_rows(1, 40.0,
                            |_: &Nest, _| "only".into(), |_: &Nest, _| col().w_full().h(40.0).child(button("b30"))))),
                    _ => row.child(text(format!("row {i}"))),
                }
            })))
}

#[test]
fn a_wrap_from_a_list_inside_a_row_goes_round_to_the_outer_lists_first_rows() {
    // The inner list under several keys: which of the two lists a map gives first depends on
    // their paths, so some of these give the inner one first.
    for n in 0..16 {
        let mut rt = Runtime::new(Nest(format!("rows-{n}")), nest, (300.0, 600.0), Env::new(true, 2.0));
        rt.frame(0.0);
        let mut tab = || { rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() }); for _ in 0..40 { rt.frame(0.0); if rt.focus.virtual_tab == VirtualTab::Idle { break; } } focused(&rt) };
        assert_eq!(tab(), "b0");
        assert_eq!(tab(), "b30");
        assert_eq!(tab(), "b0", "round to the outer list's first rows, not back into the inner list (inner rows-{n})");
    }
}

/// Two lists whose only controls are in rows not built, plain selectable text between them.
struct WebLists;

fn web_lists(_: &WebLists, cx: &mut Cx<WebLists>) -> El {
    cx.web_focus();
    let list = |name: char| col().key(format!("viewport-{name}")).w_full().h(120.0).scroll(ScrollSpec { stick_bottom: false })
        .child(col().key(format!("rows-{name}")).w_full().growth(GrowthSpec::default()).virtual_rows(300, 40.0,
            |_: &WebLists, i| format!("r{i}").into(),
            move |_: &WebLists, i| { let row = col().w_full().h(40.0); if i == 30 { row.child(button(&format!("{name}{i}"))) } else { row.child(text(format!("row {i}"))) } }));
    col().key("root").w_full().h_full().child(list('b')).child(text("plain").key("plain").selectable(true).size(200.0, 40.0)).child(list('c'))
}

#[test]
fn tab_from_a_press_with_nothing_built_to_focus_goes_on_from_the_press() {
    let mut rt = Runtime::new(WebLists, web_lists, (300.0, 600.0), Env::new(true, 2.0));
    rt.frame(0.0);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.ends_with("30"))), "both controls start unbuilt");
    let (x, y) = rt.find("plain").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    for _ in 0..20 { rt.frame(0.0); }
    assert_eq!(focused(&rt), "c30", "the list after the press, not the one above it");
}

#[test]
fn a_search_with_a_key_behind_it_reveals_a_few_rows_a_frame() {
    let mut rt = runtime(Rows { lists: vec![(2000, Controls::Every(BUDGET))], edges: false, field: Some(TextEdit::default()), ordered: false });
    assert_eq!(tab(&mut rt, false), "field");
    assert_eq!(tab(&mut rt, false), "b0");
    // Tab on through the rows without a control, and a letter behind it, before one frame.
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    let before = rt.commits;
    rt.frame(0.0);
    let commits = rt.commits - before;
    assert!(commits <= super::REVEALS_PER_FRAME as u64 + 3, "one frame's share of reveals, not the whole search: {commits} commits");
    settle(&mut rt);
    assert_eq!(focused(&rt), format!("b{BUDGET}"));
    assert_eq!(rt.state.field.as_ref().unwrap().text, "", "the letter doesn't reach the field");
}
