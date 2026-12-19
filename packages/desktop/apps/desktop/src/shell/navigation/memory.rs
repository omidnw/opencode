//! Approximate heap accounting for navigation state under `perf-monitor`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use opencode_kit::model::SharedStr;
use opencode_kit::servers::ServerKey;

use super::{DeferredFocus, NavState, model, source};

#[cfg(feature = "perf-monitor")]
pub(super) fn subagents_rc_bytes(map: &Rc<HashMap<String, model::SubagentView>>, seen_bytes: &mut HashSet<usize>) -> usize {
    if !seen_bytes.insert(Rc::as_ptr(map).addr()) {
        return 0;
    }
    let mut total = size_of::<HashMap<String, model::SubagentView>>()
        .saturating_add(map.capacity().saturating_mul(size_of::<String>() + size_of::<model::SubagentView>() + 1));
    for k in map.keys() {
        total = total.saturating_add(k.capacity());
    }
    total
}

#[cfg(feature = "perf-monitor")]
fn collapsed_rc_bytes(set: &Rc<HashSet<String>>, seen_bytes: &mut HashSet<usize>) -> usize {
    if !seen_bytes.insert(Rc::as_ptr(set).addr()) {
        return 0;
    }
    let mut total = size_of::<HashSet<String>>().saturating_add(set.capacity().saturating_mul(size_of::<String>() + 1));
    for k in set.iter() {
        total = total.saturating_add(k.capacity());
    }
    total
}

#[cfg(feature = "perf-monitor")]
fn nav_draft_bytes(d: &model::NavDraft) -> usize {
    d.key
        .len()
        .saturating_add(d.uid.len())
        .saturating_add(d.id.len())
        .saturating_add(d.project_id.as_deref().map_or(0, str::len))
        .saturating_add(d.preview.len())
}

#[cfg(feature = "perf-monitor")]
fn section_keys_rc_bytes(keys: &Rc<[(ServerKey, SharedStr)]>, seen_bytes: &mut HashSet<usize>) -> usize {
    if !seen_bytes.insert(Rc::as_ptr(keys).cast::<()>().addr()) {
        return 0;
    }
    let mut total = keys.len().saturating_mul(size_of::<(ServerKey, SharedStr)>());
    for (_, sid) in keys.iter() {
        total = total.saturating_add(sid.heap_bytes(seen_bytes));
    }
    total
}

#[cfg(feature = "perf-monitor")]
fn section_rc_bytes(sec: &Rc<model::Section>, seen_bytes: &mut HashSet<usize>) -> usize {
    if !seen_bytes.insert(Rc::as_ptr(sec).addr()) {
        return 0;
    }
    let mut total = size_of::<model::Section>()
        .saturating_add(sec.id.capacity())
        .saturating_add(sec.vhdr_key.capacity())
        .saturating_add(sec.rows.capacity().saturating_mul(size_of::<model::Row>()))
        .saturating_add(section_keys_rc_bytes(&sec.hidden_sessions, seen_bytes))
        .saturating_add(section_keys_rc_bytes(&sec.unread, seen_bytes))
        .saturating_add(section_keys_rc_bytes(&sec.read, seen_bytes));
    if let Some(h) = &sec.heading {
        total = total.saturating_add(match h {
            model::SectionHeading::Project { project_id, name, shelf, .. } => project_id
                .as_ref()
                .map_or(0, String::capacity)
                .saturating_add(name.capacity())
                .saturating_add(shelf.as_ref().map_or(0, |l| source::rc_str_bytes(&l.first_uid, seen_bytes))),
            model::SectionHeading::Server { name } => name.capacity(),
            model::SectionHeading::User { id, name } => id.capacity().saturating_add(name.capacity()),
            model::SectionHeading::Status(_)
            | model::SectionHeading::Date(_)
            | model::SectionHeading::Projects
            | model::SectionHeading::ProjectGroup { .. }
            | model::SectionHeading::Running
            | model::SectionHeading::Hidden => 0,
        });
    }
    for row in &sec.rows {
        match row {
            model::Row::Draft(d) => {
                total = total
                    .saturating_add(d.uid.capacity())
                    .saturating_add(d.vkey.capacity())
                    .saturating_add(nav_draft_bytes(&d.draft));
            }
            model::Row::Session(sr) => {
                total = total
                    .saturating_add(source::nav_session_rc_bytes(&sr.session, seen_bytes))
                    .saturating_add(sr.more.capacity().saturating_mul(size_of::<model::SubagentMore>()));
                for m in &sr.more {
                    total = total.saturating_add(m.parent_key.capacity()).saturating_add(m.parent_uid.capacity());
                }
            }
            model::Row::More(m) => total = total.saturating_add(m.uid.capacity()).saturating_add(m.key.capacity()),
            model::Row::Heading(h) => total = total.saturating_add(h.uid.capacity()).saturating_add(h.label.capacity()),
        }
    }
    total
}

impl NavState {
    /// Approximate heap bytes owned by `NavState` (`session_cache`, `view_cache`,
    /// `collapsed`, `subagents`, and `deferred_focus`), deduplicating shared
    /// `Rc` handles against `seen_bytes`.
    #[cfg(feature = "perf-monitor")]
    pub(crate) fn estimated_bytes(&self, seen_bytes: &mut HashSet<usize>) -> usize {
        let mut total = self
            .session_cache
            .try_borrow()
            .map_or(0, |cache| cache.estimated_bytes(seen_bytes))
            .saturating_add(collapsed_rc_bytes(self.collapsed.as_rc(), seen_bytes))
            .saturating_add(collapsed_rc_bytes(self.expanded_projects.as_rc(), seen_bytes))
            .saturating_add(self.subagents.capacity().saturating_mul(size_of::<(String, model::SubagentView)>()));
        for (k, _) in &self.subagents {
            total = total.saturating_add(k.capacity());
        }
        if let Ok(focus) = self.deferred_focus.try_borrow()
            && let DeferredFocus::Row(r) = &*focus
        {
            total = total.saturating_add(r.capacity());
        }
        if let Ok(cache) = self.view_cache.try_borrow()
            && let Some(cached) = cache.as_ref()
        {
            let (input, list) = (&cached.input, &cached.list);
            if seen_bytes.insert(Rc::as_ptr(input).addr()) {
                total = total
                    .saturating_add(size_of::<model::ViewInput>())
                    .saturating_add(input.selected.as_ref().map_or(0, String::capacity))
                    .saturating_add(source::nav_projects_rc_bytes(Some(&input.projects), seen_bytes))
                    .saturating_add(collapsed_rc_bytes(&input.collapsed, seen_bytes))
                    .saturating_add(collapsed_rc_bytes(&input.expanded_projects, seen_bytes))
                    .saturating_add(collapsed_rc_bytes(&input.closed_projects, seen_bytes))
                    .saturating_add(subagents_rc_bytes(&input.subagents, seen_bytes));
                if seen_bytes.insert(Rc::as_ptr(input.sessions.as_rc()).cast::<()>().addr()) {
                    total = total.saturating_add(input.sessions.len().saturating_mul(size_of::<Rc<model::NavSession>>()));
                    for s in &input.sessions {
                        total = total.saturating_add(source::nav_session_rc_bytes(s, seen_bytes));
                    }
                }
                if seen_bytes.insert(Rc::as_ptr(input.drafts.as_rc()).cast::<()>().addr()) {
                    total = total.saturating_add(input.drafts.len().saturating_mul(size_of::<model::NavDraft>()));
                    for d in &input.drafts {
                        total = total.saturating_add(nav_draft_bytes(d));
                    }
                }
                if seen_bytes.insert(Rc::as_ptr(input.pins.as_rc()).cast::<()>().addr()) {
                    total = total.saturating_add(input.pins.len().saturating_mul(size_of::<String>()));
                    for p in &input.pins {
                        total = total.saturating_add(p.capacity());
                    }
                }
                if seen_bytes.insert(Rc::as_ptr(input.servers.as_rc()).cast::<()>().addr()) {
                    total = total.saturating_add(input.servers.len().saturating_mul(size_of::<model::NavServer>()));
                    for srv in &input.servers {
                        total = total.saturating_add(srv.name.capacity());
                    }
                }
            }
            if seen_bytes.insert(Rc::as_ptr(list).addr()) {
                total = total
                    .saturating_add(size_of::<model::ListView>())
                    .saturating_add(list.sections.capacity().saturating_mul(size_of::<Rc<model::Section>>()));
                if seen_bytes.insert(Rc::as_ptr(&list.order).cast::<()>().addr()) {
                    total = total.saturating_add(list.order.len().saturating_mul(size_of::<String>()));
                    for k in list.order.iter() {
                        total = total.saturating_add(k.capacity());
                    }
                }
                for lines in [&list.lines_inline.0, &list.lines_shelf.0] {
                    if seen_bytes.insert(Rc::as_ptr(lines).cast::<()>().addr()) {
                        total = total.saturating_add(lines.len().saturating_mul(size_of::<model::NavLine>()));
                    }
                }
                for sec in &list.sections {
                    total = total.saturating_add(section_rc_bytes(sec, seen_bytes));
                }
            }
        }
        total
    }
}
