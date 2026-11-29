//! Tab through a virtual list's rows that aren't built. A virtual list builds only the rows
//! around its viewport, so the elements Tab moves between stop at the mounted window. When Tab
//! (or Shift+Tab) would pass rows that aren't built, it goes into them instead, as it would
//! through a plain list: it reveals the next row in its direction, which builds it, and focuses
//! the row's first control (its last, going back). A row without a control is passed for the
//! next one, up to [`BUDGET`] rows; a list searched to its end without one is passed for the
//! next list on the way; then Tab goes where it would have without the lists.
//!
//! [`step`] decides from what the frame saw of the row it looks in; the runtime reveals rows,
//! moves focus and feeds back what it finds ([`Runtime::step_virtual_tab`]). It reveals at most
//! [`REVEALS_PER_FRAME`] rows a frame and goes on in the next, except before a key is routed,
//! when it lands first so the key goes to the new focus.
//!
//! An assistive client focusing a row that isn't built takes the same path for that one row:
//! it builds it and focuses its first control, if it has one.

use super::*;
use crate::machine::Effects;

/// How many rows without a control Tab looks through for one before going past the list.
pub(crate) const BUDGET: usize = 32;
/// How many frames Tab waits for a revealed row to be built.
const WAITS: usize = 4;
/// The most rows a Tab reveals in one frame; it goes on in the next.
pub(crate) const REVEALS_PER_FRAME: usize = 4;

/// A Tab on its way through a virtual list's unbuilt rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum VirtualTab {
    #[default]
    Idle,
    /// Looking in a row of a list for a control.
    Seeking(Seek),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seek {
    list: String,
    /// The row it looks in, by key: a list that changes meanwhile still has it where it is.
    key: String,
    back: bool,
    /// Rows still to look through after this one.
    budget: usize,
    /// Frames this row has been waited for.
    waits: usize,
    /// Where Tab would have gone without the lists' unbuilt rows.
    fallback: Option<String>,
    /// A Tab (it looks for what Tab visits, row after row); else an assistive client focusing
    /// this one row (any control in it).
    keyboard: bool,
    /// The focus when the Tab began. Focus moved to another element meanwhile cancels it; focus
    /// that went because its row scrolled out of the window doesn't (revealing does that).
    started: Option<String>,
    /// Lists searched to their end on the way, so the Tab goes on past them, never back.
    searched: Vec<String>,
    /// The move goes round the end of the Tab order, for the lists on the way after this one.
    wraps: bool,
    /// Gone round the end back into the list it left, to the rows before its window (after it,
    /// going back): from there it goes to the fallback, never round again.
    round: bool,
}

/// What the frame found of the row a [`Seek`] looks in.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The row isn't built.
    Unbuilt,
    /// The row is built: its control in Tab's direction, if it has one, and the key of the next
    /// row in that direction, if there is one.
    Built { control: Option<String>, next: Option<String> },
    /// The row or its list is gone, or focus moved to another element.
    Cancel,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Reveal (and so build) the row at `path`.
    Reveal { path: String },
    /// Focus `path` and scroll it into view.
    Focus { path: String, back: bool },
    /// Nothing in this list takes focus: go on past it, to the next list on the way or the
    /// fallback.
    Done(Seek),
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
            Effects::one(Effect::Reveal { path: format!("{}/{}", seek.list, seek.key) })
        }
        Event::Unbuilt => done(state),
        Event::Built { control: Some(path), .. } => {
            let back = seek.back;
            *state = VirtualTab::Idle;
            Effects::one(Effect::Focus { path, back })
        }
        Event::Built { control: None, next: Some(next) } if seek.keyboard && seek.budget > 0 => {
            seek.budget -= 1;
            seek.waits = 0;
            seek.key = next;
            Effects::one(Effect::Reveal { path: format!("{}/{}", seek.list, seek.key) })
        }
        Event::Built { control: None, .. } => done(state),
    }
}

fn done(state: &mut VirtualTab) -> Effects<Effect> {
    let VirtualTab::Seeking(seek) = std::mem::take(state) else { return Effects::none() };
    Effects::one(Effect::Done(seek))
}

impl<S: 'static> Runtime<S> {
    /// One past the last node of `i`'s subtree.
    fn subtree_past(&self, i: usize) -> usize {
        (i + 1..self.nodes.len()).find(|&j| self.nodes[j].parent < Some(i)).unwrap_or(self.nodes.len())
    }

    /// Where Tab (Shift+Tab when `back`) from node `from` to node `to` goes first instead: the
    /// nearest virtual list the move passes, at the first row in its direction that isn't
    /// built. Leaving a list goes on to the row past its window, or round to its own first row
    /// when Tab wraps; entering one starts at its first row (its last, going back); a list the
    /// move would skip, because nothing built in it takes focus, is searched from its first
    /// unbuilt row. `wraps`: the move goes round the end of the Tab order. Elements with a
    /// positive `tab_index` come before everything else, as they do in Tab order. Lists outside
    /// an open modal and those in `skip` are passed over. `None` when the move passes no
    /// unbuilt rows.
    pub(in crate::runtime) fn virtual_tab_target(&self, from: Option<usize>, to: Option<usize>, wraps: bool, back: bool, skip: &[String]) -> Option<Seek> {
        let n = self.nodes.len() as isize;
        let place = |i: usize| if self.nodes[i].focus.order > 0 { -1 } else { i as isize };
        // Nothing focused: Tab starts before everything, Shift+Tab after it.
        let a = from.map_or(if back { n } else { -1 }, place);
        let b = to.map_or(if back { -1 } else { n }, place);
        let mut best: Option<(isize, Seek)> = None;
        for (path, v) in &self.virtuals {
            let count = v.keys.len();
            let (unbuilt_before, unbuilt_after) = (v.range.start > 0, v.range.end < count);
            if count == 0 || !(unbuilt_before || unbuilt_after) || skip.contains(path) { continue; }
            let Some(li) = self.live_virtual_list(path) else { continue };
            // Inert, or behind an open modal: input doesn't reach it.
            if !self.allowed(li) { continue; }
            let (lo, hi) = (li as isize, self.subtree_past(li) as isize - 1);
            let inside = a > lo && a <= hi;
            let into = b > lo && b <= hi;
            let found = if !back {
                // The move goes past the whole list: beyond its end, or round the order's end.
                let past = wraps || b > hi;
                if inside && unbuilt_after && (past || !into) {
                    Some((0, v.range.end))
                } else if inside && wraps && into && unbuilt_before {
                    // Round the end onto this list's own window: its first rows come first.
                    Some((lo + n - a, 0))
                } else if a < lo && (past || into) {
                    if unbuilt_before { Some((lo - a, 0)) } else if past && unbuilt_after { Some((lo - a, v.range.end)) } else { None }
                } else if a > hi && wraps && b > lo {
                    if unbuilt_before { Some((lo + n - a, 0)) } else if b > hi && unbuilt_after { Some((lo + n - a, v.range.end)) } else { None }
                } else { None }
            } else {
                let past = wraps || b <= lo;
                if inside && unbuilt_before && (past || !into) {
                    Some((0, v.range.start - 1))
                } else if inside && wraps && into && unbuilt_after {
                    Some((a + n - hi, count - 1))
                } else if a > hi && (past || into) {
                    if unbuilt_after { Some((a - hi, count - 1)) } else if past && unbuilt_before { Some((a - hi, v.range.start - 1)) } else { None }
                } else if a < lo && wraps && b <= hi {
                    if unbuilt_after { Some((a + n - hi, count - 1)) } else if b <= lo && unbuilt_before { Some((a + n - hi, v.range.start - 1)) } else { None }
                } else { None }
            };
            // The list nearest `from` in Tab's direction wins.
            let Some((distance, index)) = found else { continue };
            // Round the end onto this list's own far rows already: not again after them.
            let round = inside && into && wraps && index == if back { count - 1 } else { 0 };
            if best.as_ref().is_none_or(|(d, _)| distance < *d) {
                best = Some((distance, Seek {
                    list: path.clone(),
                    key: v.keys[index].clone(),
                    back,
                    budget: BUDGET,
                    waits: 0,
                    fallback: to.map(|t| self.nodes[t].path.clone()),
                    keyboard: true,
                    started: self.focus.path().map(str::to_owned),
                    searched: skip.to_vec(),
                    wraps,
                    round,
                }));
            }
        }
        best.map(|(_, seek)| seek)
    }

    /// Focus going into row `key` of the virtual list at `list` (an assistive client focused
    /// the row while it wasn't built): any control in that row, and nowhere else.
    pub(in crate::runtime) fn virtual_row_focus(&self, list: &str, key: &str) -> Option<Seek> {
        self.virtuals.get(list)?.index_of(key)?;
        Some(Seek {
            list: list.to_owned(),
            key: key.to_owned(),
            back: false,
            budget: 0,
            waits: 0,
            fallback: None,
            keyboard: false,
            started: self.focus.path().map(str::to_owned),
            searched: Vec::new(),
            wraps: false,
            round: false,
        })
    }

    /// The node of the virtual list at `path`, while it is one: a growth stack whose children
    /// are rows of the list (an element put at the same path in its place isn't).
    pub(in crate::runtime) fn live_virtual_list(&self, path: &str) -> Option<usize> {
        let v = self.virtuals.get(path).filter(|v| v.live)?;
        let i = self.nodes.iter().position(|node| node.path == path)?;
        let rows = self.nodes.iter().enumerate().skip(i + 1).take_while(|(_, n)| n.parent >= Some(i))
            .filter(|(_, n)| n.parent == Some(i));
        let all_rows = rows.into_iter().all(|(_, n)| n.key.as_deref().is_some_and(|k| v.has(k)));
        (self.stacks.contains_key(&self.nodes[i].id) && all_rows).then_some(i)
    }

    /// A Tab on its way through unbuilt rows that hasn't landed yet.
    pub(in crate::runtime) fn virtual_tab_pending(&self) -> bool {
        matches!(self.focus.virtual_tab, VirtualTab::Seeking(_))
    }

    /// Begin a Tab into unbuilt virtual rows. [`Self::step_virtual_tab`] reveals the first row
    /// to look in after the frame commits, so a list a modal now covers is left alone.
    pub(in crate::runtime) fn start_virtual_tab(&mut self, seek: Seek) {
        // As any reveal: what held the viewport lets go.
        self.drop_scroll_holds();
        self.focus.virtual_tab = VirtualTab::Seeking(seek);
        self.dirty = true;
    }

    /// Runs `reveals`, then lets a Tab on its way through unbuilt rows look in what they built,
    /// revealing at most `cap` more rows (a frame's share: what's left of it goes on to its next
    /// call). Returns how many it revealed.
    pub(in crate::runtime) fn reveal_rows(&mut self, reveals: &[crate::runtime::ScrollReveal], instant: bool, cap: usize) -> usize {
        for r in reveals { self.reveal_row(r, instant); }
        self.show_virtual_rows();
        self.step_virtual_tab(cap)
    }

    /// An assistive client asks to see row `key` of the virtual list at `list`: shown after
    /// the frame commits, with any others asked for, if input still reaches the list then.
    pub(in crate::runtime) fn show_virtual_row(&mut self, list: String, key: String) {
        self.drop_scroll_holds();
        self.focus.virtual_shows.push((list, key));
        self.dirty = true;
    }

    /// Shows the rows asked for since the last frame whose lists input still reaches (a modal
    /// may have opened over one since).
    fn show_virtual_rows(&mut self) {
        for (list, key) in std::mem::take(&mut self.focus.virtual_shows) {
            let Some(li) = self.live_virtual_list(&list) else { continue };
            if !self.allowed(li) || self.subtree_exiting(li) || self.virtuals.get(&list).and_then(|v| v.index_of(&key)).is_none() { continue; }
            // By its full path: rows of two lists under one keyed parent can share a key.
            self.reveal_row(&crate::runtime::ScrollReveal::into_view(None, format!("{list}/{key}")), true);
        }
    }

    /// Feeds [`step`] what the frame shows of the row a Tab looks in, and carries out what it
    /// returns, until the Tab lands, waits for a later frame or has revealed `cap` rows; returns
    /// how many it revealed.
    pub(in crate::runtime) fn step_virtual_tab(&mut self, cap: usize) -> usize {
        // The frame's share is spent: the next frame goes on.
        if cap == 0 { self.dirty |= self.virtual_tab_pending(); return 0; }
        let mut revealed = 0;
        // Each pass looks at one row; budgets, waits and the lists on the way bound them.
        for _ in 0..(BUDGET + WAITS + 2) * (self.virtuals.len() + 1) {
            let VirtualTab::Seeking(seek) = &self.focus.virtual_tab else { return revealed };
            let event = self.virtual_tab_look(seek);
            // A row an instant reveal didn't build is looked for again on the next frame.
            let waited = event == Event::Unbuilt && matches!(&self.focus.virtual_tab, VirtualTab::Seeking(s) if s.waits > 0);
            for effect in step(&mut self.focus.virtual_tab, event) {
                match effect {
                    Effect::Reveal { path } => {
                        self.reveal_row(&crate::runtime::ScrollReveal::into_view(None, path), true);
                        revealed += 1;
                    }
                    Effect::Focus { path, back } => { self.virtual_tab_focus(path, back); return revealed; }
                    Effect::Done(seek) => {
                        // The search may have moved a window off the fallback: build it again, so
                        // the next list on the way is found up to it, not past it.
                        if let Some(path) = &seek.fallback { self.reveal_element(path); }
                        // Searched to its end: the next list on the way, else the fallback.
                        if let Some(next) = self.virtual_tab_onward(&seek) {
                            self.focus.virtual_tab = VirtualTab::Seeking(next);
                            continue;
                        }
                        if let Some(path) = seek.fallback { self.virtual_tab_focus(path, seek.back); }
                        return revealed;
                    }
                }
            }
            if waited || revealed >= cap {
                self.dirty = true;
                return revealed;
            }
        }
        revealed
    }

    /// The next list past `seek`'s on the way to its fallback, if one holds unbuilt rows.
    fn virtual_tab_onward(&self, seek: &Seek) -> Option<Seek> {
        if !seek.keyboard { return None; }
        let li = self.nodes.iter().position(|n| n.path == seek.list)?;
        let from = if seek.back { li } else { self.subtree_past(li) - 1 };
        let to = seek.fallback.as_ref().and_then(|p| self.nodes.iter().position(|n| &n.path == p));
        let mut searched = seek.searched.clone();
        searched.push(seek.list.clone());
        // Still going round the end only while the fallback lies on the other side of it.
        let wraps = seek.wraps && to.is_some_and(|t| if seek.back { t >= from } else { t <= from });
        let Some(mut next) = self.virtual_tab_target(Some(from), to, wraps, seek.back, &searched) else { return self.virtual_tab_round(seek, to) };
        next.started = seek.started.clone();
        next.fallback = seek.fallback.clone();
        Some(next)
    }

    /// Round the end of the Tab order into the list Tab left, when what it goes round to is a
    /// control built in that list: the rows before its window come first (those after it, going
    /// back), whatever lists were searched on the way round. Of lists inside one another, the
    /// outermost with such rows.
    fn virtual_tab_round(&self, seek: &Seek, to: Option<usize>) -> Option<Seek> {
        if !seek.wraps || seek.round { return None; }
        let t = to?;
        let (_, path, index) = self.virtuals.iter().filter_map(|(path, v)| {
            let li = self.live_virtual_list(path)?;
            if !(t > li && t < self.subtree_past(li) && self.allowed(li)) || self.subtree_exiting(li) { return None; }
            let index = if seek.back { (v.range.end < v.keys.len()).then(|| v.keys.len() - 1)? } else { (v.range.start > 0).then_some(0)? };
            Some((li, path, index))
        }).min_by_key(|&(li, _, _)| li)?;
        let v = self.virtuals.get(path)?;
        Some(Seek { list: path.clone(), key: v.keys[index].clone(), budget: BUDGET, waits: 0, round: true, ..seek.clone() })
    }

    /// What the frame shows of the row `seek` looks in.
    fn virtual_tab_look(&self, seek: &Seek) -> Event {
        if let Some(now) = self.focus.path() && Some(now) != seek.started.as_deref() { return Event::Cancel; }
        // Input reaches the list no more (a modal opened over it, it went inert or is leaving).
        let Some(li) = self.live_virtual_list(&seek.list) else { return Event::Cancel };
        if !self.allowed(li) || self.subtree_exiting(li) { return Event::Cancel; }
        let Some(v) = self.virtuals.get(&seek.list) else { return Event::Cancel };
        let Some(index) = v.index_of(&seek.key) else { return Event::Cancel };
        let row = format!("{}/{}", seek.list, seek.key);
        let Some(r) = self.nodes.iter().position(|n| n.path == row) else { return Event::Unbuilt };
        let end = self.subtree_past(r);
        let found: Vec<usize> = if seek.keyboard {
            self.tab_candidates().into_iter().filter(|&i| i >= r && i < end).collect()
        } else {
            (r..end).filter(|&i| self.can_focus(i)).collect()
        };
        let control = if seek.back { found.last() } else { found.first() }.map(|&i| self.nodes[i].path.clone());
        let next = if seek.back { index.checked_sub(1) } else { Some(index + 1) }.and_then(|k| v.keys.get(k)).cloned();
        Event::Built { control, next }
    }

    /// Focus `path`, revealing it first when its row isn't built (the search may have moved the
    /// window off it).
    fn virtual_tab_focus(&mut self, path: String, back: bool) {
        self.reveal_element(&path);
        let Some(i) = self.nodes.iter().position(|n| n.path == path) else { return };
        if !self.can_focus(i) { return; }
        self.set_focus(Some(path.clone()), true);
        self.reveal_row(&crate::runtime::ScrollReveal::into_view(None, path.clone()), true);
        // The reveal may have committed: the element's place in the nodes moved with it.
        let Some(i) = self.nodes.iter().position(|n| n.path == path) else { return };
        self.enter_links(i, back);
        // A view that reads focus (a field's `focused`) sees where it landed.
        self.dirty = true;
    }

    /// Builds the element at `path` when its row of a virtual list isn't built.
    fn reveal_element(&mut self, path: &str) {
        if !self.nodes.iter().any(|n| n.path == path) {
            self.reveal_row(&crate::runtime::ScrollReveal::into_view(None, path.to_owned()), true);
        }
    }
}

#[cfg(test)]
impl Seek {
    /// A search of row `key` of the list at `list`, as Tab (`keyboard`) or an assistive client
    /// starts one, for driving [`step`] directly.
    pub(crate) fn for_test(list: &str, key: &str, keyboard: bool) -> Self {
        Seek {
            list: list.to_owned(),
            key: key.to_owned(),
            back: false,
            budget: if keyboard { BUDGET } else { 0 },
            waits: 0,
            fallback: None,
            keyboard,
            started: None,
            searched: Vec::new(),
            wraps: false,
            round: false,
        }
    }
}

#[cfg(test)]
#[path = "virtual_tab_tests.rs"]
mod tests;
