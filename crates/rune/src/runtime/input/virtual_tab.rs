//! Tab through a virtual list's rows that aren't built. A virtual list builds only the rows
//! around its viewport, so the elements Tab moves between stop at the mounted window. When Tab
//! (or Shift+Tab) would pass rows that aren't built, it goes into them instead, as it would
//! through a plain list: it reveals the next row in its direction, which builds it, and focuses
//! the row's first control (its last, going back). A row without a control is passed for the
//! next one, up to [`BUDGET`] rows; past that, Tab goes where it would have without the list.
//!
//! [`step`] decides from what the frame saw of the row it looks in; the runtime reveals rows,
//! moves focus and feeds back what it finds ([`Runtime::step_virtual_tab`]).

use super::*;
use crate::machine::Effects;

/// How many rows without a control Tab looks through for one before going past the list.
pub(crate) const BUDGET: usize = 32;
/// How many frames Tab waits for a revealed row to be built.
const WAITS: usize = 4;

/// A Tab on its way through a virtual list's unbuilt rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum VirtualTab {
    #[default]
    Idle,
    /// Looking in row `index` of the list at `list` for a control.
    Seeking(Seek),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seek {
    list: String,
    /// The list's keyed path, to reveal a row of it alone.
    scope: String,
    index: usize,
    back: bool,
    /// Rows still to look through after this one.
    budget: usize,
    /// Frames this row has been waited for.
    waits: usize,
    /// Where Tab would have gone without the list's unbuilt rows.
    fallback: Option<String>,
    /// The focus when the Tab began: focus moved some other way meanwhile cancels it.
    started: Option<String>,
}

/// What the frame found of the row a [`Seek`] looks in.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The row isn't built.
    Unbuilt,
    /// The row is built; its first control in Tab's direction, if it has one. `count` is the
    /// list's row count now.
    Built { control: Option<String>, count: usize },
    /// The list is gone, or focus moved some other way.
    Cancel,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Reveal (and so build) row `index` of the list at `scope`.
    Reveal { scope: String, list: String, index: usize },
    /// Focus `path` and scroll it into view.
    Focus { path: String, back: bool },
    /// Nothing in reach takes focus: go where Tab would have without the list.
    Fallback(Option<String>),
}

/// One transition: what the frame saw of the row a Tab looks in, and what to do next.
pub(crate) fn step(state: &mut VirtualTab, event: Event) -> Effects<Effect> {
    let VirtualTab::Seeking(seek) = state else { return Effects::none() };
    match event {
        Event::Cancel => {
            *state = VirtualTab::Idle;
            Effects::none()
        }
        Event::Unbuilt if seek.waits < WAITS => {
            seek.waits += 1;
            Effects::one(Effect::Reveal { scope: seek.scope.clone(), list: seek.list.clone(), index: seek.index })
        }
        Event::Unbuilt => finish(state),
        Event::Built { control: Some(path), .. } => {
            let back = seek.back;
            *state = VirtualTab::Idle;
            Effects::one(Effect::Focus { path, back })
        }
        Event::Built { control: None, count } => {
            let next = if seek.back { seek.index.checked_sub(1) } else { Some(seek.index + 1).filter(|&k| k < count) };
            match next {
                Some(index) if seek.budget > 0 => {
                    seek.budget -= 1;
                    seek.index = index;
                    seek.waits = 0;
                    Effects::one(Effect::Reveal { scope: seek.scope.clone(), list: seek.list.clone(), index })
                }
                _ => finish(state),
            }
        }
    }
}

fn finish(state: &mut VirtualTab) -> Effects<Effect> {
    let VirtualTab::Seeking(seek) = std::mem::take(state) else { return Effects::none() };
    Effects::one(Effect::Fallback(seek.fallback))
}

/// The list's keyed path: its path without the unkeyed (`#n`) segments.
fn scope_of(path: &str) -> String {
    path.split('/').filter(|seg| !seg.starts_with('#')).collect::<Vec<_>>().join("/")
}

impl<S: 'static> Runtime<S> {
    /// One past the last node of `i`'s subtree.
    fn subtree_past(&self, i: usize) -> usize {
        (i + 1..self.nodes.len()).find(|&j| self.nodes[j].parent < Some(i)).unwrap_or(self.nodes.len())
    }

    /// Where Tab (Shift+Tab when `back`) from node `from` to node `to` goes first instead: the
    /// nearest virtual list the move passes, at the first row in its direction that isn't
    /// built. Leaving a list goes on to the row past its window; entering one starts at its
    /// first row (its last, going back); a list the move would skip, because nothing built in
    /// it takes focus, is searched from its first unbuilt row. A move that wraps past the end
    /// passes every list on the way round. `None` when the move passes no unbuilt rows.
    pub(super) fn virtual_tab_target(&self, from: Option<usize>, to: Option<usize>, back: bool) -> Option<Seek> {
        let n = self.nodes.len() as isize;
        // Nothing focused: Tab starts before everything, Shift+Tab after it.
        let a = from.map_or(if back { n } else { -1 }, |f| f as isize);
        let b = to.map_or(if back { -1 } else { n }, |t| t as isize);
        let wraps = from.is_some() && to.is_some() && if back { b >= a } else { b <= a };
        let mut best: Option<(isize, Seek)> = None;
        for (path, v) in &self.virtuals {
            let count = v.keys.len();
            let (unbuilt_before, unbuilt_after) = (v.range.start > 0, v.range.end < count);
            if count == 0 || !(unbuilt_before || unbuilt_after) { continue; }
            let Some(li) = self.nodes.iter().position(|node| &node.path == path) else { continue };
            let (lo, hi) = (li as isize, self.subtree_past(li) as isize - 1);
            let inside = a > lo && a <= hi;
            let into = b > lo && b <= hi;
            let found = if !back {
                // The move goes past the whole list: beyond its end, or round the window's end.
                let past = wraps || b > hi;
                if inside {
                    (unbuilt_after && (past || !into)).then_some((0, v.range.end))
                } else if a < lo && (past || into) {
                    if unbuilt_before { Some((lo - a, 0)) } else if past && unbuilt_after { Some((lo - a, v.range.end)) } else { None }
                } else if a > hi && wraps && b > lo {
                    if unbuilt_before { Some((lo + n - a, 0)) } else if b > hi && unbuilt_after { Some((lo + n - a, v.range.end)) } else { None }
                } else { None }
            } else {
                let past = wraps || b <= lo;
                if inside {
                    (unbuilt_before && (past || !into)).then_some((0, v.range.start - 1))
                } else if a > hi && (past || into) {
                    if unbuilt_after { Some((a - hi, count - 1)) } else if past && unbuilt_before { Some((a - hi, v.range.start - 1)) } else { None }
                } else if a < lo && wraps && b <= hi {
                    if unbuilt_after { Some((a + n - hi, count - 1)) } else if b <= lo && unbuilt_before { Some((a + n - hi, v.range.start - 1)) } else { None }
                } else { None }
            };
            // The list nearest `from` in Tab's direction wins.
            let Some((distance, index)) = found else { continue };
            if best.as_ref().is_none_or(|(d, _)| distance < *d) {
                best = Some((distance, Seek {
                    list: path.clone(),
                    scope: scope_of(path),
                    index,
                    back,
                    budget: BUDGET,
                    waits: 0,
                    fallback: to.map(|t| self.nodes[t].path.clone()),
                    started: self.focus.path().map(str::to_owned),
                }));
            }
        }
        best.map(|(_, seek)| seek)
    }

    /// Focus going into row `index` of the virtual list at `list` (an assistive client focused
    /// the row while it wasn't built): its first control, looking on through the next rows.
    pub(super) fn virtual_row_focus(&self, list: &str, index: usize) -> Option<Seek> {
        let v = self.virtuals.get(list)?;
        (index < v.keys.len()).then(|| Seek {
            list: list.to_owned(),
            scope: scope_of(list),
            index,
            back: false,
            budget: BUDGET,
            waits: 0,
            fallback: None,
            started: self.focus.path().map(str::to_owned),
        })
    }

    /// The reveal of row `index` of the list at `list` (keyed by `scope`).
    pub(super) fn virtual_row_reveal(&self, scope: &str, list: &str, index: usize) -> Option<crate::runtime::ScrollReveal> {
        let key = self.virtuals.get(list)?.keys.get(index)?;
        Some(crate::runtime::ScrollReveal::into_view(None, if scope.is_empty() { key.clone() } else { format!("{scope}/{key}") }))
    }

    /// Begin a Tab into unbuilt virtual rows: reveal the first row to look in;
    /// [`Self::step_virtual_tab`] looks in it once the frame's reveals have built it.
    pub(super) fn start_virtual_tab(&mut self, seek: Seek, tx: &mut Tx) {
        if let Some(reveal) = self.virtual_row_reveal(&seek.scope, &seek.list, seek.index) { tx.scroll_to.push(reveal); }
        self.focus.virtual_tab = VirtualTab::Seeking(seek);
        self.dirty = true;
    }

    /// Runs the frame's reveals, then lets a Tab on its way through unbuilt rows look in the
    /// row they built.
    pub(super) fn reveal_rows(&mut self, reveals: &[crate::runtime::ScrollReveal], instant: bool) {
        for r in reveals { self.reveal_row(r, instant); }
        self.step_virtual_tab();
    }

    /// Feeds [`step`] what the frame shows of the row a Tab looks in, and carries out what it
    /// returns, until the Tab lands or waits for a later frame.
    pub(super) fn step_virtual_tab(&mut self) {
        // Each pass looks at one row; the budget and the waits bound them.
        for _ in 0..(BUDGET + WAITS + 2) {
            let VirtualTab::Seeking(seek) = &self.focus.virtual_tab else { return };
            let event = self.virtual_tab_look(seek);
            let waited = event == Event::Unbuilt && matches!(&self.focus.virtual_tab, VirtualTab::Seeking(s) if s.waits > 0);
            let effects = step(&mut self.focus.virtual_tab, event);
            for effect in effects {
                match effect {
                    Effect::Reveal { scope, list, index } => {
                        if let Some(reveal) = self.virtual_row_reveal(&scope, &list, index) { self.reveal_row(&reveal, true); }
                    }
                    Effect::Focus { path, back } => self.virtual_tab_focus(path, back),
                    Effect::Fallback(path) => if let Some(path) = path { self.virtual_tab_focus(path, false) },
                }
            }
            // A row an instant reveal didn't build is looked for again on the next frame.
            if waited { self.dirty = true; return; }
        }
    }

    /// What the frame shows of the row `seek` looks in.
    fn virtual_tab_look(&self, seek: &Seek) -> Event {
        if self.focus.path() != seek.started.as_deref() { return Event::Cancel; }
        let Some(v) = self.virtuals.get(&seek.list) else { return Event::Cancel };
        let Some(key) = v.keys.get(seek.index) else { return Event::Cancel };
        let row = format!("{}/{key}", seek.list);
        let Some(r) = self.nodes.iter().position(|n| n.path == row) else { return Event::Unbuilt };
        let end = self.subtree_past(r);
        let found = self.tab_candidates().into_iter().filter(|&i| i >= r && i < end);
        let pick = if seek.back { found.last() } else { found.into_iter().next() };
        Event::Built { control: pick.map(|i| self.nodes[i].path.clone()), count: v.keys.len() }
    }

    fn virtual_tab_focus(&mut self, path: String, back: bool) {
        let Some(i) = self.nodes.iter().position(|n| n.path == path) else { return };
        if !self.can_focus(i) { return; }
        self.set_focus(Some(path.clone()), true);
        self.reveal_row(&crate::runtime::ScrollReveal::into_view(None, path), true);
        self.enter_links(i, back);
    }
}
