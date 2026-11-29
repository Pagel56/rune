//! The accessibility tree the runtime builds, and the actions it runs.

use accesskit::{Action as Ak, ActionData, ActionRequest, Role, TreeId};
use serde_json::Value;

use crate::{Cx, El, Env, GrowthSpec, LiveRegion, Runtime, ScrollSpec, TextEdit, col, row, text, text_input};

fn find<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    if v["key"] == key { return Some(v); }
    v["children"].as_array()?.iter().find_map(|c| find(c, key))
}

fn count(v: &Value) -> usize {
    1 + v["children"].as_array().map_or(0, |c| c.iter().map(count).sum())
}

fn states(v: &Value) -> Vec<&str> {
    v["states"].as_array().map_or(Vec::new(), |s| s.iter().filter_map(Value::as_str).collect())
}

fn actions(v: &Value) -> Vec<&str> {
    v["actions"].as_array().map_or(Vec::new(), |s| s.iter().filter_map(Value::as_str).collect())
}

fn request<S>(rt: &Runtime<S>, key: &str, action: Ak, data: Option<ActionData>) -> ActionRequest {
    let tree = rt.accessibility_tree();
    let (id, _) = tree.nodes.iter().find(|(_, n)| n.author_id() == Some(key)).expect("node keyed so");
    ActionRequest { action, target_tree: TreeId::ROOT, target_node: *id, data }
}

#[derive(Default)]
struct Form {
    presses: u32,
    on: bool,
    open: bool,
    level: i32,
    name: TextEdit,
    menu: u32,
}

fn form(s: &Form, _: &mut Cx<Form>) -> El {
    col().w_full().gap(8.0)
        .child(text("Settings").key("title").role("heading").level(1))
        .child(row().key("save").role("button").focusable(true).on_press(|s: &mut Form| s.presses += 1)
            .on_secondary_press(|s: &mut Form, _, _| s.menu += 1)
            .child(text("Save")))
        .child(row().key("close").role("button").label("Close window").focusable(true).on_press(|s: &mut Form| s.presses += 10)
            .child(crate::el().key("x").role("icon").size(12.0, 12.0)))
        .child(row().key("wifi").role("switch").checked(s.on).focusable(true).on_press(|s: &mut Form| s.on = !s.on)
            .child(text("Wi-Fi")))
        .child(row().key("more").role("button").expanded(s.open).focusable(true).on_press(|s: &mut Form| s.open = !s.open)
            .child(text("More")))
        .child(crate::el().key("volume").role("slider").range_value(f64::from(s.level), 0.0, 10.0).range_step(1.0)
            .label("Volume").size(100.0, 12.0)
            .on_step(|s: &mut Form, d, _| s.level = (s.level + d).clamp(0, 10)))
        .child(text_input(&s.name, crate::tok::type_::BODY).key("name").single_line().w(200.0)
            .on_edit(|s: &mut Form| &mut s.name))
        .child(row().key("off").role("button").disabled(true).child(text("Unavailable")))
        .child(text("Saved").key("status").role("status"))
        .child(text("Decoration").key("deco").a11y_hidden())
}

fn form_rt() -> Runtime<Form> {
    let mut rt = Runtime::new(Form::default(), form, (400.0, 500.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt
}

#[test]
fn controls_report_role_name_value_states_and_actions() {
    let rt = form_rt();
    let tree = rt.accessibility_json();
    assert_eq!(tree["role"], "window");
    let title = find(&tree, "title").unwrap();
    assert_eq!((title["role"].as_str(), title["name"].as_str(), title["level"].as_u64()), (Some("heading"), Some("Settings"), Some(1)));
    let save = find(&tree, "save").unwrap();
    assert_eq!((save["role"].as_str(), save["name"].as_str()), (Some("button"), Some("Save")));
    assert!(actions(save).contains(&"click") && actions(save).contains(&"focus") && actions(save).contains(&"context-menu"));
    let close = find(&tree, "close").unwrap();
    assert_eq!(close["name"], "Close window", "an icon-only button takes its label");
    let wifi = find(&tree, "wifi").unwrap();
    assert_eq!((wifi["role"].as_str(), wifi["name"].as_str()), (Some("switch"), Some("Wi-Fi")));
    assert!(states(wifi).contains(&"unchecked"));
    let more = find(&tree, "more").unwrap();
    assert!(states(more).contains(&"collapsed") && actions(more).contains(&"expand"));
    let volume = find(&tree, "volume").unwrap();
    assert_eq!(volume["role"], "slider");
    assert_eq!(volume["range"], serde_json::json!([0.0, 0.0, 10.0, 1.0]));
    assert!(actions(volume).contains(&"increment"));
    let name = find(&tree, "name").unwrap();
    assert_eq!(name["role"], "text-input");
    assert!(actions(name).contains(&"set-value"));
    let off = find(&tree, "off").unwrap();
    assert!(states(off).contains(&"disabled") && actions(off).is_empty());
    let status = find(&tree, "status").unwrap();
    assert!(states(status).contains(&"live-polite"));
    assert!(find(&tree, "deco").is_none(), "a11y_hidden leaves the tree");
    let b = save["bounds"].as_array().unwrap();
    assert!(b[2].as_f64().unwrap() > 0.0 && b[3].as_f64().unwrap() > 0.0, "bounds in points: {b:?}");
}

#[test]
fn actions_run_the_same_handlers_as_pointer_and_keys() {
    let mut rt = form_rt();
    let click = request(&rt, "save", Ak::Click, None);
    assert!(rt.a11y_action(&click));
    rt.frame(0.0);
    assert_eq!(rt.state.presses, 1);
    let menu = request(&rt, "save", Ak::ShowContextMenu, None);
    assert!(rt.a11y_action(&menu));
    rt.frame(0.0);
    assert_eq!(rt.state.menu, 1);
    let toggle = request(&rt, "wifi", Ak::Click, None);
    rt.a11y_action(&toggle);
    rt.frame(0.0);
    assert!(rt.state.on);
    assert!(states(find(&rt.accessibility_json(), "wifi").unwrap()).contains(&"checked"));
    let expand = request(&rt, "more", Ak::Expand, None);
    assert!(rt.a11y_action(&expand));
    rt.frame(0.0);
    assert!(rt.state.open);
    let expand_again = request(&rt, "more", Ak::Expand, None);
    assert!(!rt.a11y_action(&expand_again), "expanding an open disclosure does nothing");
    for _ in 0..3 {
        let up = request(&rt, "volume", Ak::Increment, None);
        rt.a11y_action(&up);
        rt.frame(0.0);
    }
    assert_eq!(rt.state.level, 3);
    let to_seven = request(&rt, "volume", Ak::SetValue, Some(ActionData::NumericValue(7.2)));
    assert!(rt.a11y_action(&to_seven), "a slider with a step takes a number");
    rt.frame(0.0);
    assert_eq!(rt.state.level, 7, "set as steps through on_step, rounded to a step");
    let set = request(&rt, "name", Ak::SetValue, Some(ActionData::Value("Ada".into())));
    assert!(rt.a11y_action(&set));
    rt.frame(0.0);
    assert_eq!(rt.state.name.text, "Ada");
    let tree = rt.accessibility_json();
    let name = find(&tree, "name").unwrap();
    assert_eq!(name["value"], "Ada");
    assert!(states(name).contains(&"focused"), "editing focuses the field: {name}");
    let off = request(&rt, "off", Ak::Click, None);
    assert!(!rt.a11y_action(&off), "a disabled control takes no action");
}

#[test]
fn focus_moves_through_the_tree() {
    let mut rt = form_rt();
    assert_eq!(rt.accessibility_tree().focus, super::a11y_tree::ROOT);
    let focus = request(&rt, "save", Ak::Focus, None);
    assert!(rt.a11y_action(&focus));
    rt.frame(0.0);
    let tree = rt.accessibility_tree();
    assert_eq!(tree.nodes.iter().find(|(id, _)| *id == tree.focus).and_then(|(_, n)| n.author_id()), Some("save"));
}

#[test]
fn updates_send_only_what_changed_and_nothing_while_inactive() {
    let mut rt = form_rt();
    assert!(rt.a11y_update().is_none(), "no client, no tree");
    rt.a11y_activate("Form");
    let full = rt.a11y_update().expect("first update after activation");
    assert!(full.tree.is_some() && full.nodes.len() > 10);
    assert!(rt.a11y_update().is_none(), "nothing changed");
    rt.frame(0.0);
    assert!(rt.a11y_update().is_none(), "an idle frame changes nothing");
    let toggle = request(&rt, "wifi", Ak::Click, None);
    rt.a11y_action(&toggle);
    rt.frame(0.0);
    let update = rt.a11y_update().expect("the switch changed");
    assert!(update.tree.is_none());
    assert!(update.nodes.len() <= 3, "only the switch and what moved: {:?}", update.nodes.iter().map(|(_, n)| n.role()).collect::<Vec<_>>());
    assert!(update.nodes.iter().any(|(_, n)| n.author_id() == Some("wifi")));
    rt.a11y_deactivate();
    rt.frame(0.0);
    assert!(rt.a11y_update().is_none());
}

/// A window closed and opened again keeps its runtime but gets a new adapter, which AccessKit
/// may already hold active (AT-SPI turned on): its first update must hold the whole tree, or
/// AccessKit panics building the tree from it.
#[test]
fn a_reopened_surface_gets_the_whole_tree() {
    let mut rt = form_rt();
    let mut first = crate::AccessibilityLink::new();
    first.activate();
    assert!(first.service(&mut rt, "Form").expect("activated").tree.is_some());
    let toggle = request(&rt, "wifi", Ak::Click, None);
    rt.a11y_action(&toggle);
    rt.frame(0.0);
    assert!(first.service(&mut rt, "Form").expect("the switch changed").tree.is_none());
    drop(first);
    let mut second = crate::AccessibilityLink::new();
    rt.frame(0.0);
    assert!(second.service(&mut rt, "Form").is_none(), "nothing before the new client asks");
    second.activate();
    assert!(second.service(&mut rt, "Form").expect("activated").tree.is_some());
}

#[derive(Default)]
struct List {
    rows: usize,
}

fn list(s: &List, _: &mut Cx<List>) -> El {
    col().key("scroller").w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false }).child(
        col().key("rows").role("list").growth(GrowthSpec::default()).virtual_rows(s.rows, 20.0,
            |_: &List, i| format!("row-{i}").into(),
            |_: &List, i| row().role("listitem").h(20.0).child(text(format!("Entry {i}")))),
    )
}

#[test]
fn virtual_lists_report_their_size_and_rows_their_place() {
    let mut rt = Runtime::new(List { rows: 10_000 }, list, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    let tree = rt.accessibility_json();
    let rows = find(&tree, "rows").unwrap();
    assert_eq!(rows["setSize"], 10_000);
    let first = find(&tree, "row-0").unwrap();
    assert_eq!((first["position"].as_u64(), first["name"].as_str()), (Some(1), Some("Entry 0")));
    // Every row is a node: the mounted ones with their content, the rest as rows alone.
    assert_eq!(rows["children"].as_array().unwrap().len(), 10_000, "a node per row");
    assert!(count(&tree) < 10_000 + 400, "unbuilt rows are single nodes: {}", count(&tree));
    let scroller = find(&tree, "scroller").unwrap();
    assert_eq!(scroller["role"], "scroll-view");
    assert!(states(scroller).contains(&"clips") && actions(scroller).contains(&"scroll-down"));
    let down = request(&rt, "scroller", Ak::ScrollDown, None);
    assert!(rt.a11y_action(&down));
    for _ in 0..4 { rt.frame(0.0); }
    let tree = rt.accessibility_json();
    let y = find(&tree, "scroller").unwrap()["scroll"][1].as_f64().unwrap();
    assert!(y > 100.0, "a page down scrolled: {y}");
}

#[test]
fn scrolling_changes_only_the_viewport_node() {
    let mut rt = Runtime::new(List { rows: 200 }, list, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    rt.a11y_activate("List");
    rt.a11y_update();
    let down = request(&rt, "scroller", Ak::SetScrollOffset, Some(ActionData::SetScrollOffset(accesskit::Point { x: 0.0, y: 40.0 })));
    rt.a11y_action(&down);
    rt.frame(0.0);
    let update = rt.a11y_update().expect("scrolled");
    let changed: Vec<_> = update.nodes.iter().map(|(_, n)| n.author_id().unwrap_or("")).collect();
    assert!(changed.contains(&"scroller"), "{changed:?}");
    assert!(update.nodes.iter().all(|(_, n)| n.role() != Role::Label), "rows keep their content-space bounds: {changed:?}");
}

#[derive(Default)]
struct Field {
    edit: TextEdit,
}

fn field(s: &Field, _: &mut Cx<Field>) -> El {
    col().child(text_input(&s.edit, crate::tok::type_::BODY).key("note").w(300.0).on_edit(|s: &mut Field| &mut s.edit))
}

#[test]
fn text_fields_expose_lines_caret_and_selection() {
    let mut edit = TextEdit::new("hello world");
    edit.focused = true;
    edit.set_selection(0, 5);
    let mut rt = Runtime::new(Field { edit }, field, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let tree = rt.accessibility_tree();
    let (_, note) = tree.nodes.iter().find(|(_, n)| n.author_id() == Some("note")).unwrap();
    assert_eq!(note.role(), Role::MultilineTextInput);
    let runs: Vec<_> = tree.nodes.iter().filter(|(_, n)| n.role() == Role::TextRun).collect();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].1.value(), Some("hello world"));
    assert_eq!(runs[0].1.character_lengths().len(), 11);
    let sel = note.text_selection().expect("a selection");
    assert_eq!((sel.anchor.character_index, sel.focus.character_index), (0, 5));
    let positions = runs[0].1.character_positions().unwrap_or_default();
    assert!(positions.windows(2).all(|w| w[1] > w[0]), "characters advance: {positions:?}");
    // A reader moves the caret to the end of "world".
    let request = ActionRequest {
        action: Ak::SetTextSelection, target_tree: TreeId::ROOT, target_node: tree.nodes.iter().find(|(_, n)| n.author_id() == Some("note")).unwrap().0,
        data: Some(ActionData::SetTextSelection(accesskit::TextSelection {
            anchor: accesskit::TextPosition { node: runs[0].0, character_index: 11 },
            focus: accesskit::TextPosition { node: runs[0].0, character_index: 11 },
        })),
    };
    assert!(rt.a11y_action(&request));
    rt.frame(0.0);
    assert_eq!(rt.state.edit.range(), (11, 11));
}

#[test]
fn secure_fields_never_expose_their_text() {
    let edit = TextEdit::new("hunter2").secure();
    let mut rt = Runtime::new(Field { edit }, |s: &Field, _: &mut Cx<Field>| {
        col().child(text_input(&s.edit, crate::tok::type_::BODY).key("pw").single_line().label("Password").w(200.0).on_edit(|s: &mut Field| &mut s.edit))
    }, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let json = rt.accessibility_json().to_string();
    assert!(!json.contains("hunter2"), "{json}");
    let tree = rt.accessibility_json();
    let pw = find(&tree, "pw").unwrap();
    assert_eq!((pw["role"].as_str(), pw["name"].as_str()), (Some("password-input"), Some("Password")));
}

#[derive(Default)]
struct Linked {
    opened: Vec<String>,
}

#[test]
fn inline_links_are_their_own_nodes() {
    let mut rt = Runtime::new(Linked::default(), |_: &Linked, _: &mut Cx<Linked>| {
        col().child(crate::rich("Read the spec now.", vec![]).key("para").w(300.0)
            .link(crate::Link::new(9..13, "https://example.com/spec"))
            .on_link(|s: &mut Linked, id, _| s.opened.push(id.to_owned())))
    }, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let tree = rt.accessibility_json();
    let para = find(&tree, "para").unwrap();
    assert_eq!(para["name"], "Read the spec now.");
    let link = find(&tree, "https://example.com/spec").unwrap();
    assert_eq!((link["role"].as_str(), link["name"].as_str(), link["url"].as_str()), (Some("link"), Some("spec"), Some("https://example.com/spec")));
    let click = request(&rt, "https://example.com/spec", Ak::Click, None);
    assert!(rt.a11y_action(&click));
    rt.frame(0.0);
    assert_eq!(rt.state.opened, ["https://example.com/spec"]);
}

#[test]
fn modal_hides_the_background_and_live_regions_announce() {
    #[derive(Default)]
    struct M;
    let mut rt = Runtime::new(M, |_: &M, _: &mut Cx<M>| {
        col()
            .child(row().key("behind").role("button").on_press(|_: &mut M| {}).child(text("Behind")))
            .child(col().key("sheet").label("Confirm").modal(true, |_: &mut M| {})
                .child(text("Are you sure?").key("q").live_region(LiveRegion::Assertive)))
    }, (400.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.0);
    let tree = rt.accessibility_json();
    assert!(find(&tree, "behind").is_none(), "behind a modal: {tree}");
    let sheet = find(&tree, "sheet").unwrap();
    assert_eq!((sheet["role"].as_str(), sheet["name"].as_str()), (Some("dialog"), Some("Confirm")));
    assert!(states(sheet).contains(&"modal"));
    assert!(states(find(&tree, "q").unwrap_or_else(|| panic!("{tree:#}"))).contains(&"live-assertive"));
}

struct Big {
    on: Vec<bool>,
}

fn big(s: &Big, _: &mut Cx<Big>) -> El {
    col().key("big").w_full().h(600.0).scroll(ScrollSpec { stick_bottom: false }).children(s.on.iter().enumerate().map(|(i, on)| {
        row().key(format!("r{i}")).role("listitem").h(24.0).gap(8.0)
            .child(row().key("check").role("checkbox").checked(*on).focusable(true).size(16.0, 16.0)
                .on_press(move |s: &mut Big| s.on[i] = !s.on[i]))
            .child(text(format!("Row {i}: the quick brown fox")))
    }))
}

/// What the tree costs: `cargo test -p rune --profile perf a11y_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn a11y_cost() {
    super::a11y_tree::CHECK_SENT.set(false);
    let median = |mut v: Vec<f64>| { v.sort_by(f64::total_cmp); v[v.len() / 2] };
    let mut rt = Runtime::new(Big { on: vec![false; 2000] }, big, (800.0, 600.0), Env::new(true, 2.0));
    rt.frame(0.0);
    let toggle = |rt: &mut Runtime<Big>, i: usize| { rt.update(|s, _| s.on[i] = !s.on[i]); rt.frame(0.0); };
    let time = |f: &mut dyn FnMut()| { let t = std::time::Instant::now(); f(); t.elapsed().as_secs_f64() * 1e6 };
    let off: Vec<f64> = (0..30).map(|i| time(&mut || toggle(&mut rt, i))).collect();
    rt.a11y_activate("Big");
    let full: Vec<f64> = (0..10).map(|_| { rt.a11y_activate("Big"); time(&mut || { rt.a11y_update(); }) }).collect();
    let on: Vec<f64> = (0..30).map(|i| time(&mut || toggle(&mut rt, i))).collect();
    let incremental: Vec<f64> = (0..30).map(|i| { toggle(&mut rt, i); time(&mut || { rt.a11y_update(); }) }).collect();
    let idle: Vec<f64> = (0..30).map(|_| time(&mut || { rt.a11y_update(); })).collect();
    rt.pointer_move(100.0, 100.0);
    let scroll: Vec<f64> = (1..=30).map(|k| {
        rt.wheel_event(crate::WheelEvent::new(0.0, -24.0).precise(true).at(100.0, 100.0));
        rt.frame(10.0 + k as f64 / 60.0);
        let commits = rt.commits;
        let mut sent = None;
        let t = time(&mut || { sent = rt.a11y_update().map(|u| u.nodes.len()); });
        assert_eq!(rt.commits, commits);
        assert!(sent.is_some_and(|n| n > 0), "a scroll sends its viewports");
        t
    }).collect();
    let nodes = rt.accessibility_tree().nodes.len();
    println!("a11y_cost elements={} nodes={nodes} commit_us={:.0} commit_active_us={:.0} full_us={:.0} incremental_us={:.0} scroll_us={:.1} idle_turn_us={:.2}",
        rt.nodes.len(), median(off), median(on), median(full), median(incremental), median(scroll), median(idle));
}

#[test]
fn help_describes_unless_it_repeats_the_name_and_rows_point_at_their_active_descendant() {
    #[derive(Default)]
    struct H;
    let mut rt = Runtime::new(H, |_: &H, _: &mut Cx<H>| {
        col()
            .child(row().key("save").role("button").label("Save").help("Save the file").on_press(|_: &mut H| {}))
            .child(row().key("trash").role("button").label("Delete").help("Moves it to the Trash").on_press(|_: &mut H| {}))
            .child(row().key("quiet").role("button").label("Quiet").help("Hush").description("").on_press(|_: &mut H| {}))
            .child(col().key("tree").role("tree").focusable(true).active_descendant("b")
                .child(row().key("a").role("treeitem").child(text("Alpha")))
                .child(row().key("b").role("treeitem").focus_selected(true).child(text("Beta"))))
            .child(col().role("textbox").child(text_input(&TextEdit::new(""), crate::tok::type_::BODY).key("field").label("Find")))
            .child(text("Bad").key("bad").invalid(true))
    }, (400.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let tree = rt.accessibility_json();
    assert!(find(&tree, "save").unwrap()["description"].is_null(), "help that repeats the name: {tree}");
    assert_eq!(find(&tree, "trash").unwrap()["description"], "Moves it to the Trash");
    assert!(find(&tree, "quiet").unwrap()["description"].is_null());
    assert!(states(find(&tree, "b").unwrap()).contains(&"selected"), "a selected row outside a focus group: {tree}");
    let whole = rt.accessibility_tree();
    let (_, t) = whole.nodes.iter().find(|(_, n)| n.author_id() == Some("tree")).unwrap();
    let (b, _) = whole.nodes.iter().find(|(_, n)| n.author_id() == Some("b")).unwrap();
    assert_eq!(t.active_descendant(), Some(*b));
    // The box around the field joins its parent; the field is the text box.
    let field_parent_is_root = tree["children"].as_array().unwrap().iter().any(|c| c["key"] == "field");
    assert!(field_parent_is_root, "{tree}");
    let (_, bad) = whole.nodes.iter().find(|(_, n)| n.author_id() == Some("bad")).unwrap();
    assert_eq!(bad.invalid(), Some(accesskit::Invalid::True));
}

#[test]
fn updates_report_structure_and_motion_beyond_accesskit_events() {
    let mut rt = Runtime::new(List { rows: 200 }, list, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    rt.a11y_activate("List");
    rt.a11y_update();
    rt.update(|s, _| s.rows = 3);
    for _ in 0..4 { rt.frame(0.0); }
    rt.a11y_update();
    assert!(rt.a11y_changes().structure, "rows went");
    rt.pointer_move(50.0, 50.0);
    rt.update(|s, _| s.rows = 200);
    for _ in 0..4 { rt.frame(0.0); }
    rt.a11y_update();
    rt.wheel_event(crate::WheelEvent::new(0.0, -30.0).precise(true).at(50.0, 50.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.a11y_update().is_some(), "a scroll sends its viewport");
    assert!(rt.a11y_changes().moved, "a scroll moves boxes");
}


/// A list whose rows each hold a button `b{i}`, named for assistive technology while unbuilt.
fn list_with_controls(s: &List, _: &mut Cx<List>) -> El {
    col().key("scroller").w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false }).child(
        col().key("rows").role("list").growth(GrowthSpec::default()).virtual_rows(s.rows, 20.0,
            |_: &List, i| format!("row-{i}").into(),
            |_: &List, i| row().role("listitem").h(20.0).child(crate::el().key(format!("b{i}")).size(20.0, 20.0).focusable(true).role("button").label(format!("Open {i}"))))
            .virtual_row_label(|_: &List, i| format!("Entry {i}")),
    )
}

fn list_items(tree: &accesskit::TreeUpdate) -> Vec<(accesskit::NodeId, &accesskit::Node)> {
    tree.nodes.iter().filter(|(_, n)| n.role() == Role::ListItem).map(|(id, n)| (*id, n)).collect()
}

#[test]
fn every_row_of_a_virtual_list_is_in_the_tree_in_order() {
    let mut rt = Runtime::new(List { rows: 1000 }, list_with_controls, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    let tree = rt.accessibility_tree();
    let items = list_items(&tree);
    let mut places: Vec<usize> = items.iter().filter_map(|(_, n)| n.position_in_set()).collect();
    places.sort_unstable();
    assert_eq!(places, (0..1000).collect::<Vec<_>>(), "each row once, in its place");
    assert!(items.iter().all(|(_, n)| n.size_of_set() == Some(1000) || n.position_in_set().is_some()));
    let last = items.iter().find(|(_, n)| n.position_in_set() == Some(999)).unwrap().1;
    assert_eq!(last.label(), Some("Entry 999"), "an unbuilt row goes by its label");
    assert!(last.supports_action(Ak::Focus) && last.supports_action(Ak::ScrollIntoView));
    // The list's children run in row order: built rows sit between the unbuilt ones.
    let by_id: std::collections::HashMap<_, _> = tree.nodes.iter().map(|(id, n)| (*id, n)).collect();
    let list = &tree.nodes.iter().find(|(_, n)| n.author_id() == Some("rows")).unwrap().1;
    let order: Vec<usize> = list.children().iter().filter_map(|c| by_id[c].position_in_set()).collect();
    assert_eq!(order, (0..1000).collect::<Vec<_>>());
}

#[test]
fn focusing_an_unbuilt_row_builds_it_and_focuses_its_control() {
    let mut rt = Runtime::new(List { rows: 1000 }, list_with_controls, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    let tree = rt.accessibility_tree();
    let (row, node) = list_items(&tree).into_iter().find(|(_, n)| n.position_in_set() == Some(700)).unwrap();
    assert!(node.author_id().is_none(), "row 700 isn't built yet");
    assert!(rt.a11y_action(&ActionRequest { action: Ak::Focus, target_tree: TreeId::ROOT, target_node: row, data: None }));
    for _ in 0..4 { rt.frame(0.0); }
    let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert_eq!(focused.as_deref(), Some("b700"));
    // Asking only to see a row builds and shows it, without moving focus into it.
    let tree = rt.accessibility_tree();
    let (row, _) = list_items(&tree).into_iter().find(|(_, n)| n.position_in_set() == Some(20)).unwrap();
    assert!(rt.a11y_action(&ActionRequest { action: Ak::ScrollIntoView, target_tree: TreeId::ROOT, target_node: row, data: None }));
    for _ in 0..4 { rt.frame(0.0); }
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("b20")));
    let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert_ne!(focused.as_deref(), Some("b20"));
}

#[test]
fn an_update_after_scrolling_sends_only_the_rows_that_changed() {
    let mut rt = Runtime::new(List { rows: 1000 }, list_with_controls, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    rt.a11y_activate("List");
    let full = rt.a11y_update().expect("first update").nodes.len();
    assert!(full > 1000);
    let down = request(&rt, "scroller", Ak::SetScrollOffset, Some(ActionData::SetScrollOffset(accesskit::Point { x: 0.0, y: 2000.0 })));
    rt.a11y_action(&down);
    for _ in 0..4 { rt.frame(0.0); }
    let update = rt.a11y_update().expect("scrolled");
    assert!(update.nodes.len() < 200, "only rows that mounted or left, not the list: {} of {full}", update.nodes.len());
}

#[test]
fn ten_thousand_rows_build_their_tree_in_bounded_time() {
    super::a11y_tree::CHECK_SENT.set(false);
    let mut rt = Runtime::new(List { rows: 10_000 }, list_with_controls, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    rt.a11y_activate("List");
    let start = std::time::Instant::now();
    let full = rt.a11y_update().expect("first update").nodes.len();
    let first = start.elapsed();
    rt.invalidate();
    rt.frame(0.0);
    let start = std::time::Instant::now();
    let _ = rt.a11y_update();
    let again = start.elapsed();
    super::a11y_tree::CHECK_SENT.set(true);
    eprintln!("10k rows: first tree {first:?} ({full} nodes), a commit's update {again:?}");
    assert!(full > 10_000);
    assert!(first.as_millis() < 3000 && again.as_millis() < 3000, "first {first:?}, again {again:?}");
}

/// Rows keyed by `keys`, each with a button `b-{key}` except those in `bare`; `quiet` rows'
/// buttons take no Tab (`tab_index(-1)`). Labels count their calls.
#[derive(Default)]
struct Keyed {
    keys: Vec<String>,
    bare: Vec<String>,
    quiet: Vec<String>,
    label_calls: std::cell::Cell<usize>,
}

fn keyed_list(s: &Keyed) -> El {
    col().role("list").growth(GrowthSpec::default()).virtual_rows(s.keys.len(), 20.0,
        |s: &Keyed, i| s.keys[i].as_str().into(),
        |s: &Keyed, i| {
            let key = &s.keys[i];
            let row = row().role("listitem").h(20.0);
            if s.bare.contains(key) { return row.child(text(format!("Text {key}"))); }
            let button = crate::el().key(format!("b-{key}")).size(20.0, 20.0).focusable(true).role("button");
            row.child(if s.quiet.contains(key) { button.tab_index(-1) } else { button })
        })
        .virtual_row_label(|s: &Keyed, i| { s.label_calls.set(s.label_calls.get() + 1); format!("Row {}", s.keys[i]) })
}

fn keyed(s: &Keyed, _: &mut Cx<Keyed>) -> El {
    col().key("scroller").w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false }).child(keyed_list(s).key("rows"))
}

fn keyed_runtime(n: usize) -> Runtime<Keyed> {
    let keys = (0..n).map(|i| format!("k{i}")).collect();
    let mut rt = Runtime::new(Keyed { keys, ..Default::default() }, keyed, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    rt
}

fn row_node(rt: &Runtime<Keyed>, label: &str) -> accesskit::NodeId {
    rt.accessibility_tree().nodes.iter().find(|(_, n)| n.label() == Some(label)).map(|(id, _)| *id).unwrap_or_else(|| panic!("no node {label}"))
}

fn focused_key<S: 'static>(rt: &Runtime<S>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

#[test]
fn unbuilt_rows_have_distinct_ids_that_stay_with_their_keys() {
    let mut rt = keyed_runtime(500);
    let tree = rt.accessibility_tree();
    let ids: std::collections::HashSet<_> = list_items(&tree).iter().map(|(id, _)| *id).collect();
    assert_eq!(ids.len(), list_items(&tree).len(), "no two rows share an id");
    let before = row_node(&rt, "Row k400");
    rt.update(|s, _| s.keys.reverse());
    for _ in 0..4 { rt.frame(0.0); }
    assert_eq!(row_node(&rt, "Row k400"), before, "a row keeps its id when the list reorders");
}

#[test]
fn built_and_unbuilt_rows_both_tell_their_place_in_the_whole_list() {
    let mut rt = keyed_runtime(300);
    let place = |rt: &Runtime<Keyed>| {
        let tree = rt.accessibility_json();
        let built = find(&tree, "k0").unwrap();
        (built["position"].as_u64(), built["setSize"].as_u64())
    };
    assert_eq!(place(&rt), (Some(1), Some(300)), "a built row says where it is and of how many");
    let far = rt.accessibility_tree().nodes.iter().find(|(_, n)| n.label() == Some("Row k299")).map(|(_, n)| n.size_of_set()).unwrap();
    assert_eq!(far, Some(300), "as a row outside the window does");
    rt.update(|s, _| s.keys.push("k300".into()));
    for _ in 0..4 { rt.frame(0.0); }
    assert_eq!(place(&rt), (Some(1), Some(301)), "a built row's count follows the list");
    // And an update, not only a fresh tree, carries the new count to a built row.
    rt.a11y_activate("Keyed");
    rt.a11y_update().expect("first update");
    rt.update(|s, _| s.keys.push("k301".into()));
    for _ in 0..4 { rt.frame(0.0); }
    let update = rt.a11y_update().expect("an update");
    let built = update.nodes.iter().find(|(id, n)| id.0 >> 63 == 0 && n.role() == accesskit::Role::ListItem && n.position_in_set() == Some(0));
    assert_eq!(built.map(|(_, n)| n.size_of_set()), Some(Some(302)), "the update resends the built first row with the new count");
}

#[test]
fn focus_on_an_unbuilt_row_follows_its_key_through_a_reorder() {
    let mut rt = keyed_runtime(1000);
    let row = row_node(&rt, "Row k700");
    assert!(rt.a11y_action(&ActionRequest { action: Ak::Focus, target_tree: TreeId::ROOT, target_node: row, data: None }));
    // The list reorders before the frame that carries the focus out.
    rt.update(|s, _| s.keys.rotate_left(10));
    for _ in 0..6 { rt.frame(0.0); }
    assert_eq!(focused_key(&rt).as_deref(), Some("b-k700"));
}

#[test]
fn assistive_focus_stays_in_its_row_and_reaches_any_control_in_it() {
    let mut rt = keyed_runtime(1000);
    rt.update(|s, _| { s.bare = vec!["k500".into()]; s.quiet = vec!["k600".into()]; });
    for _ in 0..4 { rt.frame(0.0); }
    // A row without a control: focus doesn't wander to the next row's.
    let row = row_node(&rt, "Row k500");
    assert!(rt.a11y_action(&ActionRequest { action: Ak::Focus, target_tree: TreeId::ROOT, target_node: row, data: None }));
    for _ in 0..6 { rt.frame(0.0); }
    assert_ne!(focused_key(&rt).as_deref(), Some("b-k501"));
    // A control Tab skips (`tab_index(-1)`) still takes an assistive client's focus.
    let row = row_node(&rt, "Row k600");
    assert!(rt.a11y_action(&ActionRequest { action: Ak::Focus, target_tree: TreeId::ROOT, target_node: row, data: None }));
    for _ in 0..6 { rt.frame(0.0); }
    assert_eq!(focused_key(&rt).as_deref(), Some("b-k600"));
}

/// The scroll offset of the viewport at `path`.
fn offset_at<S: 'static>(rt: &Runtime<S>, path: &str) -> f64 {
    let id = rt.nodes.iter().find(|n| n.path == path).unwrap_or_else(|| panic!("no node {path}")).id;
    rt.scrolls.get(&id).map_or(0.0, |s| s.offset)
}

/// Two lists with the same row keys, each in its own scroll, under one keyed parent.
fn twins(s: &Keyed, _: &mut Cx<Keyed>) -> El {
    let scroll = || col().w_full().h(100.0).scroll(ScrollSpec { stick_bottom: false });
    col().key("both").w_full().child(scroll().child(keyed_list(s))).child(scroll().child(keyed_list(s)))
}

#[test]
fn showing_an_unbuilt_row_scrolls_its_own_list() {
    let keys = (0..1000).map(|i| format!("k{i}")).collect();
    let mut rt = Runtime::new(Keyed { keys, ..Default::default() }, twins, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    let tree = rt.accessibility_tree();
    // The second list's row k700: the later of the two nodes so named.
    let rows: Vec<_> = tree.nodes.iter().filter(|(_, n)| n.label() == Some("Row k700")).map(|(id, _)| *id).collect();
    assert_eq!(rows.len(), 2);
    let second = *rows.iter().max_by_key(|id| id.0 & 0x7FFF_FFFF_0000_0000).unwrap();
    assert!(rt.a11y_action(&ActionRequest { action: Ak::ScrollIntoView, target_tree: TreeId::ROOT, target_node: second, data: None }));
    for _ in 0..6 { rt.frame(0.0); }
    assert_eq!(offset_at(&rt, "both/#0"), 0.0, "the first list didn't move");
    assert!(offset_at(&rt, "both/#1") > 1000.0, "the second list scrolled to its row");
}

#[test]
fn two_rows_asked_for_before_one_frame_are_both_shown() {
    let keys = (0..1000).map(|i| format!("k{i}")).collect();
    let mut rt = Runtime::new(Keyed { keys, ..Default::default() }, twins, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    let row = |rt: &Runtime<Keyed>, label: &str, second: bool| {
        let tree = rt.accessibility_tree();
        let ids = tree.nodes.iter().filter(|(_, n)| n.label() == Some(label)).map(|(id, _)| *id);
        if second { ids.max_by_key(|id| id.0 & 0x7FFF_FFFF_0000_0000) } else { ids.min_by_key(|id| id.0 & 0x7FFF_FFFF_0000_0000) }.unwrap()
    };
    let (first, second) = (row(&rt, "Row k700", false), row(&rt, "Row k800", true));
    for node in [first, second] {
        assert!(rt.a11y_action(&ActionRequest { action: Ak::ScrollIntoView, target_tree: TreeId::ROOT, target_node: node, data: None }));
    }
    for _ in 0..6 { rt.frame(0.0); }
    assert!(offset_at(&rt, "both/#0") > 1000.0, "the first list showed its row");
    assert!(offset_at(&rt, "both/#1") > 1000.0, "and the second its own");
}

#[test]
fn reading_the_tree_between_a_model_change_and_a_frame_is_safe() {
    let mut rt = keyed_runtime(300);
    rt.update(|s, _| { s.keys.truncate(10); });
    // The labels were read at layout for the rows then; nothing calls them with the new model.
    let tree = rt.accessibility_tree();
    assert!(!list_items(&tree).is_empty());
    rt.frame(0.0);
    assert_eq!(list_items(&rt.accessibility_tree()).len(), 10);
}

#[test]
fn a_focus_change_reads_no_labels_again() {
    let mut rt = keyed_runtime(5000);
    rt.a11y_activate("List");
    rt.a11y_update();
    let calls = rt.state.label_calls.get();
    assert!(calls >= 5000, "labels read once at layout: {calls}");
    rt.key(crate::KeyEvent { key: crate::Key::Tab, mods: Default::default() });
    for _ in 0..4 { rt.frame(0.0); }
    rt.a11y_update();
    assert_eq!(rt.state.label_calls.get(), calls, "a focus move reads no row's label");
}

#[test]
fn a_full_path_reveal_finds_a_key_that_holds_a_slash() {
    let mut keys: Vec<String> = (0..1000).map(|i| format!("k{i}")).collect();
    keys[600] = "folder".into();
    keys[900] = "folder/file".into();
    let mut rt = Runtime::new(Keyed { keys, ..Default::default() }, keyed, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    let list = rt.virtuals.keys().next().unwrap().clone();
    rt.update(|_, tx| tx.scroll_into_view(format!("{list}/folder/file")));
    for _ in 0..4 { rt.frame(0.0); }
    let range = rt.virtuals[&list].range.clone();
    assert!(range.contains(&900) && !range.contains(&600), "row 900 (folder/file), not 600 (folder): {range:?}");
}

/// A `virtualize` list whose rows are its children, labelled by `names`; `version` bumps.
#[derive(Default)]
struct Children { names: Vec<String>, version: u64, plain: bool }

fn children(s: &Children, _: &mut Cx<Children>) -> El {
    let rows = col().key("rows").role("list");
    // The column in its place holds what a plain list does when empty: unkeyed text.
    let list = if s.plain {
        rows.h(150.0).child(text("Empty"))
    } else {
        rows.growth(GrowthSpec::default()).virtualize(20.0)
            .children(s.names.iter().enumerate().map(|(i, _)| row().key(format!("r{i}")).role("listitem").h(20.0).child(text(format!("Row {i}")))))
            .virtual_rows_version(s.version)
            .virtual_row_label(|s: &Children, i| s.names[i].clone())
    };
    col().key("scroller").w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false }).child(list)
}

#[test]
fn a_virtualize_list_reads_its_labels_again_on_a_version_bump() {
    let names = (0..500).map(|i| format!("Name {i}")).collect();
    let mut rt = Runtime::new(Children { names, ..Default::default() }, children, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    assert!(rt.accessibility_tree().nodes.iter().any(|(_, n)| n.label() == Some("Name 400")));
    rt.update(|s, _| { s.names[400] = "Renamed".into(); s.version += 1; });
    for _ in 0..4 { rt.frame(0.0); }
    assert!(rt.accessibility_tree().nodes.iter().any(|(_, n)| n.label() == Some("Renamed")), "the bump read the label again");
}

#[test]
fn a_list_replaced_at_its_path_leaves_no_rows_behind() {
    let names = (0..500).map(|i| format!("Name {i}")).collect();
    let mut rt = Runtime::new(Children { names, ..Default::default() }, children, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    assert!(list_items(&rt.accessibility_tree()).len() >= 500);
    rt.update(|s, _| s.plain = true);
    for _ in 0..4 { rt.frame(0.0); }
    assert!(list_items(&rt.accessibility_tree()).is_empty(), "the plain column in its place has no rows");
    assert!(find(&rt.accessibility_json(), "rows").unwrap()["setSize"].is_null(), "nor the list's size");
}

#[test]
fn a_plain_column_in_a_lists_place_springs_to_its_frame() {
    let names = (0..500).map(|i| format!("Name {i}")).collect();
    let mut rt = Runtime::new(Children { names, ..Default::default() }, children, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    // The list is as tall as its rows; the column in its place is 150 points.
    let height = |rt: &Runtime<Children>| rt.presented("rows").unwrap().0[3];
    assert!(height(&rt) > 1000.0, "the list is its rows' height: {}", height(&rt));
    rt.update(|s, _| s.plain = true);
    rt.frame(1.0 / 60.0);
    assert!(height(&rt) > 151.0, "the column shrinks on its spring, not at once: {}", height(&rt));
    for _ in 0..240 { rt.frame(1.0 / 60.0); }
    assert!((height(&rt) - 150.0).abs() < 0.5, "and lands: {}", height(&rt));
}

/// A list that is a virtual list while the element `probe` reads short. `tall` makes the probe
/// tall: the commit that changes it builds the list in its first pass, from the height the last
/// layout read, and an empty growth stack at its path in the second, from the new one.
struct Passes { tall: bool }

fn passes(s: &Passes, cx: &mut Cx<Passes>) -> El {
    let short = cx.layout_size("probe").is_none_or(|size| size[1] < 100.0);
    let rows = col().key("rows").role("list").growth(GrowthSpec::default());
    let rows = if !short { rows } else {
        rows.virtual_rows(500, 20.0, |_: &Passes, i| format!("r{i}").into(), |_: &Passes, i| row().role("listitem").h(20.0).child(text(format!("Row {i}"))))
            .virtual_row_label(|_: &Passes, i| format!("Row {i}"))
    };
    col().key("root").w_full()
        .child(crate::el().key("probe").w_full().h(if s.tall { 150.0 } else { 10.0 }))
        .child(col().key("scroller").w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false }).child(rows))
}

#[test]
fn a_list_an_earlier_pass_built_is_gone_when_the_last_pass_replaced_it() {
    let mut rt = Runtime::new(Passes { tall: false }, passes, (300.0, 400.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    assert!(list_items(&rt.accessibility_tree()).len() >= 500, "a list while the probe is short");
    let commits = rt.commits;
    rt.update(|s, _| s.tall = true);
    rt.frame(0.0);
    assert_eq!(rt.commits, commits + 1, "one commit, in two passes");
    assert!(list_items(&rt.accessibility_tree()).is_empty(), "no rows from the first pass's list");
}

/// One list that becomes an empty growth stack at the same key when `plain`, and a second
/// list beside it, each in its own scroll.
struct Swap { plain: bool }

fn swap(s: &Swap, _: &mut Cx<Swap>) -> El {
    let one = col().key("one").role("list").growth(GrowthSpec::default());
    let one = if s.plain { one } else { one.virtual_rows(500, 20.0, |_: &Swap, i| format!("a{i}").into(), |_: &Swap, i| row().role("listitem").h(20.0).child(text(format!("A {i}")))) };
    let two = col().key("two").role("list").growth(GrowthSpec::default())
        .virtual_rows(500, 20.0, |_: &Swap, i| format!("z{i}").into(), |_: &Swap, i| row().role("listitem").h(20.0).child(text(format!("Z {i}"))));
    let scroll = |key: &str| col().key(key).w_full().h(100.0).scroll(ScrollSpec { stick_bottom: false });
    col().key("root").w_full().child(scroll("s1").child(one)).child(scroll("s2").child(two))
}

#[test]
fn scrolling_another_list_doesnt_bring_back_a_replaced_ones_rows() {
    let mut rt = Runtime::new(Swap { plain: false }, swap, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    rt.update(|s, _| s.plain = true);
    // The old rows leave on their exit.
    for _ in 0..20 { rt.frame(0.1); }
    let ghosts = |rt: &Runtime<Swap>| rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with('a') && k[1..].parse::<usize>().is_ok()).collect::<Vec<_>>();
    assert!(ghosts(&rt).is_empty(), "the replaced list's rows left: {:?}", ghosts(&rt));
    // A wheel over the second list: only its window moves, the commit that remounts rows alone.
    let frame = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("s2")).unwrap().rect;
    for _ in 0..10 { rt.wheel(frame[0] + frame[2] / 2.0, frame[1] + frame[3] / 2.0, -400.0); rt.frame(1.0 / 60.0); }
    for _ in 0..30 { rt.frame(1.0 / 60.0); }
    assert!(offset_at(&rt, "root/s2") > 0.0, "the second list scrolled");
    assert!(ghosts(&rt).is_empty(), "the replaced list's rows stay gone: {:?}", ghosts(&rt));
    assert!(!list_items(&rt.accessibility_tree()).iter().any(|(_, n)| n.label().is_some_and(|l| l.starts_with("A "))));
}

/// Two `virtualize` lists with the same row keys under one keyed parent; each selects a row and
/// reveals it.
/// `both`: each list's first row is keyed `both`, as their keyed parent is. `literal`: the
/// first list's second row is keyed with the second list's full path to its row r700.
struct Selected { first: usize, second: usize, both: bool, literal: bool }

fn selected(s: &Selected, _: &mut Cx<Selected>) -> El {
    let (both, literal) = (s.both, s.literal);
    let list = move |pick: usize, first: bool| col().growth(GrowthSpec::default()).virtualize(20.0).reveal_selected(true)
        .children((0..1000).map(move |i| {
            let key = if both && i == 0 { "both".to_owned() } else if literal && first && i == 1 { "both/#1/#0/r700".to_owned() } else { format!("r{i}") };
            row().key(key).h(20.0).focus_selected(i == pick).child(text(format!("Row {i}")))
        }));
    let scroll = || col().w_full().h(100.0).scroll(ScrollSpec { stick_bottom: false });
    col().key("both").w_full().child(scroll().child(list(s.first, true))).child(scroll().child(list(s.second, false)))
}

#[test]
fn revealing_a_selected_row_scrolls_its_own_list() {
    for (both, literal) in [(false, false), (true, false), (false, true)] {
        // With `both`, the first list's row keyed like the lists' parent mustn't take the reveal;
        // with `literal`, nor its row keyed with the second list's full path to the row.
        let mut rt = Runtime::new(Selected { first: 0, second: 0, both, literal }, selected, (300.0, 200.0), Env::new(true, 1.0));
        for _ in 0..4 { rt.frame(0.0); }
        rt.update(|s, _| s.second = 700);
        for _ in 0..6 { rt.frame(0.0); }
        assert_eq!(offset_at(&rt, "both/#0"), 0.0, "the first list didn't move (both: {both})");
        assert!(offset_at(&rt, "both/#1") > 1000.0, "the second list showed its selected row (both: {both})");
    }
}

/// Two lists that scroll both ways, each in its own viewport under one keyed parent; the first
/// list's second row holds, past the viewport's right edge, an element keyed with the second
/// list's full path to its row r700.
struct Across { second: usize }

fn across(s: &Across, _: &mut Cx<Across>) -> El {
    let list = |pick: usize, first: bool| col().growth(GrowthSpec::default()).virtualize(20.0).reveal_selected(true)
        .children((0..1000).map(move |i| {
            let row = row().key(format!("r{i}")).h(20.0).focus_selected(i == pick);
            if first && i == 1 { row.child(crate::el().w(600.0).h(20.0)).child(crate::el().key("both/#1/#0/r700").w(100.0).h(20.0)) } else { row.w(200.0).child(text(format!("Row {i}"))) }
        }));
    let scroll = || col().w(300.0).h(100.0).scroll_xy();
    col().key("both").w_full().child(scroll().child(list(0, true))).child(scroll().child(list(s.second, false)))
}

#[test]
fn an_element_keyed_like_another_lists_row_takes_neither_of_its_reveals() {
    let mut rt = Runtime::new(Across { second: 0 }, across, (300.0, 200.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    rt.update(|s, _| s.second = 700);
    // While the second list follows its row down, the first doesn't move at any frame.
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
        assert_eq!(offset_at(&rt, "both/#0"), 0.0, "the first list doesn't follow down");
    }
    let x = |path: &str| {
        let id = rt.nodes.iter().find(|n| n.path == path).unwrap().id;
        rt.scrolls.get(&id).map_or(0.0, |s| s.x.offset)
    };
    assert_eq!(x("both/#0"), 0.0, "the first list doesn't scroll across to the element");
    assert_eq!(offset_at(&rt, "both/#0"), 0.0, "nor down");
    assert!(offset_at(&rt, "both/#1") > 1000.0, "the second list showed its row");
}

/// A list and, when `open`, a modal over it.
#[derive(Default)]
struct Behind { keyed: Keyed, open: bool }

fn behind(s: &Behind, _: &mut Cx<Behind>) -> El {
    let list = col().role("list").growth(GrowthSpec::default()).virtual_rows(s.keyed.keys.len(), 20.0,
        |s: &Behind, i| s.keyed.keys[i].as_str().into(),
        |s: &Behind, i| row().role("listitem").h(20.0).child(crate::el().key(format!("b-{}", s.keyed.keys[i])).size(20.0, 20.0).focusable(true).role("button")))
        .virtual_row_label(|s: &Behind, i| format!("Row {}", s.keyed.keys[i]));
    let mut root = col().key("root").w_full().child(col().key("scroller").w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false }).child(list.key("rows")));
    if s.open { root = root.child(col().key("modal").size(100.0, 50.0).modal(false, |_: &mut Behind| {}).child(crate::el().key("ok").size(20.0, 20.0).focusable(true).role("button"))); }
    root
}

#[test]
fn a_row_behind_a_modal_takes_no_action() {
    let keys = (0..1000).map(|i| format!("k{i}")).collect();
    let mut rt = Runtime::new(Behind { keyed: Keyed { keys, ..Default::default() }, open: false }, behind, (300.0, 300.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    // A client keeps the id of an unbuilt row, then a modal opens.
    let row = rt.accessibility_tree().nodes.iter().find(|(_, n)| n.label() == Some("Row k700")).map(|(id, _)| *id).unwrap();
    rt.update(|s, _| s.open = true);
    for _ in 0..4 { rt.frame(0.0); }
    assert!(!rt.a11y_action(&ActionRequest { action: Ak::ScrollIntoView, target_tree: TreeId::ROOT, target_node: row, data: None }));
    assert!(!rt.a11y_action(&ActionRequest { action: Ak::Focus, target_tree: TreeId::ROOT, target_node: row, data: None }));
}

#[test]
fn a_row_asked_for_before_a_modal_opened_is_left_alone() {
    for action in [Ak::ScrollIntoView, Ak::Focus] {
        let keys = (0..1000).map(|i| format!("k{i}")).collect();
        let mut rt = Runtime::new(Behind { keyed: Keyed { keys, ..Default::default() }, open: false }, behind, (300.0, 300.0), Env::new(true, 1.0));
        for _ in 0..4 { rt.frame(0.0); }
        let row = rt.accessibility_tree().nodes.iter().find(|(_, n)| n.label() == Some("Row k700")).map(|(id, _)| *id).unwrap();
        // Asked while the list was reachable; the modal opens before the frame that would act.
        assert!(rt.a11y_action(&ActionRequest { action, target_tree: TreeId::ROOT, target_node: row, data: None }));
        rt.update(|s, _| s.open = true);
        for _ in 0..6 { rt.frame(0.0); }
        assert_eq!(offset_at(&rt, "root/scroller"), 0.0, "the list behind the modal stays put ({action:?})");
        assert_ne!(focused_key(&rt).as_deref(), Some("b-k700"));
    }
}
