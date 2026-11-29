use super::*;
use super::virtual_tab::{BUDGET, Effect, Event, VirtualTab, step};
use crate::{Cx, El, Env, GrowthSpec, KeyEvent, Mods, Runtime, ScrollSpec, col, el, text};

/// A virtual list of `count` rows between two buttons; every `every`th row holds a button
/// keyed `b{i}`, the rest only text.
struct Rows {
    count: usize,
    every: usize,
}

fn button(key: &str) -> El { el().key(key).size(30.0, 30.0).focusable(true).role("button") }

fn view(s: &Rows, _: &mut Cx<Rows>) -> El {
    col().key("root").w_full().h_full()
        .child(button("before"))
        .child(col().key("viewport").w_full().h(300.0).scroll(ScrollSpec { stick_bottom: false })
            .child(col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(s.count, 40.0,
                |_: &Rows, i| format!("r{i}").into(),
                |s: &Rows, i| {
                    let row = col().w_full().h(40.0);
                    if i % s.every == 0 { row.child(button(&format!("b{i}"))) } else { row.child(text(format!("row {i}"))) }
                })))
        .child(button("after"))
}

fn runtime(count: usize, every: usize) -> Runtime<Rows> {
    let mut rt = Runtime::new(Rows { count, every }, view, (300.0, 400.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt
}

fn focused<S: 'static>(rt: &Runtime<S>) -> String {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).unwrap_or_default()
}

fn tab<S: 'static>(rt: &mut Runtime<S>, shift: bool) -> String {
    rt.key(KeyEvent { key: Key::Tab, mods: Mods { shift, ..Default::default() } });
    rt.frame(0.0);
    focused(rt)
}

#[test]
fn tab_walks_every_row_of_a_long_virtual_list_and_back() {
    let n = 1000;
    let mut rt = runtime(n, 1);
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
    // A control every 10 rows: Tab looks through the rows between.
    let mut rt = runtime(200, 10);
    assert_eq!(tab(&mut rt, false), "before");
    for i in (0..200).step_by(10) {
        assert_eq!(tab(&mut rt, false), format!("b{i}"));
    }
    assert_eq!(tab(&mut rt, false), "after");
    // No control within the budget after row 0: Tab goes where it would without the list.
    let mut rt = runtime(2000, BUDGET * 4);
    assert_eq!(tab(&mut rt, false), "before");
    assert_eq!(tab(&mut rt, false), "b0");
    assert_eq!(tab(&mut rt, false), "after");
}

#[test]
fn a_click_elsewhere_while_tab_looks_cancels_it() {
    let mut rt = runtime(500, 1);
    assert_eq!(tab(&mut rt, false), "before");
    let (x, y) = rt.find("after").unwrap();
    rt.focus.virtual_tab = seeking(&rt, 400);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(focused(&rt), "after");
    assert_eq!(rt.focus.virtual_tab, VirtualTab::Idle);
}

/// A Tab looking in row `index` of the one list.
fn seeking(rt: &Runtime<Rows>, index: usize) -> VirtualTab {
    let list = rt.virtuals.keys().next().expect("one virtual list").clone();
    VirtualTab::Seeking(rt.virtual_row_focus(&list, index).unwrap())
}

fn only(effects: crate::machine::Effects<Effect>) -> Effect {
    let mut all: Vec<_> = effects.into_iter().collect();
    assert_eq!(all.len(), 1);
    all.remove(0)
}

#[test]
fn step_reveals_waits_moves_on_and_gives_up() {
    let rt = runtime(100, 1);
    // A row that isn't built is revealed, a few times, then given up on.
    let mut state = seeking(&rt, 50);
    for _ in 0..4 {
        assert!(matches!(only(step(&mut state, Event::Unbuilt)), Effect::Reveal { index: 50, .. }));
    }
    assert_eq!(only(step(&mut state, Event::Unbuilt)), Effect::Fallback(None));
    assert_eq!(state, VirtualTab::Idle);
    // A built row with a control is where focus goes.
    let mut state = seeking(&rt, 50);
    assert_eq!(only(step(&mut state, Event::Built { control: Some("x".into()), count: 100 })), Effect::Focus { path: "x".into(), back: false });
    assert_eq!(state, VirtualTab::Idle);
    // A row without one moves on to the next, until the list ends.
    let mut state = seeking(&rt, 98);
    assert!(matches!(only(step(&mut state, Event::Built { control: None, count: 100 })), Effect::Reveal { index: 99, .. }));
    assert_eq!(only(step(&mut state, Event::Built { control: None, count: 100 })), Effect::Fallback(None));
    // Cancelled, nothing happens; idle, nothing does either.
    let mut state = seeking(&rt, 3);
    assert!(step(&mut state, Event::Cancel).into_iter().next().is_none());
    assert!(step(&mut state, Event::Unbuilt).into_iter().next().is_none());
}
