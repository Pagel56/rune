//! `Tx::scroll_into_view` and `Tx::scroll_center`: revealing or centring a keyed element,
//! virtual row or `TextHighlight` inside its scroll viewport.
use super::*;

/// One `Tx::scroll_into_view` or `Tx::scroll_center` request.
#[derive(Clone, Debug)]
pub(crate) struct ScrollReveal {
    pub scope: Option<String>,
    pub key: String,
    /// Centre the target vertically rather than scroll it just into view.
    pub center: bool,
    /// Glide there on the scroll spring rather than jump.
    pub animated: bool,
}

impl ScrollReveal {
    pub fn into_view(scope: Option<String>, key: String) -> Self {
        ScrollReveal { scope, key, center: false, animated: false }
    }

    pub fn center(scope: Option<String>, key: String, animated: bool) -> Self {
        ScrollReveal { scope, key, center: true, animated }
    }
}

/// What a reveal resolved its key to, once, by the list or element that owns it. Every pass
/// (down, across, and the follow-up while rows grow) places this, so a key that also names
/// something in another list or viewport never moves that one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    /// The element at this path.
    Element(String),
    /// The highlights `key` names in the text at this path.
    Highlight { path: String, key: String },
    /// Row `row` of the virtual list at `list`, built or not; `key` is what was asked for: the
    /// row's own path, or something inside the row.
    Row { list: String, row: String, key: String },
}

/// The offset that centres `[top, top + height)` in the viewport, or that scrolls it into view
/// from `offset`, before clamping.
pub(super) fn place(center: bool, offset: f64, top: f64, height: f64, viewport: f64, margin: f64) -> f64 {
    if center {
        (top - ((viewport - height) * 0.5).max(0.0)).max(0.0)
    } else {
        scroll_edge::reveal(offset, top, height, viewport, margin)
    }
}

impl<S: 'static> Runtime<S> {
    /// Scrolls so row or highlight `r.key` shows, or sits centred when `r.center`. A virtual row
    /// placed by estimates may measure differently once mounted, along with the rows around it,
    /// so this places it again from what the commit measured until it stays put. Those commits
    /// are `instant` when the request's was, or when it glides: the glide then starts back
    /// where the viewport stood and runs to that place, keeping the speed of one already running.
    pub(super) fn reveal_row(&mut self, r: &ScrollReveal, instant: bool) {
        let Some(target) = self.resolve_reveal(r.scope.as_deref(), &r.key) else { return };
        let glide = r.animated && !instant && !self.reduced_motion && !self.settled;
        let (mut window, was) = self.reveal_row_once(&target, r.center, true, instant || glide);
        for _ in 0..8 {
            if !window { break; }
            window = self.reveal_row_once(&target, r.center, false, instant || glide).0;
        }
        if glide && let Some(Was { id, offset: start, glide: v, viewport }) = was
            && let Some(st) = self.scrolls.get_mut(&id)
            && (st.offset - start).abs() > 0.5
        {
            // A long trip cuts to a couple of viewports out first, as `Tx::scroll_to` does.
            let end = st.offset;
            let reach = scroll_bottom::GLIDE_REACH * viewport;
            st.offset = start.clamp(end - reach, end + reach);
            st.mode = ScrollMode::Glide { v: scroll_offset::retarget_v(motion::GLIDE, st.offset, v.unwrap_or(0.0), end), to: GlideTo::Offset(end) };
            st.spring = None;
            st.direct = true;
            if self.virtual_window_changed() {
                self.commit(&Tx { instant: true, ..Tx::default() });
            }
        }
        self.reveal_row_x(&target);
    }

    /// The row of a virtual list in `scope` that `key` names exactly: a list's full element
    /// path, then the row's key (and maybe more, inside the row), even where the list has no
    /// key of its own. Of lists inside one another, the innermost whose path leads the key; a
    /// row key may hold `/` itself, so the longest that leads the rest names the row.
    fn exact_virtual_row(&self, scope: Option<&str>, key: &str) -> Option<(String, String)> {
        self.nodes.iter().filter(|n| in_scope(&n.path, scope)).filter_map(|n| {
            let v = self.virtual_at(&n.path)?;
            let rest = key.strip_prefix(n.path.as_str())?.strip_prefix('/')?;
            let row = if v.index_of(rest).is_some() { rest } else { rest.rmatch_indices('/').map(|(at, _)| &rest[..at]).find(|r| v.index_of(r).is_some())? };
            Some((n.path.clone(), row.to_owned()))
        }).max_by_key(|(list, _)| list.len())
    }

    /// The row of a virtual list in `scope` that `key` names by the older forms: the row's key,
    /// keyed scope segments then the row's key, or `"row/mark"` inside unmounted row `row`
    /// (the longest row key that leads it).
    fn older_virtual_row(&self, scope: Option<&str>, key: &str) -> Option<(String, String)> {
        self.nodes.iter().filter(|n| in_scope(&n.path, scope)).find_map(|n| {
            let v = self.virtual_at(&n.path)?;
            let row = if v.index_of(key).is_some() { key } else {
                key.rmatch_indices('/').find_map(|(at, _)| {
                    let (scope, row_key) = (&key[..at], &key[at + 1..]);
                    let mut keyed = n.path.rsplit('/').filter(|seg| !seg.starts_with('#'));
                    (scope.rsplit('/').all(|seg| keyed.next() == Some(seg)) && v.index_of(row_key).is_some()).then_some(row_key)
                }).or_else(|| key.rmatch_indices('/').map(|(at, _)| &key[..at]).find(|r| v.index_of(r).is_some()))?
            };
            Some((n.path.clone(), row.to_owned()))
        })
    }

    /// What a reveal of `key` in `scope` is of, by what owns it: an element at exactly that
    /// path; else a virtual list's row the key names by the list's full path; else the first
    /// element `key` names, then the first highlight; else a row by the older forms.
    pub(super) fn resolve_reveal(&self, scope: Option<&str>, key: &str) -> Option<Target> {
        let usable = |i: usize| !self.subtree_exiting(i) && self.nodes[i].parent.is_none_or(|p| in_scope(&self.nodes[p].path, scope));
        if let Some(i) = (0..self.nodes.len()).find(|&i| self.nodes[i].path == key && usable(i)) { return Some(Target::Element(self.nodes[i].path.clone())); }
        if let Some((list, row)) = self.exact_virtual_row(scope, key) { return Some(Target::Row { list, row, key: key.to_owned() }); }
        if let Some(i) = (0..self.nodes.len()).find(|&i| self.nodes[i].named(key) && usable(i)) { return Some(Target::Element(self.nodes[i].path.clone())); }
        if let Some((i, _)) = self.highlight_target_in(&self.nodes, scope, key).filter(|&(i, _)| !self.subtree_exiting(i)) {
            return Some(Target::Highlight { path: self.nodes[i].path.clone(), key: key.to_owned() });
        }
        self.older_virtual_row(scope, key).map(|(list, row)| Target::Row { list, row, key: key.to_owned() })
    }

    /// Where `target` is built now: its node, and for a highlight its rect `[x0, y0, x1, y1]`.
    /// A built row is looked in again, and only in it: what the reveal asked for inside it (an
    /// element at that path, an element or highlight the key names), else the row itself.
    pub(super) fn target_node(&self, target: &Target) -> Option<(usize, Option<[f32; 4]>)> {
        let at = |path: &str| (0..self.nodes.len()).find(|&i| self.nodes[i].path == path && !self.subtree_exiting(i));
        match target {
            Target::Element(path) => at(path).map(|i| (i, None)),
            Target::Row { list, row, key } => {
                let r = at(&format!("{list}/{row}"))?;
                let end = (r + 1..self.nodes.len()).find(|&j| self.nodes[j].parent < Some(r)).unwrap_or(self.nodes.len());
                let usable = |i: usize| !self.subtree_exiting(i);
                if let Some(i) = (r..end).find(|&i| self.nodes[i].path == *key && usable(i)) { return Some((i, None)); }
                // The row itself first: a child keyed like its row isn't what its key names.
                if let Some(i) = (r..end).find(|&i| self.nodes[i].named(key) && usable(i)) { return Some((i, None)); }
                if let Some((i, rect)) = (r..end).filter(|&i| usable(i)).find_map(|i| self.highlight_rect(i, key).map(|rect| (i, rect))) { return Some((i, Some(rect))); }
                Some((r, None))
            }
            Target::Highlight { path, key } => {
                let i = at(path)?;
                Some((i, Some(self.highlight_rect(i, key)?)))
            }
        }
    }

    /// The rect `[x0, y0, x1, y1]` around the highlights `key` names in the text of node `i`.
    fn highlight_rect(&self, i: usize, key: &str) -> Option<[f32; 4]> {
        let n = &self.nodes[i];
        let spec = n.text.as_ref().filter(|t| !t.highlights.is_empty())?;
        let matches: Vec<bool> = spec.highlights.iter().map(|h| h.key.as_deref().is_some_and(|hk| crate::flight::selects_under(key, &n.path, hk))).collect();
        if !matches.iter().any(|m| *m) { return None; }
        self.highlight_boxes_in(&self.nodes, i, n.target, 1.0).into_iter().filter(|(k, _)| matches.get(*k).copied().unwrap_or(false))
            .map(|(_, r)| r).reduce(|u, r| [u[0].min(r[0]), u[1].min(r[1]), u[2].max(r[2]), u[3].max(r[3])])
    }

    /// One placement of [`Self::reveal_row`]: whether it committed, and on the first, where the
    /// viewport stood before. After the first, it moves only when the row would land somewhere
    /// else.
    fn reveal_row_once(&mut self, target: &Target, center: bool, first: bool, instant: bool) -> (bool, Option<Was>) {
        let built = self.target_node(target);
        let target_node = built.map(|(i, highlight)| match highlight {
            Some([_, y0, _, y1]) => (i, y0, (y1 - y0).max(0.0), false),
            None => (i, self.nodes[i].target[1], self.nodes[i].local.h, true),
        });
        let geometry = target_node.and_then(|(i, target_top, target_h, is_whole_node)| {
            let s = self.viewport_of(i)?;
            let parent = &self.nodes[s];
            let (laid_top, laid_h) = (target_top - parent.target[1], target_h);
            let (top, height) = std::iter::successors(Some(i), |&p| self.nodes[p].parent)
                .take_while(|&p| p != s)
                .find_map(|r| {
                    let c = self.nodes[r].parent?;
                    self.nodes[c].growth.as_ref()?;
                    let stack = self.stacks.get(&self.nodes[c].id)?;
                    let rid = self.nodes[r].id;
                    let mut count = 0usize;
                    let before_r: f32 = stack.order.iter()
                        .take_while(|&&id| id != rid)
                        .filter_map(|id| self.grows.get(id))
                        .map(|g| { count += 1; g.h })
                        .sum::<f32>() + stack.gap * count as f32;
                    let r_top = (self.nodes[c].target[1] - parent.target[1]) + stack.pad_top + before_r;
                    let r_h = self.grows.get(&rid).map_or(self.nodes[r].local.h, |g| g.h);
                    if i == r && is_whole_node {
                        Some((r_top, r_h))
                    } else {
                        let in_row = target_top - self.nodes[r].target[1];
                        Some((r_top + in_row, target_h))
                    }
                })
                .unwrap_or((laid_top, laid_h));
            let laid_end = self.scroll_children(s).map(|c| self.nodes[c].target[3] - parent.target[1]).reduce(f32::max).unwrap_or(0.0);
            Some((parent.path.clone(), f64::from(top), f64::from(height), f64::from(parent.local.h), f64::from(laid_top), f64::from(laid_h), f64::from(laid_end)))
        }).or_else(|| {
            let Target::Row { list, row, .. } = target else { return None };
            let v = self.virtual_at(list)?;
            let index = v.index_of(row)?;
            let row_key = &v.keys[index];
            let top = f64::from(v.top + v.pad_top + v.prefix(index));
            let height = f64::from(v.height(row_key));
            let end = f64::from(v.top + v.pad_top + v.prefix(v.keys.len()) + v.pad_bottom);
            Some((v.scroll_path.clone(), top, height, f64::from(v.viewport), top, height, end))
        });
        let Some((path, top, height, viewport, laid_top, laid_h, laid_end)) = geometry else { return (false, None) };
        // Stuck headers cover the viewport's top: land the row below them.
        let Some(cover) = self.stuck_cover(&path, built.map(|(i, _)| i)) else { return (false, None) };
        let (top, height) = (top - cover, height + cover);
        let (laid_top, laid_h) = (laid_top - cover, laid_h + cover);
        let margin = self.node(&path).map_or(0.0, |n| f64::from(n.scroll_edges.margin));
        let Some(&id) = self.path_ids.get(&path) else { return (false, None) };
        let Some(&s_idx) = self.node_index.get(&id) else { return (false, None) };
        let stick = self.nodes[s_idx].scroll.is_some_and(|s| s.stick_bottom);
        let max = self.scroll_overflow(s_idx).max(0.0);
        let Some(scroll) = self.scrolls.get_mut(&id) else { return (false, None) };
        let was = first.then_some(Was { id, offset: scroll.offset, glide: scroll.glide(), viewport });
        scroll.max = max;
        if first { scroll.halt(); }
        let offset = place(center, scroll.offset, top, height, viewport, margin).clamp(0.0, scroll.max);
        let laid_max = (laid_end - viewport).max(0.0);
        let laid_to = place(center, scroll.offset, laid_top, laid_h, viewport, margin).clamp(0.0, laid_max);
        let at_end = stick && (scroll.pinned() || offset >= scroll.max - 0.5) && laid_to >= laid_max - 0.5;
        if first {
            self.scroll_reveals.retain(|r| r.viewport != path);
            self.scroll_reveals.push(sticky::Reveal {
                target: target.clone(),
                viewport: path.clone(),
                center,
                at_end,
            });
        } else if let Some(r) = self.scroll_reveals.iter_mut().find(|r| r.viewport == path) {
            r.at_end |= at_end;
        }
        if (offset - scroll.offset).abs() < 0.5 {
            if first { scroll.mode = ScrollMode::Rest; }
            return (false, was);
        }
        scroll.offset = offset;
        scroll.mode = ScrollMode::Rest;
        scroll.direct = true;
        let window = self.virtual_window_changed();
        if window {
            self.commit(&Tx { instant, ..Tx::default() });
            // The commit measured rows that were estimates: the next placement clamps to the end
            // they make.
            if let Some(i) = self.nodes.iter().position(|n| n.id == id) {
                let max = self.scroll_overflow(i).max(0.0);
                if let Some(scroll) = self.scrolls.get_mut(&id) {
                    scroll.max = max;
                    scroll.mode = ScrollMode::Rest;
                }
            }
        }
        (window, was)
    }
}

/// Where a reveal's viewport stood before it moved, for the glide that follows.
struct Was {
    id: NodeId,
    offset: f64,
    glide: Option<f32>,
    viewport: f64,
}
