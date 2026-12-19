//! Project View's presentation-only sort lifts and native project ordering.
//!
//! Recent lifts projects and sessions with an attention status; Running lifts projects and
//! sessions that are working (or have running descendants). Neither touches `sidebar.organize` or
//! `navigation.pins`, so clearing the status returns every row to its saved user order.

use std::collections::{BTreeMap, HashSet};

use opencode_feature_settings::new_navigation::{ProjectViewOptions, SidebarSort};
use opencode_kit::servers::ServerKey;

use super::model::{NavProject, NavSession, Status, ViewInput};
use crate::App;
use crate::tabs::pins::{PinItem, PinRef};

pub(crate) fn lifts(options: &ProjectViewOptions, sort: SidebarSort) -> bool {
    options.lift_active && matches!(sort, SidebarSort::Recent | SidebarSort::Running)
}

pub(crate) fn session_active(sort: SidebarSort, session: &NavSession) -> bool {
    match sort {
        SidebarSort::Recent => matches!(session.status, Status::Approval | Status::Question | Status::Failed | Status::Unread),
        SidebarSort::Running => session.status == Status::Working || session.running_children > 0,
        SidebarSort::Manual => false,
    }
}

pub(crate) fn project_active(sort: SidebarSort, input: &ViewInput, list: &[usize], pinned: &[usize], shelf: usize) -> bool {
    list.iter().chain(pinned).any(|&idx| session_active(sort, &input.sessions[idx])) || (shelf > 0 && sort == SidebarSort::Running)
}

pub(crate) fn lift_roots(sort: SidebarSort, roots: &mut Vec<usize>, input: &ViewInput) {
    if !matches!(sort, SidebarSort::Recent | SidebarSort::Running) {
        return;
    }
    roots.sort_by_key(|&idx| !session_active(sort, &input.sessions[idx]));
}

pub(crate) fn lift_pin_items(s: &App, items: Vec<PinItem>) -> Vec<PinItem> {
    let nav = &s.settings.new_navigation;
    if !nav.recent_list() || !lifts(&nav.project_options, nav.sidebar_sort) {
        return items;
    }
    let sort = nav.sidebar_sort;
    let (input, _) = super::cached_view(s);
    let active = |r: &PinRef| {
        input.sessions.iter().any(|ns| {
            ns.server == r.server && &*ns.id == r.session_id.as_str() && session_active(sort, ns)
        })
    };
    let mut rated: Vec<(bool, PinItem)> = items
        .into_iter()
        .map(|item| {
            let on = match &item {
                PinItem::Session(r) => active(r),
                PinItem::Group(g) => g.sessions.iter().any(active),
            };
            (!on, item)
        })
        .collect();
    rated.sort_by_key(|(rank, _)| *rank);
    rated.into_iter().map(|(_, item)| item).collect()
}

pub(crate) fn lifted_refs(s: &App) -> Vec<PinRef> {
    let mut out = Vec::new();
    for item in lift_pin_items(s, crate::tabs::pins::visible_items(s)) {
        match item {
            PinItem::Session(r) => out.push(r),
            PinItem::Group(g) => out.extend(crate::tabs::pins::visible_in_group(s, &g).into_iter().cloned()),
        }
    }
    out
}

pub(crate) struct ProjectSessions {
    pub(crate) visible: Vec<usize>,
    pub(crate) pinned: Vec<usize>,
    pub(crate) auto_pinned: Vec<usize>,
    pub(crate) has_more: bool,
    pub(crate) remaining: usize,
}

pub(crate) fn project_sessions(
    input: &ViewInput,
    list: &[usize],
    pinned: &[usize],
    pinned_section: bool,
    selected: Option<&str>,
    sort: SidebarSort,
    lift: bool,
    limit: usize,
    show_all: bool,
) -> ProjectSessions {
    let mut roots: Vec<usize> = list.iter().copied().filter(|&idx| input.sessions[idx].parent_id.is_none()).collect();
    roots.sort_unstable_by(|&a, &b| {
        let (sa, sb) = (&input.sessions[a], &input.sessions[b]);
        sb.activity.cmp(&sa.activity).then_with(|| sa.key.cmp(&sb.key))
    });
    let mut pinned_roots: Vec<usize> = pinned.iter().copied().filter(|&idx| input.sessions[idx].parent_id.is_none()).collect();
    if lift {
        pinned_roots.sort_by_key(|&idx| !session_active(sort, &input.sessions[idx]));
    }
    let (auto_pinned, roots) = if lift && pinned_section {
        roots.into_iter().partition(|&idx| session_active(sort, &input.sessions[idx]))
    } else {
        if lift {
            roots.sort_by_key(|&idx| !session_active(sort, &input.sessions[idx]));
        }
        (Vec::new(), roots)
    };
    let total = roots.len() + auto_pinned.len();
    let budget = if show_all || limit == 0 { usize::MAX } else { limit.saturating_sub(auto_pinned.len()) };
    let mut visible = if roots.len() <= budget {
        roots
    } else {
        let mut shown: Vec<usize> = roots.iter().take(budget).copied().collect();
        let mut present: rustc_hash::FxHashSet<usize> = shown.iter().copied().collect();
        for &idx in &roots {
            let session = &input.sessions[idx];
            let ongoing = matches!(session.status, Status::Working | Status::Approval | Status::Question);
            let selected = selected == Some(&*session.key);
            if !present.contains(&idx) && (ongoing || selected) {
                present.insert(idx);
                shown.push(idx);
            }
        }
        shown.sort_unstable_by(|&a, &b| {
            let (sa, sb) = (&input.sessions[a], &input.sessions[b]);
            sb.activity.cmp(&sa.activity).then_with(|| sa.key.cmp(&sb.key))
        });
        shown
    };
    if lift && auto_pinned.is_empty() {
        visible.sort_by_key(|&idx| !session_active(sort, &input.sessions[idx]));
    }
    let shown = auto_pinned.len() + visible.len();
    let has_more = limit > 0 && total > limit;
    let remaining = total.saturating_sub(shown);
    let auto_pinned = auto_pinned;
    ProjectSessions { visible, pinned: pinned_roots, auto_pinned, has_more, remaining }
}

fn key_for(server: &ServerKey, project_id: &str) -> Option<String> {
    if server.as_str().is_empty() || project_id.is_empty() || server.as_str().contains('\0') || project_id.contains('\0') {
        return None;
    }
    Some(format!("{}\0{project_id}", server.as_str()))
}

fn is_closed(closed: &HashSet<String>, server: &ServerKey, project_id: &str) -> bool {
    key_for(server, project_id).is_some_and(|key| closed.contains(&key))
}

fn pinned_ids<'a>(pinned: &'a BTreeMap<String, Vec<String>>, server: &ServerKey) -> &'a [String] {
    pinned.get(server.as_str()).map_or(&[], Vec::as_slice)
}

/// Project ids on `server` in saved user order: pinned projects first in their native pin order,
/// then the per-server `sidebar.organize.order` and collected order.
pub(crate) fn ordered_server_ids(
    projects: &[NavProject],
    order: &BTreeMap<String, Vec<String>>,
    pinned: &BTreeMap<String, Vec<String>>,
    closed: &HashSet<String>,
    server: &ServerKey,
) -> Vec<String> {
    let mut ids: Vec<(String, usize)> = Vec::new();
    for project in projects.iter().filter(|p| p.server == *server && &*p.id != "global") {
        let id = project.id.to_string();
        if is_closed(closed, server, &id) || ids.iter().any(|(existing, _)| *existing == id) {
            continue;
        }
        ids.push((id, ids.len()));
    }
    let saved = order.get(server.as_str());
    let pins = pinned_ids(pinned, server);
    ids.sort_by_key(|(id, collected)| {
        if let Some(pin_rank) = pins.iter().position(|pin| pin == id) {
            (0usize, pin_rank, *collected)
        } else {
            let rank = saved.and_then(|list| list.iter().position(|saved| saved == id)).unwrap_or(usize::MAX);
            (1usize, rank, *collected)
        }
    });
    ids.into_iter().map(|(id, _)| id).collect()
}

pub(crate) fn move_flags(s: &App, server: &ServerKey, project_id: &str) -> (bool, bool) {
    let (input, _) = super::cached_view(s);
    let ids = ordered_server_ids(&input.projects, &input.project_order, &input.project_pinned, &input.closed_projects, server);
    let Some(pos) = ids.iter().position(|id| id == project_id) else { return (false, false) };
    let pins = pinned_ids(&input.project_pinned, server);
    let group = pins.iter().any(|id| id == project_id);
    let same = |idx: usize| ids.get(idx).is_some_and(|id| pins.iter().any(|pin| pin == id) == group);
    (pos > 0 && same(pos - 1), pos + 1 < ids.len() && same(pos + 1))
}
