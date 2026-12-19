//! Reordering the pinned sessions at the top of New navigation's list, by dragging a row or with Move
//! up / Move down in its menu.
//!
//! Rune-only on purpose: official New navigation has no way to reorder pins
//! (`packages/app/src/shell/navigation`). This follows official's Recent sidebar, whose pinned
//! strip reorders by drag and by `sidebar.recent.moveUp` / `moveDown`, and the mobile drawer
//! (`opencode-mobile/ios`, `DrawerPinDrag.swift`), so pins keep one order on every surface.
//!
//! A press on a pinned row lifts it after 4 pt (8 pt on touch). It follows the pointer inside the
//! section, the rows it passes step aside, and letting go writes the new order. Escape or a lost
//! gesture puts it back, and the click a drag ends with doesn't open the session.

use std::cell::RefCell;

use opencode_kernel::Slot;
use opencode_kit::servers::ServerKey;
use rune::{Drag, El, Phase, Tx};
use rustc_hash::FxHashMap;

use super::view_model::{Row, Section};
use crate::App;
use crate::tabs::pins::{self, PinItem, PinRef};
use crate::view::sidebar::row_motion::GLIDE;

const MOUSE_SLOP: f32 = 4.0;
const TOUCH_SLOP: f32 = 8.0;
/// The gap between vertical pinned rows (`pinned_area.rs`) and list rows (`row.rs` `ROW_GAP`).
const GAP: f32 = 3.0;

pub(crate) static PIN_DRAG: Slot<PinDrag> = Slot::new();
pub(crate) static PIN_LIVE: Slot<PinLive> = Slot::new();

/// Which surface renders a pinned row: the strip below Automations, or a Project View project's
/// Pinned heading. The same session can appear in both at once, so drag state stays per surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum PinScope {
    #[default]
    Strip,
    Project,
}

/// Where each pinned row last laid out, by surface and uid, read when a drag lifts.
#[derive(Default)]
pub(crate) struct PinLive {
    rects: RefCell<FxHashMap<(PinScope, String), [f32; 4]>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum PinDrag {
    #[default]
    Idle,
    /// Row `uid` is down and the pointer hasn't gone past the slop.
    Pressed { scope: PinScope, uid: String, touch: bool },
    /// Row `uid` follows the pointer: it started at `from` of `uids` (top and height of each in
    /// `slots`), is over slot `to`, `dy` from where it started.
    Lifted { scope: PinScope, uid: String, uids: Vec<String>, slots: Vec<[f32; 2]>, from: usize, to: usize, dy: f32 },
    /// Let go after a drag: the press the release sends to row `uid` doesn't open it. Cleared by
    /// that press, or by `poll` on the next tick when no press arrives.
    Dropped { scope: PinScope, uid: String },
}

pub(crate) enum Event<'a> {
    Down { scope: PinScope, uid: &'a str, touch: bool },
    /// The pointer, `dx`/`dy` from the press; `rows` is the surface's pinned rows now, each with
    /// its top and height.
    Move { dx: f32, dy: f32, rows: &'a [(String, [f32; 2])] },
    /// The pointer let go, or the gesture was taken away (`cancelled`, Escape included).
    Up { cancelled: bool },
    /// Row `uid`'s press.
    Press { scope: PinScope, uid: &'a str },
    /// `poll` clears an unconsumed drop on the next tick.
    Flush,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Effect {
    None,
    Redraw,
    /// The pinned rows in their new order.
    Reorder { uids: Vec<String> },
    /// Drop the press: it ends a drag.
    Swallow,
}

impl PinDrag {
    pub fn lifted(&self, scope: PinScope, uid: &str) -> bool {
        matches!(self, Self::Lifted { scope: s, uid: u, .. } if *s == scope && u == uid)
    }

    /// How far row `uid` sits from its place: the lifted row where the pointer has it, and a row
    /// between its place and the slot it's over one row toward its place.
    pub fn offset(&self, scope: PinScope, uid: &str) -> f32 {
        let Self::Lifted { scope: s, uid: lifted, uids, slots, from, to, dy } = self else { return 0.0 };
        if *s != scope {
            return 0.0;
        }
        if uid == lifted {
            return *dy;
        }
        let Some(i) = uids.iter().position(|u| u == uid) else { return 0.0 };
        let step = slots[*from][1] + GAP;
        if *from < i && i <= *to {
            -step
        } else if *to <= i && i < *from {
            step
        } else {
            0.0
        }
    }

    pub fn step(&mut self, event: Event<'_>) -> Effect {
        match (std::mem::take(self), event) {
            (_, Event::Down { scope, uid, touch }) => {
                *self = Self::Pressed { scope, uid: uid.to_owned(), touch };
                Effect::None
            }
            (Self::Pressed { scope, uid, touch }, Event::Move { dx, dy, rows }) => {
                let from = rows.iter().position(|(u, _)| *u == uid);
                let slop = if touch { TOUCH_SLOP } else { MOUSE_SLOP };
                let Some(from) = from.filter(|_| rows.len() > 1 && dx.is_finite() && dy.is_finite() && dx.hypot(dy) >= slop) else {
                    *self = Self::Pressed { scope, uid, touch };
                    return Effect::None;
                };
                let (uids, slots) = rows.iter().cloned().unzip();
                *self = Self::Lifted { scope, uid, uids, slots, from, to: from, dy: 0.0 };
                self.step(Event::Move { dx, dy, rows })
            }
            (Self::Lifted { scope, uid, uids, slots, from, .. }, Event::Move { dy, .. }) => {
                let (first, last, own) = (slots[0], slots[slots.len() - 1], slots[from]);
                let min_dy = f64::from(first[0]) - f64::from(own[0]);
                let max_dy = ((f64::from(last[0]) + f64::from(last[1])) - (f64::from(own[0]) + f64::from(own[1]))).max(min_dy);
                let clamped = if dy.is_finite() && min_dy.is_finite() && max_dy.is_finite() {
                    f64::from(dy).clamp(min_dy, max_dy)
                } else {
                    0.0
                };
                let to = if clamped == 0.0 {
                    from
                } else if clamped < 0.0 && clamped <= min_dy {
                    0
                } else if clamped > 0.0 && clamped >= max_dy {
                    slots.len() - 1
                } else {
                    let center = f64::from(own[0]) + f64::from(own[1]) / 2.0 + clamped;
                    slots
                        .iter()
                        .enumerate()
                        .filter(|&(i, s)| {
                            let mid = f64::from(s[0]) + f64::from(s[1]) / 2.0;
                            (i < from && mid < center) || (i > from && mid <= center)
                        })
                        .count()
                };
                *self = Self::Lifted { scope, uid, uids, slots, from, to, dy: clamped as f32 };
                Effect::Redraw
            }
            (Self::Lifted { scope, uid, mut uids, from, to, .. }, Event::Up { cancelled }) => {
                if cancelled {
                    *self = Self::Idle;
                    return Effect::Redraw;
                }
                *self = Self::Dropped { scope, uid };
                if from == to {
                    return Effect::Redraw;
                }
                let moved = uids.remove(from);
                uids.insert(to, moved);
                Effect::Reorder { uids }
            }
            (Self::Pressed { .. }, Event::Up { .. }) => Effect::None,
            (Self::Dropped { scope, uid }, Event::Press { scope: press_scope, uid: pressed }) => {
                if scope == press_scope && uid == pressed { Effect::Swallow } else { Effect::None }
            }
            (Self::Dropped { .. }, Event::Flush) => Effect::None,
            (state, _) => {
                *self = state;
                Effect::None
            }
        }
    }
}

/// The top-level pinned rows of a section, in order, as uid and pin.
fn pinned_rows_in(sec: &Section) -> Vec<(String, PinRef)> {
    sec.rows
        .iter()
        .filter_map(|r| match r {
            Row::Session(sr) if sr.depth == 0 && sr.pinned => {
                Some((sr.uid().to_owned(), PinRef::new(sr.session.server.clone(), sr.session.id.clone())))
            }
            _ => None,
        })
        .collect()
}

/// The contiguous sibling pinned rows in vertical `pinned_area` containing the pin matched by
/// `target`: either a contiguous run of visible loose sessions (so dragging never slides a row
/// through a pin group header) or the visible sessions of one pin group. Active sort lifts are
/// presentation order, so runs follow the displayed item order.
fn area_rows_for(s: &App, target: impl Fn(&PinRef) -> bool) -> Vec<(String, PinRef)> {
    let mut run: Vec<PinRef> = Vec::new();
    let mut in_run = false;
    for item in super::project_sort::lift_pin_items(s, pins::visible_items(s)) {
        match item {
            PinItem::Session(r) => {
                if !in_run && target(&r) {
                    in_run = true;
                }
                run.push(r);
            }
            PinItem::Group(g) => {
                if in_run {
                    break;
                }
                run.clear();
                let visible: Vec<PinRef> = pins::visible_in_group(s, &g).into_iter().cloned().collect();
                if visible.iter().any(&target) {
                    return visible.into_iter().map(|r| (r.uid(), r)).collect();
                }
            }
        }
    }
    if in_run { run.into_iter().map(|r| (r.uid(), r)).collect() } else { Vec::new() }
}

/// The pinned rows in the visible group holding `uid`: the Pinned strip's rows, or one project's
/// Pinned rows inside Project View's expanded project.
fn rows_for_uid(s: &App, scope: PinScope, uid: &str) -> Vec<(String, PinRef)> {
    if scope == PinScope::Strip {
        return area_rows_for(s, |r| r.uid() == uid);
    }
    let (_, view) = super::cached_view(s);
    for sec in view.sections.iter() {
        let rows = pinned_rows_in(sec);
        if rows.iter().any(|(u, _)| u == uid) {
            return rows;
        }
    }
    Vec::new()
}

/// Whether drag insertion lines are shown: always outside Project View, where its option controls them.
pub(crate) fn show_drop_indicator(s: &App) -> bool {
    !s.settings.new_navigation.project_view() || s.settings.new_navigation.project_options.show_drop_indicator
}

/// Wraps a pinned row with its live layout report, drag handler, and follow/step-aside offset.
pub(crate) fn attach_drag(row_el: El, scope: PinScope, uid: &str, offset: f32, lifted: bool) -> El {
    let (rect_uid, drag_uid) = (uid.to_owned(), uid.to_owned());
    let row_el = row_el
        .on_layout_tx(move |s: &mut App, rect: [f32; 4], tx: &mut Tx| {
            tx.live_only();
            note_rect(s, scope, &rect_uid, rect);
        })
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| on_drag(s, scope, &drag_uid, d, tx))
        .offset(0.0, offset);
    if lifted { row_el.raise().offset_motion(rune::Anim::INSTANT) } else { row_el.offset_motion(GLIDE) }
}
fn write_order(s: &mut App, order: Vec<PinRef>) {
    pins::update(s, |d| d.reorder(&order));
}

/// Where the blue drop line sits relative to a pinned row during a pin drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DropLine {
    Before,
    After,
}

/// The blue insertion line for pinned row `uid` on `scope` while another pinned row is being dragged.
pub(crate) fn drop_line(s: &App, scope: PinScope, uid: &str) -> Option<DropLine> {
    let PinDrag::Lifted { scope: lifted_scope, uid: lifted, uids, from, to, .. } = &*s.kernel.slots.get(&PIN_DRAG) else {
        return None;
    };
    if *lifted_scope != scope || lifted == uid {
        return None;
    }
    let others: Vec<&str> = uids.iter().map(String::as_str).enumerate().filter(|(i, _)| *i != *from).map(|(_, u)| u).collect();
    let pos = others.iter().position(|u| *u == uid)?;
    if pos == *to {
        Some(DropLine::Before)
    } else if *to == others.len() && pos + 1 == others.len() {
        Some(DropLine::After)
    } else {
        None
    }
}

/// Pinned session `id`'s place among its visible pinned group's rows, and how many there are.
pub(crate) fn position(s: &App, scope: PinScope, server: &ServerKey, id: &str) -> Option<(usize, usize)> {
    let uid = PinRef::new(server.clone(), id.to_owned()).uid();
    let rows = rows_for_uid(s, scope, &uid);
    let at = rows.iter().position(|(u, _)| *u == uid)?;
    Some((at, rows.len()))
}

/// Pinned session `id`'s place among its contiguous vertical sibling rows in `pinned_area`.
pub(crate) fn position_in_area(s: &App, server: &ServerKey, id: &str) -> Option<(usize, usize)> {
    position(s, PinScope::Strip, server, id)
}

/// Moves pinned session `id` one row up (`-1`) or down (`1`) within its visible pinned group.
pub(crate) fn move_by(s: &mut App, scope: PinScope, server: &ServerKey, id: &str, delta: isize) {
    let uid = PinRef::new(server.clone(), id.to_owned()).uid();
    let mut order: Vec<PinRef> = rows_for_uid(s, scope, &uid).into_iter().map(|(_, r)| r).collect();
    let Some(at) = order.iter().position(|r| r.server == *server && r.session_id == id) else { return };
    let Some(to) = at.checked_add_signed(delta).filter(|&to| to < order.len()) else { return };
    order.swap(at, to);
    write_order(s, order);
}

/// Moves pinned session `id` one row up (`-1`) or down (`1`) among its `pinned_area` siblings.
pub(crate) fn move_in_area(s: &mut App, server: &ServerKey, id: &str, delta: isize) {
    move_by(s, PinScope::Strip, server, id, delta);
}

/// Records pinned row `uid`'s laid-out rect on `scope` for the next lift.
pub(crate) fn note_rect(s: &App, scope: PinScope, uid: &str, rect: [f32; 4]) {
    if !rect.iter().all(|v| v.is_finite()) || matches!(s.kernel.slots.untracked(&PIN_DRAG), PinDrag::Lifted { .. }) {
        return;
    }
    let live = s.kernel.slots.untracked(&PIN_LIVE);
    let mut rects = live.rects.borrow_mut();
    let key = (scope, uid.to_owned());
    if rects.get(&key) != Some(&rect) {
        rects.insert(key, rect);
    }
}

/// Whether a pinned row was just let go after a drag, this frame or the last.
pub(crate) fn dropped(s: &App) -> bool {
    matches!(s.kernel.slots.untracked(&PIN_DRAG), PinDrag::Dropped { .. })
}

/// Swallows the press that ends a drag on row `uid` on `scope`.
pub(crate) fn take_press(s: &mut App, scope: PinScope, uid: &str) -> bool {
    if s.kernel.slots.untracked(&PIN_DRAG) == &PinDrag::Idle {
        return false;
    }
    s.kernel.slots.get_mut(&PIN_DRAG).step(Event::Press { scope, uid }) == Effect::Swallow
}

/// Clears `Dropped` on the next tick when no trailing press consumed it (for example a drag
/// released away from the row, or a cancelled gesture), so keyboard activation isn't swallowed.
pub(crate) fn poll(s: &mut App) -> bool {
    if !matches!(s.kernel.slots.untracked(&PIN_DRAG), PinDrag::Dropped { .. }) {
        return false;
    }
    s.kernel.slots.get_mut(&PIN_DRAG).step(Event::Flush);
    true
}

/// A pinned row's `on_drag`.
pub(crate) fn on_drag(s: &mut App, scope: PinScope, uid: &str, d: &mut Drag, tx: &mut Tx) {
    if tx.button() != rune::PointerButton::Primary {
        return;
    }
    let effect = match d.phase {
        Phase::Down => {
            let mods = tx.mods();
            if mods.cmd || mods.shift {
                *s.kernel.slots.get_mut(&PIN_DRAG) = PinDrag::Idle;
                return;
            }
            let touch = session_view::style::touch_controls();
            s.kernel.slots.get_mut(&PIN_DRAG).step(Event::Down { scope, uid, touch })
        }
        Phase::Move => {
            let rows = match s.kernel.slots.untracked(&PIN_DRAG) {
                PinDrag::Idle | PinDrag::Dropped { .. } => return,
                PinDrag::Pressed { .. } => {
                    let peer_rows = rows_for_uid(s, scope, uid);
                    let keep = if scope == PinScope::Strip {
                        pins::visible_uids(s)
                    } else {
                        peer_rows.iter().map(|(u, _)| u.clone()).collect()
                    };
                    lift_rows_from(s, scope, peer_rows, &keep)
                }
                PinDrag::Lifted { .. } => Vec::new(),
            };
            s.kernel.slots.get_mut(&PIN_DRAG).step(Event::Move { dx: d.dx, dy: d.dy, rows: &rows })
        }
        Phase::Up => s.kernel.slots.get_mut(&PIN_DRAG).step(Event::Up { cancelled: d.cancelled() }),
    };
    match effect {
        Effect::Redraw => tx.animated(),
        Effect::Reorder { uids } => {
            let mut by_uid: FxHashMap<String, PinRef> = rows_for_uid(s, scope, uid).into_iter().collect();
            let order: Vec<PinRef> = uids.iter().filter_map(|u| by_uid.remove(u)).collect();
            tx.animated();
            write_order(s, order);
        }
        Effect::None | Effect::Swallow => {}
    }
    if matches!(s.kernel.slots.untracked(&PIN_DRAG), PinDrag::Dropped { .. }) {
        // Wake the next poll tick to flush `Dropped` after any same-frame trailing press had its
        // chance to swallow it.
        tx.wake_after(std::time::Duration::ZERO);
    }
}

/// The pinned rows with their tops and heights, from their last layout; retains cached rects for
/// `keep` so dragging inside one group or run does not evict another group's rects.
fn lift_rows_from(s: &App, scope: PinScope, rows: Vec<(String, PinRef)>, keep: &[String]) -> Vec<(String, [f32; 2])> {
    let live = s.kernel.slots.untracked(&PIN_LIVE);
    let mut rects = live.rects.borrow_mut();
    rects.retain(|(row_scope, row_uid), _| *row_scope != scope || keep.iter().any(|u| u == row_uid));
    rows.into_iter().filter_map(|(row_uid, _)| rects.get(&(scope, row_uid.clone())).map(|r| (row_uid, [r[1], r[3]]))).collect()
}
