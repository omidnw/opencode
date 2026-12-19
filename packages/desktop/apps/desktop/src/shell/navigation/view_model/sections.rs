//! Apply a section's collapse state to its rows.

use std::rc::Rc;

use opencode_kit::model::SharedStr;
use opencode_kit::servers::ServerKey;
use rustc_hash::FxHashMap;

use super::{
    DateSection, FamilyRequest, HiddenMark, NavSession, ProjectHeadingRow, Row, Section, SectionHeading, SessionEntry, Spec, SpecEntries,
    Status, ViewInput,
};

pub(super) fn finish(
    item: Spec,
    input: &ViewInput,
    requests: &FxHashMap<usize, FamilyRequest>,
    status_of: &dyn Fn(usize, &NavSession) -> Status,
    make_session_row: &dyn Fn(SessionEntry) -> Row,
) -> Section {
    let Spec { id, kind, heading, entries, collapsible: can_collapse, more, pinned } = item;
    // Today can't collapse: at midnight its sessions would slide into a collapsed Yesterday.
    // Static Project View server/group headers never fold; Hidden starts folded.
    let collapsible = can_collapse
        && heading.is_some()
        && !matches!(heading, Some(SectionHeading::Date(DateSection::Today)));
    let collapsed = collapsible && input.collapsed.contains(&id) != (kind == super::SectionKind::Hidden);
    let selected_key = input.selected.as_deref();
    let vhdr_key = format!("nav-vhdr-{}", id);
    let (mut rows, hidden_mark, hidden_sessions, unread, read, running) = match entries {
        SpecEntries::Drafts(drafts) => {
            let rows = drafts.into_iter().filter(|d| !collapsed || selected_key == Some(d.draft.key.as_ref())).map(Row::Draft).collect();
            let empty_keys: Rc<[(ServerKey, SharedStr)]> = Rc::from([]);
            (rows, None, Rc::clone(&empty_keys), Rc::clone(&empty_keys), empty_keys, 0)
        }
        SpecEntries::Sessions(entries) => {
            let mut pinned_entries = Vec::new();
            let mut pinned_heading = None;
            let mut next_heading = None;
            if let Some(block) = pinned {
                pinned_entries = block.entries;
                pinned_heading = Some(block.heading);
                next_heading = block.next_heading;
            }
            let mut unread: Vec<(ServerKey, SharedStr)> = Vec::new();
            let mut read: Vec<(ServerKey, SharedStr)> = Vec::new();
            let mut running = 0usize;
            for e in pinned_entries.iter().chain(entries.iter()) {
                let s = &input.sessions[e.idx];
                match status_of(e.idx, s) {
                    Status::Unread | Status::Failed => unread.push((s.server.clone(), s.id.clone())),
                    Status::Idle => read.push((s.server.clone(), s.id.clone())),
                    Status::Working => running += 1,
                    Status::Approval | Status::Question => {}
                }
            }
            let mut rows = Vec::new();
            let mut hidden_mark = None;
            let mut hidden_sessions: Vec<(ServerKey, SharedStr)> = Vec::new();
            if collapsed {
                // A collapsed section keeps only the selected row, except the Running tray, which folds
                // away entirely. Nested headings disappear while folded.
                let keep_selected = kind != super::SectionKind::Working;
                for mut e in pinned_entries.into_iter().chain(entries) {
                    let ses = &input.sessions[e.idx];
                    if keep_selected && selected_key == Some(ses.key.as_ref()) {
                        e.subagents = None;
                        e.more.clear();
                        rows.push(make_session_row(e));
                        continue;
                    }
                    hidden_sessions.push((ses.server.clone(), ses.id.clone()));
                    let st = status_of(e.idx, ses);
                    if requests.contains_key(&e.idx) {
                        hidden_mark = Some(HiddenMark::Attention);
                    } else if matches!(st, Status::Unread | Status::Failed) && hidden_mark != Some(HiddenMark::Attention) {
                        hidden_mark = Some(HiddenMark::Unread);
                    } else if st == Status::Working && hidden_mark.is_none() {
                        hidden_mark = Some(HiddenMark::Working);
                    }
                }
            } else {
                let regular_count = entries.len();
                if !pinned_entries.is_empty() {
                    let count = pinned_entries.len();
                    if let Some(label) = pinned_heading {
                        rows.push(Row::Heading(ProjectHeadingRow { uid: format!("{id}:pinned"), label, count }));
                    }
                    rows.extend(pinned_entries.into_iter().map(make_session_row));
                    if regular_count > 0 && let Some(label) = next_heading {
                        rows.push(Row::Heading(ProjectHeadingRow { uid: format!("{id}:sessions"), label, count: regular_count }));
                    }
                }
                rows.extend(entries.into_iter().map(make_session_row));
            }
            (rows, hidden_mark, Rc::from(hidden_sessions), Rc::from(unread), Rc::from(read), running)
        }
    };
    if let Some(more) = more
        && !collapsed
    {
        rows.push(Row::More(more));
    }
    Section { id, vhdr_key, kind, heading, collapsible, collapsed, rows, hidden_mark, hidden_sessions, unread, read, running }
}
