//! Fast-path selection and draft updates for a cached `ListView`.

use std::rc::Rc;

use super::{ListView, NavDraft, Row, Section, SectionKind, ViewInput, build_draft_rows, build_lines};

/// Fast-path selection update for [`ListView`] when only `selected` changed and neither the old
/// nor new selected row can alter section collapse reveal, archived/hidden visibility, or subagent
/// branch folding. Returns `None` to fall back cleanly to full [`project`](super::project).
pub(super) fn try_patch_selection(
    prev_list: &ListView,
    prev_input: &ViewInput,
    next_selected: Option<&str>,
) -> Option<ListView> {
    let prev_selected = prev_input.selected.as_deref();
    if prev_selected != next_selected {
        let is_safe = |key: &str| -> bool {
            for sec in &prev_list.sections {
                for r in &sec.rows {
                    match r {
                        Row::Draft(d) if &*d.draft.key == key => return !sec.collapsed,
                        Row::Session(sr) if &*sr.session.key == key => {
                            return !(sec.collapsed
                                || sr.archived
                                || sr.session.archived
                                || sr.session.hidden
                                || sr.hidden_until_reply
                                || sr.session.parent_id.is_some()
                                || sr.subagents.is_some());
                        }
                        _ => {}
                    }
                }
            }
            false
        };
        if prev_selected.is_some_and(|k| !is_safe(k)) || next_selected.is_some_and(|k| !is_safe(k)) {
            return None;
        }
    }
    Some(ListView {
        sections: prev_list.sections.clone(),
        order: Rc::clone(&prev_list.order),
        empty: prev_list.empty,
        lines_inline: (Rc::clone(&prev_list.lines_inline.0), prev_list.lines_inline.1),
        lines_shelf: (Rc::clone(&prev_list.lines_shelf.0), prev_list.lines_shelf.1),
        shelf_idx: prev_list.shelf_idx,
        hidden_pins: Rc::clone(&prev_list.hidden_pins),
    })
}

/// Fast-path draft update for [`ListView`] when only `ViewInput.drafts` changed. Replaces section 0
/// (`SectionKind::Drafts`) while sharing `sections[1..]`, and reuses `order`, `lines_inline`, and
/// `lines_shelf` in O(1) whenever draft row UIDs and virtual keys stay identical (e.g. typing on
/// line 1 of an active draft). Returns `None` when the `Drafts` section appears, disappears, or
/// breaks layout invariants so callers fall back cleanly to full [`project`](super::project).
pub(super) fn try_patch_drafts(prev_list: &ListView, next_drafts: &[NavDraft]) -> Option<ListView> {
    if prev_list.empty || next_drafts.is_empty() {
        return None;
    }
    let prev_sec = prev_list.sections.first()?;
    if prev_sec.kind != SectionKind::Drafts
        || prev_sec.id != "drafts"
        || prev_sec.heading.is_some()
        || prev_sec.collapsed
        || prev_sec.rows.is_empty()
        || !prev_sec.hidden_sessions.is_empty()
        || !prev_sec.unread.is_empty()
        || !prev_sec.read.is_empty()
    {
        return None;
    }
    let next_rows = build_draft_rows(next_drafts);
    let same_slots = prev_sec.rows.len() == next_rows.len()
        && prev_sec
            .rows
            .iter()
            .zip(&next_rows)
            .all(|(old, new)| matches!(old, Row::Draft(d) if d.uid == new.uid && d.vkey == new.vkey));
    let tail = if same_slots { None } else { Some(prev_list.order.get(prev_sec.rows.len()..)?) };
    let mut sections = prev_list.sections.clone();
    sections[0] = Rc::new(Section {
        id: prev_sec.id.clone(),
        vhdr_key: prev_sec.vhdr_key.clone(),
        kind: SectionKind::Drafts,
        heading: None,
        collapsible: false,
        collapsed: false,
        rows: next_rows.into_iter().map(Row::Draft).collect(),
        hidden_mark: None,
        hidden_sessions: Rc::clone(&prev_sec.hidden_sessions),
        unread: Rc::clone(&prev_sec.unread),
        read: Rc::clone(&prev_sec.read),
        running: 0,
    });
    let (order, lines_inline, lines_shelf) = if let Some(tail) = tail {
        let mut next_order = Vec::with_capacity(sections[0].rows.len() + tail.len());
        next_order.extend(sections[0].rows.iter().map(|r| r.uid().to_owned()));
        next_order.extend(tail.iter().cloned());
        let inline = build_lines(&sections, false);
        let shelf = if prev_list.shelf_idx.is_some() {
            build_lines(&sections, true)
        } else {
            (Rc::clone(&inline.0), inline.1)
        };
        (Rc::from(next_order), inline, shelf)
    } else {
        (
            Rc::clone(&prev_list.order),
            (Rc::clone(&prev_list.lines_inline.0), prev_list.lines_inline.1),
            (Rc::clone(&prev_list.lines_shelf.0), prev_list.lines_shelf.1),
        )
    };
    Some(ListView {
        sections,
        order,
        empty: false,
        lines_inline,
        lines_shelf,
        shelf_idx: prev_list.shelf_idx,
        hidden_pins: Rc::clone(&prev_list.hidden_pins),
    })
}
