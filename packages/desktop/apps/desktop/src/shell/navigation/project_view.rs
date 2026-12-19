//! Project View: an opt-in view of the Sidebar's Recent list grouping projects and their
//! sessions. Projection reuses New navigation's rows, sections, collapsed state, pinned sessions
//! and list options; native project order lives in `sidebar.organize.order`, and Show more state
//! is in-memory beside the native section folds.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use opencode_feature_settings::new_navigation::{ProjectViewOptions, SidebarSort};
use opencode_i18n::t;
use opencode_kernel::Slot;
use opencode_kit::servers::ServerKey;
use opencode_ui::focus::FocusExt;
use opencode_ui::palette::Pal;
use rune::{Drag, El, Phase, TextStyle, Tx, el, icon, row, text};
use rustc_hash::{FxHashMap, FxHashSet};

use super::view_model::{
    ProjectHeadingRow, ProjectMoreRow, RunningLink, SectionHeading, SectionKind, SessionEntry, Spec, SpecEntries, SpecPinned, ViewInput,
};
use super::project_sort::{self, ordered_server_ids};
pub(crate) use super::project_sort::move_flags;
use crate::App;
use crate::view::{INSTANT, UI_MED};

const HEADING_FONT: TextStyle = TextStyle::new(12.0, 530.0).lh(16.0);
const HEADING_COUNT_FONT: TextStyle = TextStyle::new(11.0, 440.0).lh(16.0);

fn server_allowed(filter: Option<&str>, server: &ServerKey) -> bool {
    filter.is_none_or(|only| only == server.as_str())
}

pub(crate) fn active(s: &App) -> bool {
    s.settings.new_navigation.project_view()
}

fn key_for(server: &ServerKey, project_id: &str) -> Option<String> {
    if server.as_str().is_empty() || project_id.is_empty() || server.as_str().contains('\0') || project_id.contains('\0') {
        return None;
    }
    Some(format!("{}\0{project_id}", server.as_str()))
}

/// Stable per-server project key for Project View drag and Show more state.
pub(crate) fn scoped_key(server: &ServerKey, project_id: &str) -> Option<String> {
    key_for(server, project_id)
}

fn projectless_key(server: &ServerKey) -> String {
    format!("{}\0__projectless", server.as_str())
}

fn is_closed(closed: &HashSet<String>, server: &ServerKey, project_id: &str) -> bool {
    key_for(server, project_id).is_some_and(|key| closed.contains(&key))
}

fn pinned_ids<'a>(pinned: &'a BTreeMap<String, Vec<String>>, server: &ServerKey) -> &'a [String] {
    pinned.get(server.as_str()).map_or(&[], Vec::as_slice)
}

fn is_pinned_in(pinned: &BTreeMap<String, Vec<String>>, server: &ServerKey, project_id: &str) -> bool {
    pinned_ids(pinned, server).iter().any(|id| id == project_id)
}

/// Whether project `project_id` on `server` is pinned in Project View.
pub(crate) fn pinned(s: &App, server: &ServerKey, project_id: &str) -> bool {
    is_pinned_in(&s.project_state.organize_pinned, server, project_id)
}

struct Bucket {
    server: ServerKey,
    project_id: Option<String>,
    name: String,
    list: Vec<usize>,
    pinned: Vec<usize>,
    shelf_count: usize,
    shelf_first: Option<String>,
    order_index: usize,
}

/// Projects for Project View, grouped per server when more than one server is connected.
/// Every listed project appears (even with no visible sessions); projectless sessions keep a
/// "No project" bucket per server. Multi-server layouts get a static labeled server header
/// followed by that server's Projects. Pinned projects/sessions and the per-project session
/// limit are presentation options; project order and pins stay in native `sidebar.organize`.
pub(super) fn tree_specs(
    input: &ViewInput,
    body: Vec<usize>,
    shelved: &[usize],
    pinned_roots: &[usize],
    sort: SidebarSort,
    options: &ProjectViewOptions,
    build_recent: &dyn Fn(Vec<usize>) -> Vec<SessionEntry>,
    build_pinned: &dyn Fn(Vec<usize>) -> Vec<SessionEntry>,
) -> Vec<Spec> {
    let closed = &input.closed_projects;
    let filter = options.server_filter.as_deref();
    let limit = options.sessions_per_project;
    let mut buckets: Vec<Bucket> = Vec::new();
    let mut index: FxHashMap<(ServerKey, Option<String>), usize> = FxHashMap::default();
    for project in input.projects.iter() {
        if &*project.id == "global" || is_closed(closed, &project.server, &project.id) || !server_allowed(filter, &project.server) {
            continue;
        }
        let key = (project.server.clone(), Some(project.id.to_string()));
        if index.contains_key(&key) {
            continue;
        }
        let at = buckets.len();
        index.insert(key, at);
        buckets.push(Bucket {
            server: project.server.clone(),
            project_id: Some(project.id.to_string()),
            name: project.name.to_string(),
            list: Vec::new(),
            pinned: Vec::new(),
            shelf_count: 0,
            shelf_first: None,
            order_index: at,
        });
    }
    let mut bucket_for = |idx: usize, bundles: &mut Vec<Bucket>| -> usize {
        let session = &input.sessions[idx];
        let pid = session.project_id.as_deref().filter(|p| *p != "global").map(str::to_owned);
        let key = (session.server.clone(), pid.clone());
        if let Some(&at) = index.get(&key) {
            return at;
        }
        let at = bundles.len();
        let name = match &pid {
            Some(_) => session.project_name.to_string(),
            None => String::new(),
        };
        index.insert(key, at);
        bundles.push(Bucket {
            server: session.server.clone(),
            project_id: pid,
            name,
            list: Vec::new(),
            pinned: Vec::new(),
            shelf_count: 0,
            shelf_first: None,
            order_index: at,
        });
        at
    };
    for idx in body {
        if !server_allowed(filter, &input.sessions[idx].server) {
            continue;
        }
        let at = bucket_for(idx, &mut buckets);
        buckets[at].list.push(idx);
    }
    for &idx in shelved {
        if !server_allowed(filter, &input.sessions[idx].server) {
            continue;
        }
        let at = bucket_for(idx, &mut buckets);
        let bucket = &mut buckets[at];
        bucket.shelf_count += 1;
        if bucket.shelf_first.is_none() {
            bucket.shelf_first = Some(input.sessions[idx].uid.to_string());
        }
    }
    for &idx in pinned_roots {
        if !server_allowed(filter, &input.sessions[idx].server) {
            continue;
        }
        let at = bucket_for(idx, &mut buckets);
        buckets[at].pinned.push(idx);
    }

    let mut servers: Vec<(ServerKey, String)> = input
        .servers
        .iter()
        .filter(|srv| server_allowed(filter, &srv.key))
        .map(|srv| (srv.key.clone(), srv.name.clone()))
        .collect();
    for bucket in &buckets {
        if server_allowed(filter, &bucket.server) && !servers.iter().any(|(key, _)| *key == bucket.server) {
            servers.push((bucket.server.clone(), bucket.server.as_str().to_owned()));
        }
    }
    let multi = servers.len() > 1;
    let mut specs = vec![Spec {
        id: "pv:projects-header".into(),
        kind: SectionKind::Group,
        heading: Some(SectionHeading::Projects),
        entries: SpecEntries::Sessions(Vec::new()),
        collapsible: false,
        more: None,
        pinned: None,
    }];
    for (server, name) in servers {
        let saved = input.project_order.get(server.as_str());
        let pins = pinned_ids(&input.project_pinned, &server);
        let mut order: Vec<usize> = buckets
            .iter()
            .enumerate()
            .filter(|(_, b)| b.server == server)
            .map(|(i, _)| i)
            .collect();
        if order.is_empty() {
            continue;
        }
        order.sort_by_key(|&i| {
            let bucket = &buckets[i];
            if let Some(pin_rank) = bucket.project_id.as_deref().and_then(|id| pins.iter().position(|pin| pin == id)) {
                (0usize, pin_rank, bucket.order_index)
            } else {
                let rank = bucket
                    .project_id
                    .as_deref()
                    .and_then(|id| saved.and_then(|list| list.iter().position(|saved| saved == id)))
                    .unwrap_or(usize::MAX);
                (1usize, rank, bucket.order_index)
            }
        });
        if project_sort::lifts(options, sort) {
            order.sort_by_key(|&i| {
                let b = &buckets[i];
                !project_sort::project_active(sort, input, &b.list, &b.pinned, b.shelf_count)
            });
        }
        let pinned_project = |i: usize| {
            buckets[i].project_id.as_deref().is_some_and(|id| pins.iter().any(|pin| pin == id))
        };
        let has_pinned = order.iter().any(|&i| pinned_project(i));
        let has_unpinned = order.iter().any(|&i| !pinned_project(i));
        let pinned_count = order.iter().filter(|&&i| pinned_project(i)).count();
        let unpinned_count = order.len().saturating_sub(pinned_count);
        if multi {
            specs.push(Spec {
                id: format!("pv-server:{}", server.as_str()),
                kind: SectionKind::Group,
                heading: Some(SectionHeading::Server { name }),
                entries: SpecEntries::Sessions(Vec::new()),
                collapsible: false,
                more: None,
                pinned: None,
            });
        }
        if options.pinned_projects_section && has_pinned {
            specs.push(Spec {
                id: format!("pv-pinned-projects:{}", server.as_str()),
                kind: SectionKind::Group,
                heading: Some(SectionHeading::ProjectGroup { pinned: true, count: pinned_count }),
                entries: SpecEntries::Sessions(Vec::new()),
                collapsible: false,
                more: None,
                pinned: None,
            });
        }
        let mut showed_unpinned_group = false;
        for i in order {
            if options.pinned_projects_section
                && has_pinned
                && has_unpinned
                && !showed_unpinned_group
                && !pinned_project(i)
            {
                showed_unpinned_group = true;
                specs.push(Spec {
                    id: format!("pv-projects-group:{}", server.as_str()),
                    kind: SectionKind::Group,
                    heading: Some(SectionHeading::ProjectGroup { pinned: false, count: unpinned_count }),
                    entries: SpecEntries::Sessions(Vec::new()),
                    collapsible: false,
                    more: None,
                    pinned: None,
                });
            }
            let bucket = &buckets[i];
            let (id, project_id) = match &bucket.project_id {
                Some(pid) => (format!("pv:{}:{pid}", server.as_str()), Some(pid.clone())),
                None => (format!("pv:{}:__none", server.as_str()), None),
            };
            let heading = SectionHeading::Project {
                server: Some(server.clone()),
                project_id,
                name: bucket.name.clone(),
                shelf: bucket.shelf_first.clone().map(|uid| RunningLink { first_uid: Rc::from(uid), count: bucket.shelf_count }),
            };
            let show_key = bucket
                .project_id
                .as_deref()
                .and_then(|pid| key_for(&server, pid))
                .unwrap_or_else(|| projectless_key(&server));
            let show_all = input.expanded_projects.contains(&show_key);
            let plan = project_sort::project_sessions(
                input,
                &bucket.list,
                &bucket.pinned,
                options.pinned_sessions_section,
                input.selected.as_deref(),
                sort,
                project_sort::lifts(options, sort),
                limit,
                show_all,
            );
            let visible = plan.visible;
            let remaining = plan.remaining;
            let pinned = if options.pinned_sessions_section && (!plan.pinned.is_empty() || !plan.auto_pinned.is_empty()) {
                let mut order = plan.auto_pinned;
                order.extend(plan.pinned);
                let entries = build_pinned(order);
                (!entries.is_empty()).then(|| SpecPinned {
                    entries,
                    heading: t!("navigation.section.pinned").to_owned(),
                    next_heading: (!visible.is_empty()).then(|| t!("rune.navigation.project.sessions").to_owned()),
                })
            } else {
                None
            };
            let more = plan.has_more.then(|| ProjectMoreRow {
                uid: format!("more:{id}"),
                key: show_key,
                expanded: show_all,
                remaining,
            });
            specs.push(Spec {
                id,
                kind: SectionKind::Group,
                heading: Some(heading),
                entries: SpecEntries::Sessions(build_recent(visible)),
                collapsible: true,
                more,
                pinned,
            });
        }
    }
    specs
}

/// Reorders a project among its server's same-group projects using native `sidebar.organize`.
pub(crate) fn move_project(s: &mut App, server: &ServerKey, project_id: &str, delta: isize) {
    let (ids, group_pinned) = {
        let (input, _) = super::cached_view(s);
        let ids = ordered_server_ids(&input.projects, &input.project_order, &input.project_pinned, &input.closed_projects, server);
        let Some(pos) = ids.iter().position(|id| id == project_id) else { return };
        let Some(to) = pos.checked_add_signed(delta).filter(|&to| to < ids.len()) else { return };
        let group_pinned = is_pinned_in(&input.project_pinned, server, project_id);
        if is_pinned_in(&input.project_pinned, server, &ids[to]) != group_pinned {
            return;
        }
        let mut next = ids;
        next.swap(pos, to);
        let group: Vec<String> =
            next.iter().filter(|id| is_pinned_in(&input.project_pinned, server, id) == group_pinned).cloned().collect();
        (group, group_pinned)
    };
    set_group_order(s, server.as_str(), &ids, group_pinned);
}

/// Pins or unpins a project in the native window project state (`sidebar.organize.pinned`).
pub(crate) fn toggle_pin(s: &mut App, server: &ServerKey, project_id: &str) {
    let server_key = server.as_str().to_owned();
    let st = &mut *s.project_state;
    let was_pinned = if let Some(list) = st.organize_pinned.get_mut(&server_key) {
        if let Some(pos) = list.iter().position(|id| id == project_id) {
            list.remove(pos);
            true
        } else {
            false
        }
    } else {
        false
    };
    if st.organize_pinned.get(&server_key).is_some_and(Vec::is_empty) {
        st.organize_pinned.remove(&server_key);
    }
    if was_pinned {
        let order = st.organize_order.entry(server_key).or_default();
        order.retain(|id| id != project_id);
        order.insert(0, project_id.to_owned());
    } else {
        let pins = st.organize_pinned.entry(server_key.clone()).or_default();
        pins.retain(|id| id != project_id);
        pins.insert(0, project_id.to_owned());
        if let Some(order) = st.organize_order.get_mut(&server_key) {
            order.retain(|id| id != project_id);
        }
    }
}

/// Starts a new native session in project `project_id`, switching to its server when needed.
pub(crate) fn new_session(s: &mut App, server: &ServerKey, project_id: &str, tx: &mut Tx) {
    let dir = crate::servers::runtime::with_server(s, server, |s| s.project(project_id).map(|p| p.directory.clone()))
        .flatten()
        .or_else(|| {
            if *server == *crate::servers::runtime::active(s) {
                s.project(project_id).map(|p| p.directory.clone())
            } else {
                s.checkout.parked_project(server, project_id).map(|p| p.directory)
            }
        });
    if let Some(dir) = dir {
        if *server != *crate::servers::runtime::active(s) {
            crate::servers::runtime::switch(s, server);
        }
        s.new_session_in(&dir, tx);
    }
}

/// Writes one pin group's order into native `sidebar.organize` (pinned list or unpinned order).
fn set_group_order(s: &mut App, server: &str, ids: &[String], pinned_group: bool) {
    let mut clean: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        if !id.is_empty() && !clean.iter().any(|existing| existing == id) {
            clean.push(id.clone());
        }
    }
    let st = &mut *s.project_state;
    if pinned_group {
        if st.organize_pinned.get(server) == Some(&clean) {
            return;
        }
        st.organize_pinned.insert(server.to_owned(), clean);
    } else {
        if st.organize_order.get(server) == Some(&clean) {
            return;
        }
        st.organize_order.insert(server.to_owned(), clean);
    }
}

/// Where the blue drop line sits relative to a project header during a drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DropLine {
    Before,
    After,
}

/// The blue insertion line for project header `key` while another project is being dragged.
pub(crate) fn drop_line(s: &App, key: &str) -> Option<DropLine> {
    if !s.settings.new_navigation.project_options.show_drop_indicator {
        return None;
    }
    let state = s.kernel.slots.get(&PROJECT_DRAG);
    let ProjectDragState::Lifted { key: lifted, to, peers, .. } = &*state else { return None };
    if lifted == key {
        return None;
    }
    let others: Vec<&str> = peers.iter().map(|(k, _, _)| k.as_str()).filter(|k| *k != lifted.as_str()).collect();
    let pos = others.iter().position(|k| *k == key)?;
    if pos == *to {
        Some(DropLine::Before)
    } else if *to == others.len() && pos + 1 == others.len() {
        Some(DropLine::After)
    } else {
        None
    }
}

/// Pin toggle shown at a project header's end; pinned projects keep the accent visible.
pub(crate) fn pin_button(p: &Pal, server: &ServerKey, project_id: &str, is_pinned: bool) -> El {
    let label = if is_pinned { t!("rune.navigation.project.unpin") } else { t!("rune.navigation.project.pin") };
    let srv = server.clone();
    let pid = project_id.to_owned();
    let btn = el()
        .key(format!("pv-pin-{}-{project_id}", server.as_str()))
        .role("button")
        .label_static(label)
        .help(label)
        .size(20.0, 20.0)
        .radius(4.0)
        .center()
        .focus_inset(p)
        .hover(p.hover)
        .press(p.pressed)
        .hover_motion(INSTANT, INSTANT)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            tx.instant();
            toggle_pin(s, &srv, &pid);
        })
        .child(icon(&super::row_actions::PIN, 13.0).color(if is_pinned { p.accent } else { p.icon_muted }));
    if is_pinned || session_view::style::hover_none() {
        btn
    } else {
        session_view::style::hover_reveal(btn)
    }
}

/// Nested Pinned / Sessions heading inside an expanded project.
pub(crate) fn render_heading_row(p: &Pal, heading: &ProjectHeadingRow, pos: usize, size: usize, indent: f32) -> El {
    row()
        .key(format!("nav-pv-head-{}", heading.uid))
        .role("group")
        .label(format!("{} {}", heading.label, heading.count))
        .position_in_set(pos, size)
        .w_full()
        .h(24.0)
        .pl(8.0 + indent)
        .pr(8.0)
        .gap(4.0)
        .center_y()
        .child(text(heading.label.clone()).font(HEADING_FONT).color(p.muted))
        .child(text(heading.count.to_string()).font(HEADING_COUNT_FONT).color(p.faint))
}

/// The quiet Show N more / Show less control after a project's compact session list.
pub(crate) fn render_more_row(p: &Pal, more: &ProjectMoreRow, pos: usize, size: usize, indent: f32) -> El {
    let label = if more.expanded {
        t!("ui.common.showLess").to_owned()
    } else {
        t!("rune.navigation.project.showMore", count = more.remaining)
    };
    let key = more.key.clone();
    let expanded = more.expanded;
    row()
        .key(format!("nav-more-{}", more.uid))
        .role("button")
        .label(label.clone())
        .position_in_set(pos, size)
        .w_full()
        .h(28.0)
        .pl(8.0 + indent)
        .pr(8.0)
        .gap(8.0)
        .center_y()
        .radius(6.0)
        .focus_inset(p)
        .hover_group()
        .hover(p.hover)
        .press(p.pressed)
        .hover_motion(INSTANT, INSTANT)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            tx.instant();
            let set = &mut super::state_mut(s).expanded_projects;
            if expanded {
                set.remove(&key);
            } else {
                set.insert(key.clone());
            }
        })
        .child(crate::view::sidebar::section_head::fade(
            text(label).font(UI_MED).color(p.faint).group_color(p.text),
            UI_MED,
        ))
}

/// Live header rects for Project View's drag reorder (`note_drag_rect`), by scoped project key.
#[derive(Default)]
pub(crate) struct ProjectDragLive {
    rects: RefCell<FxHashMap<String, [f32; 4]>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum ProjectDragState {
    #[default]
    Idle,
    Pressed {
        key: String,
        touch: bool,
    },
    Lifted {
        key: String,
        from: usize,
        to: usize,
        dy: f32,
        peers: Vec<(String, f32, f32)>,
    },
    Dropped {
        key: String,
    },
}

pub(crate) static PROJECT_DRAG: Slot<ProjectDragState> = Slot::new();
pub(crate) static PROJECT_LIVE: Slot<ProjectDragLive> = Slot::new();

pub(crate) fn note_drag_rect(s: &App, key: &str, rect: [f32; 4]) {
    if !rect.iter().all(|v| v.is_finite()) {
        return;
    }
    let live = s.kernel.slots.untracked(&PROJECT_LIVE);
    let mut rects = live.rects.borrow_mut();
    if rects.get(key) != Some(&rect) {
        rects.insert(key.to_owned(), rect);
    }
}

pub(crate) fn drag_offset(s: &App, key: &str) -> f32 {
    match &*s.kernel.slots.get(&PROJECT_DRAG) {
        ProjectDragState::Lifted { key: lifted, dy, .. } if lifted == key => *dy,
        _ => 0.0,
    }
}

pub(crate) fn drag_lifted(s: &App, key: &str) -> bool {
    matches!(&*s.kernel.slots.get(&PROJECT_DRAG), ProjectDragState::Lifted { key: lifted, .. } if lifted == key)
}

pub(crate) fn take_drag_press(s: &mut App, key: &str) -> bool {
    if matches!(&*s.kernel.slots.untracked(&PROJECT_DRAG), ProjectDragState::Dropped { key: dropped } if dropped == key) {
        *s.kernel.slots.get_mut(&PROJECT_DRAG) = ProjectDragState::Idle;
        true
    } else {
        false
    }
}

pub(crate) fn poll_drag(s: &mut App) -> bool {
    if matches!(&*s.kernel.slots.untracked(&PROJECT_DRAG), ProjectDragState::Dropped { .. }) {
        *s.kernel.slots.get_mut(&PROJECT_DRAG) = ProjectDragState::Idle;
        true
    } else {
        false
    }
}

fn scoped_server_key(server: &str, project_id: &str) -> String {
    format!("{server}\0{project_id}")
}

fn drag_peers(s: &App, key: &str) -> Vec<(String, f32, f32)> {
    let Some((server_s, project_id)) = key.split_once('\0') else { return Vec::new() };
    let server = ServerKey::new(server_s);
    let keys = {
        let (input, _) = super::cached_view(s);
        let group_pinned = is_pinned_in(&input.project_pinned, &server, project_id);
        ordered_server_ids(&input.projects, &input.project_order, &input.project_pinned, &input.closed_projects, &server)
            .into_iter()
            .filter(|id| is_pinned_in(&input.project_pinned, &server, id) == group_pinned)
            .collect::<Vec<_>>()
    };
    let live = s.kernel.slots.untracked(&PROJECT_LIVE);
    let rects = live.rects.borrow();
    keys.into_iter()
        .filter_map(|id| {
            let key = scoped_server_key(server_s, &id);
            rects.get(&key).map(|r| (key, r[1], r[3]))
        })
        .collect()
}

fn update_lift(state: &mut ProjectDragState, raw_dy: f32) -> bool {
    let ProjectDragState::Lifted { from, peers, to, dy: stored, .. } = state else { return false };
    if *from >= peers.len() || peers.is_empty() {
        return false;
    }
    let (first, last, own) = (&peers[0], &peers[peers.len() - 1], &peers[*from]);
    let min_dy = first.1 - own.1;
    let max_dy = ((last.1 + last.2) - (own.1 + own.2)).max(min_dy);
    let dy = if raw_dy.is_finite() && min_dy.is_finite() && max_dy.is_finite() {
        raw_dy.clamp(min_dy, max_dy)
    } else {
        0.0
    };
    let center = own.1 + own.2 / 2.0 + dy;
    let next = peers.iter().enumerate().filter(|&(i, p)| { let mid = p.1 + p.2 / 2.0; i != *from && (mid < center || (mid == center && i > *from)) }).count();
    let changed = next != *to || (dy - *stored).abs() > f32::EPSILON;
    *to = next;
    *stored = dy;
    changed
}

fn reorder_drag(s: &mut App, key: &str, from: usize, to: usize, peers: &[(String, f32, f32)]) {
    let Some((server_s, project_id)) = key.split_once('\0') else { return };
    let mut peer_keys: Vec<String> = peers.iter().map(|(k, _, _)| k.clone()).collect();
    if from >= peer_keys.len() {
        return;
    }
    let moved = peer_keys.remove(from);
    peer_keys.insert(to.min(peer_keys.len()), moved);
    let peer_set: FxHashSet<String> = peer_keys.iter().cloned().collect();
    let server = ServerKey::new(server_s);
    let (mut full, group_pinned) = {
        let (input, _) = super::cached_view(s);
        let group_pinned = is_pinned_in(&input.project_pinned, &server, project_id);
        let full = ordered_server_ids(&input.projects, &input.project_order, &input.project_pinned, &input.closed_projects, &server)
            .into_iter()
            .filter(|id| is_pinned_in(&input.project_pinned, &server, id) == group_pinned)
            .map(|id| scoped_server_key(server_s, &id))
            .collect::<Vec<_>>();
        (full, group_pinned)
    };
    let mut next = peer_keys.into_iter();
    for slot in &mut full {
        if peer_set.contains(slot.as_str())
            && let Some(k) = next.next()
        {
            *slot = k;
        }
    }
    let ids: Vec<String> = full
        .into_iter()
        .filter_map(|k| k.split_once('\0').map(|(_, id)| id.to_owned()))
        .collect();
    set_group_order(s, server_s, &ids, group_pinned);
}

pub(crate) fn drag_header(s: &mut App, key: &str, d: &mut Drag, tx: &mut Tx) {
    if tx.button() != rune::PointerButton::Primary {
        return;
    }
    match d.phase {
        Phase::Down => {
            let touch = session_view::style::touch_controls();
            *s.kernel.slots.get_mut(&PROJECT_DRAG) = ProjectDragState::Pressed { key: key.to_owned(), touch };
        }
        Phase::Move => {
            let pressed = match &*s.kernel.slots.untracked(&PROJECT_DRAG) {
                ProjectDragState::Pressed { key: k, touch } if k == key => Some(*touch),
                _ => None,
            };
            if let Some(touch) = pressed {
                let slop = if touch { 8.0 } else { 4.0 };
                if d.dx.is_finite() && d.dy.is_finite() && d.dx.hypot(d.dy) >= slop {
                    let peers = drag_peers(s, key);
                    let Some(from) = peers.iter().position(|(k, _, _)| k == key) else { return };
                    if peers.len() < 2 {
                        *s.kernel.slots.get_mut(&PROJECT_DRAG) = ProjectDragState::Idle;
                        return;
                    }
                    let mut next = ProjectDragState::Lifted {
                        key: key.to_owned(),
                        from,
                        to: from,
                        dy: 0.0,
                        peers,
                    };
                    let _ = update_lift(&mut next, d.dy);
                    *s.kernel.slots.get_mut(&PROJECT_DRAG) = next;
                    tx.animated();
                }
            } else if matches!(&*s.kernel.slots.untracked(&PROJECT_DRAG), ProjectDragState::Lifted { .. }) {
                let mut state = std::mem::replace(&mut *s.kernel.slots.get_mut(&PROJECT_DRAG), ProjectDragState::Idle);
                let changed = update_lift(&mut state, d.dy);
                *s.kernel.slots.get_mut(&PROJECT_DRAG) = state;
                if changed {
                    tx.animated();
                }
            }
        }
        Phase::Up => {
            let state = std::mem::replace(&mut *s.kernel.slots.get_mut(&PROJECT_DRAG), ProjectDragState::Idle);
            match state {
                ProjectDragState::Lifted { key: lifted, from, to, peers, .. } if !d.cancelled() => {
                    *s.kernel.slots.get_mut(&PROJECT_DRAG) = ProjectDragState::Dropped { key: lifted.clone() };
                    if from != to {
                        reorder_drag(s, &lifted, from, to, &peers);
                    }
                    tx.animated();
                }
                dropped @ ProjectDragState::Dropped { .. } => {
                    *s.kernel.slots.get_mut(&PROJECT_DRAG) = dropped;
                }
                ProjectDragState::Pressed { .. } | ProjectDragState::Idle | ProjectDragState::Lifted { .. } => {}
            }
        }
    }
}
