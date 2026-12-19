use std::rc::Rc;

use opencode_i18n::{plural, t};
use opencode_kit::model::Project;
use opencode_kit::servers::ServerKey;
use opencode_ui::focus::FocusExt;
use opencode_ui::palette::Pal;
use opencode_ui::popup::{self, Item, Menu};
use opencode_ui::virtual_key::with_prefixed_key;
use rune::{El, TextStyle, Tx, el, icon, row, spacer, text};
use rune_kit::shell::TabItemStatus;
use rune_theme_opencode::icons as ic;

use super::super::view_model::{DateSection, HiddenMark, Section, SectionHeading, StatusBucket};
use super::super::state_mut;
use crate::App;
use crate::view::sidebar::project_head::{self, Place};
use crate::view::sidebar::section_head;

const GROUP_COUNT: TextStyle = TextStyle::new(11.0, 440.0).lh(16.0);

fn section_title(heading: &SectionHeading) -> String {
    match heading {
        SectionHeading::Status(StatusBucket::NeedsYou) => t!("navigation.status.unread").to_owned(),
        SectionHeading::Status(StatusBucket::Running) => t!("navigation.section.running").to_owned(),
        SectionHeading::Status(StatusBucket::Idle) => t!("navigation.section.recent").to_owned(),
        SectionHeading::Date(date) => date_title(*date).to_owned(),
        SectionHeading::Project { name, .. } if name.is_empty() => t!("navigation.section.noProject").to_owned(),
        SectionHeading::Project { name, .. } | SectionHeading::Server { name } | SectionHeading::User { name, .. } => name.clone(),
        SectionHeading::Projects => t!("home.projects").to_owned(),
        SectionHeading::ProjectGroup { pinned: true, .. } => t!("navigation.section.pinned").to_owned(),
        SectionHeading::ProjectGroup { pinned: false, .. } => t!("home.projects").to_owned(),
        SectionHeading::Running => t!("navigation.section.running").to_owned(),
        SectionHeading::Hidden => t!("rune.navigation.section.hidden").to_owned(),
    }
}

fn date_title(date: DateSection) -> &'static str {
    match date {
        DateSection::Today => t!("navigation.section.date.today"),
        DateSection::Yesterday => t!("navigation.section.date.yesterday"),
        DateSection::Week => t!("navigation.section.date.week"),
        DateSection::LastWeek => t!("navigation.section.date.lastWeek"),
        DateSection::Month => t!("navigation.section.date.month"),
        DateSection::Older => t!("navigation.section.date.older"),
    }
}

pub(super) fn render_section_header(s: &App, p: &Pal, sec: &Section) -> El {
    let Some(heading) = &sec.heading else {
        return with_prefixed_key("nav-sec-hdr-", &sec.id, |key| el().key(key).w_full());
    };
    let (active_proj, parked_proj): (Option<&Project>, Option<(&ServerKey, &str)>) = match heading {
        SectionHeading::Project { server, project_id: Some(pid), .. } => {
            let active_srv = crate::servers::runtime::active(s);
            match server {
                Some(srv) if srv != active_srv => (None, Some((srv, pid.as_str()))),
                _ => (s.project(pid), None),
            }
        }
        _ => (None, None),
    };
    let pv = super::super::project_view::active(s);
    let pv_project = if pv {
        match heading {
            SectionHeading::Project { server: Some(srv), project_id: Some(pid), .. } => Some((srv.clone(), pid.clone())),
            _ => None,
        }
    } else {
        None
    };
    let icons_ver = matches!(heading, SectionHeading::Project { project_id: Some(_), .. }).then(|| {
        let _ = &*s.appearance_state.icons;
        (rune::Tracked::id(&s.appearance_state.icons), rune::Tracked::version(&s.appearance_state.icons))
    });
    let has_marks = !sec.unread.is_empty();
    let projectless = matches!(heading, SectionHeading::Project { project_id: None, .. })
        && (pv || crate::start_location::no_project(s));
    // Recent can be cleared out in one go: each session comes back on its next reply.
    let hide_all = matches!(heading, SectionHeading::Status(StatusBucket::Idle)) && !(sec.unread.is_empty() && sec.read.is_empty());
    // A project's group, in either sort, has the project's + and menu (`project_head`).
    let project = matches!(heading, SectionHeading::Project { .. });
    let has_context = project || has_marks || hide_all;
    let menu_server: Option<&ServerKey> = has_context.then(|| match heading {
        SectionHeading::Project { server: Some(srv), .. } => srv,
        _ => crate::servers::runtime::active(s),
    });
    let pv_project_key = pv_project
        .as_ref()
        .and_then(|(srv, pid)| super::super::project_view::scoped_key(srv, pid));
    let drag_offset = pv_project_key.as_ref().map_or(0.0, |key| super::super::project_view::drag_offset(s, key));
    let drag_lifted = pv_project_key.as_ref().is_some_and(|key| super::super::project_view::drag_lifted(s, key));
    let pv_pinned = pv_project
        .as_ref()
        .is_some_and(|(srv, pid)| super::super::project_view::pinned(s, srv, pid));
    let drop_line = pv_project_key.as_ref().and_then(|key| super::super::project_view::drop_line(s, key));
    let drop_line_tag = match drop_line {
        Some(super::super::project_view::DropLine::Before) => 1u8,
        Some(super::super::project_view::DropLine::After) => 2u8,
        None => 0u8,
    };
    let multi_server = pv
        && crate::servers::registry::visible(s).len() > 1
        && s.settings.new_navigation.project_options.server_filter.is_none();
    let hdr_ver = {
        use std::hash::{DefaultHasher, Hash, Hasher};
        fn hash_proj(h: &mut DefaultHasher, pr: Option<&Project>) {
            pr.map(|x| {
                (x.id.as_str(), x.name.as_str(), x.directory.as_str(), x.icon.source(&x.id), x.icon.color.as_str())
            })
            .hash(h);
        }
        let mut h = DefaultHasher::new();
        (
            (p.theme, p.generation, p.dark, p.forced, p.readable, opencode_ui::readability::stamp()),
            opencode_i18n::locale().id(),
            opencode_ui::scroller::device_scale().to_bits(),
            icons_ver,
            (sec.id.as_str(), sec.collapsible, sec.collapsed, sec.running, sec.hidden_mark.map(|m| m as u8)),
            (sec.hidden_sessions.len(), sec.rows.len()),
            projectless,
            menu_server.map(ServerKey::as_str),
            (pv, pv_project.as_ref().map(|(srv, pid)| (srv.as_str(), pid.as_str())), multi_server, pv_pinned, drop_line_tag),
            (drag_offset.to_bits(), drag_lifted),
            s.settings.new_navigation.show_count,
            session_view::style::hover_none(),
        )
            .hash(&mut h);
        if let Some((srv, pid)) = parked_proj {
            s.checkout.with_parked_project(srv, pid, |pr| hash_proj(&mut h, pr));
        } else {
            hash_proj(&mut h, active_proj);
        }
        match heading {
            SectionHeading::Status(b) => (1u8, *b as u8).hash(&mut h),
            SectionHeading::Project { server, project_id, name, shelf } => (
                2u8,
                server.as_ref().map(ServerKey::as_str),
                project_id.as_deref(),
                name.as_str(),
                shelf.as_ref().map(|l| (&*l.first_uid, l.count)),
            )
                .hash(&mut h),
            SectionHeading::Server { name } => (3u8, name.as_str()).hash(&mut h),
            SectionHeading::User { id, name } => (4u8, id.as_str(), name.as_str()).hash(&mut h),
            SectionHeading::Projects => 8u8.hash(&mut h),
            SectionHeading::ProjectGroup { pinned, count } => (9u8, *pinned, *count).hash(&mut h),
            SectionHeading::Running => 5u8.hash(&mut h),
            SectionHeading::Hidden => 6u8.hash(&mut h),
            SectionHeading::Date(d) => (7u8, d.id()).hash(&mut h),
        }
        sec.unread.len().hash(&mut h);
        for (srv, id) in sec.unread.iter() {
            (srv.as_str(), id.as_str()).hash(&mut h);
        }
        sec.read.len().hash(&mut h);
        for (srv, id) in sec.read.iter() {
            (srv.as_str(), id.as_str()).hash(&mut h);
        }
        h.finish()
    };
    with_prefixed_key("nav-sec-hdr-", &sec.id, |hdr_key| rune::memo(hdr_key, hdr_ver, || {
        let title = section_title(heading);
        let parked = parked_proj.and_then(|(srv, pid)| s.checkout.parked_project(srv, pid));
        let proj = parked.as_ref().or(active_proj);
        let place = match (heading, proj, menu_server) {
            (SectionHeading::Project { project_id: Some(_), .. }, Some(pr), Some(srv)) => Some((srv.clone(), Place::Project(pr.clone()))),
            (SectionHeading::Project { project_id: None, .. }, _, Some(srv)) if projectless => Some((srv.clone(), Place::Scratch)),
            _ => None,
        };
        let sec_id = sec.id.clone();
        // Match `packages/app/src/shell/navigation/list.tsx` (`SectionView` `leading`): project
        // avatar or server icon, followed by title and chevron.
        let leading = match heading {
            SectionHeading::Project { project_id: Some(_), name, .. } => {
                Some(el().key("avatar").size(16.0, 16.0).center().child(crate::icons::badge(s, p, proj, name)))
            }
            SectionHeading::Project { project_id: None, .. } if projectless => {
                Some(el().key("no-project-icon").size(16.0, 16.0).center().child(icon(&ic::FOLDER, 14.0).color(p.icon_muted)))
            }
            SectionHeading::Projects => Some(el().key("projects-icon").size(16.0, 16.0).center().child(icon(&ic::FOLDER, 14.0).color(p.icon_muted))),
            SectionHeading::Server { .. } => Some(el().key("server-icon").size(16.0, 16.0).center().child(icon(&ic::SERVER, 12.0).color(p.icon_muted))),
            _ => None,
        };
        let tray = matches!(heading, SectionHeading::Running);
        let label = match heading {
            SectionHeading::ProjectGroup { count, .. } => format!("{title} {count}"),
            _ => title.clone(),
        };
        let has_leading = leading.is_some();
        let running_group = tray || matches!(heading, SectionHeading::Status(StatusBucket::Running));
        let title_el = section_head::label(title, p.muted, has_leading);
        let group_count = match heading {
            SectionHeading::ProjectGroup { count, .. } => {
                Some(el().key("group-count").child(text(count.to_string()).font(GROUP_COUNT).color(p.faint)))
            }
            _ => None,
        };
        // No chevron: a collapsed section shows how many sessions it holds in a badge after its
        // name, and its status in the end slot, as Manual's headers do (`sections::header`).
        // Collapsed, Group by Status's Running keeps its name with only a spinner on the right.
        let status = if running_group {
            (sec.collapsed && sec.running > 0).then_some(TabItemStatus::Busy)
        } else {
            sec.hidden_mark.map(|m| match m {
                HiddenMark::Attention => TabItemStatus::Attention,
                HiddenMark::Unread => TabItemStatus::Unread,
                HiddenMark::Working => TabItemStatus::Busy,
            })
        };
        let add_project = matches!(heading, SectionHeading::Projects).then(|| {
            crate::view::home::projects::icon_button(p, "pv-add-project", t!("home.project.add"), &ic::PLUS, false)
                .on_press(|s: &mut App, tx: &mut Tx| s.open_project_dialog(tx))
        });
        let pin_project = pv_project
            .as_ref()
            .map(|(srv, pid)| super::super::project_view::pin_button(p, srv, pid, pv_pinned));
        let end = if pv {
            row()
                .key("tail")
                .gap(3.0)
                .center_y()
                .children(add_project)
                .children(pin_project)
                .children((!matches!(heading, SectionHeading::Projects)).then(|| crate::view::sidebar::sections::head_end_slot(p, status, false)))
        } else {
            section_head::tail(match &place {
                Some((server, place)) => crate::view::sidebar::sections::project_end_slot(p, status, server.clone(), place.clone()),
                None => crate::view::sidebar::sections::head_end_slot(p, status, false),
            })
        };
        let collapsed_count = section_head::folded_count(s, p, sec.collapsible && sec.collapsed, sec.hidden_sessions.len() + sec.rows.len());
        let indent = if multi_server && matches!(heading, SectionHeading::Project { .. } | SectionHeading::ProjectGroup { .. }) {
            10.0
        } else {
            0.0
        };
        let mut hdr = section_head::motion(
            row()
                .key(hdr_key)
                .label(label.clone())
                .w_full()
                .h(if tray { 32.0 } else { section_head::H })
                // The tray spans the sidebar's full width, so its header adds back the sidebar's insets.
                .pl(section_head::PAD_START + if tray { crate::view::sidebar::INSET_START } else { indent })
                .gap(section_head::GAP)
                .center_y()
                .radius(if tray { 0.0 } else { section_head::RADIUS }),
        );
        // A header that can't fold (Group by Date's Today) is only its name (`SectionHeader`'s
        // fallback, `list.tsx`, `opencode#69418`).
        if sec.collapsible {
            hdr = hdr.role("button").hover(p.hover).focus_inset(p);
        }
        if let SectionHeading::Project { shelf: Some(link), .. } = heading {
            let running = plural!("navigation.running", link.count);
            let shelf_id = sec.id.clone();
            let target = format!("nav-row-{}", link.first_uid);
            hdr = hdr
                .label(format!("{label}, {running}"))
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    if super::group_drag::take_press(s, &shelf_id) {
                        return;
                    }
                    tx.instant();
                    state_mut(s).collapsed.remove("working");
                    tx.scroll_into_view_in(super::SHELF_SCROLL_KEY, target.clone());
                    tx.focus_when_shown(target.clone(), true);
                })
                .children(leading)
                .child(title_el)
                .child(spacer())
                .child(text(running).font(section_head::LABEL).color(p.faint))
                .child(icon(&ic::ARROW_DOWN_TO_LINE, 12.0).color(p.icon_muted));
            hdr = hdr.child(end);
        } else {
            if sec.collapsible {
                // Folding rides the list's growth springs: the rows close or open as the
                // sections below slide.
                let drag_press = pv_project_key.clone();
                hdr = hdr.expanded(!sec.collapsed).on_press(move |s: &mut App, _: &mut Tx| {
                    if pv {
                        if drag_press.as_deref().is_some_and(|key| super::super::project_view::take_drag_press(s, key)) {
                            return;
                        }
                    } else if super::group_drag::take_press(s, &sec_id) {
                        return;
                    }
                    let c = &mut state_mut(s).collapsed;
                    if !c.remove(&sec_id) {
                        c.insert(sec_id.clone());
                    }
                });
            }
            hdr = if tray {
                hdr.child(title_el).child(section_head::count_badge(p, sec.hidden_sessions.len() + sec.rows.len())).child(spacer())
            } else {
                hdr.children(leading).child(title_el).children(collapsed_count).child(spacer()).children(group_count)
            };
            hdr = hdr.child(end);
        }
        hdr = hdr.pr(section_head::PAD_END + if tray { crate::view::sidebar::INSET_END + crate::view::sidebar::GAP_ROOM } else { 0.0 });
        if let Some(key) = pv_project_key.clone() {
            let layout_key = key.clone();
            hdr = hdr
                .on_layout_tx(move |s: &mut App, rect: [f32; 4], tx: &mut Tx| {
                    tx.live_only();
                    super::super::project_view::note_drag_rect(s, &layout_key, rect);
                })
                .on_drag(move |s: &mut App, d: &mut rune::Drag, tx: &mut Tx| {
                    super::super::project_view::drag_header(s, &key, d, tx);
                });
        } else if !pv && matches!(heading, SectionHeading::Project { .. }) {
            // A project's group moves by its header (`group_drag`).
            let drag_id = sec.id.clone();
            hdr = hdr.on_drag(move |s: &mut App, d: &mut rune::Drag, tx: &mut Tx| super::group_drag::on_drag(s, &drag_id, d, tx));
        }
        if drag_offset != 0.0 || drag_lifted {
            hdr = hdr.offset(0.0, drag_offset);
            if drag_lifted {
                hdr = hdr.raise();
            }
        }
        if let Some(line) = drop_line {
            let y = match line {
                super::super::project_view::DropLine::Before => -1.0,
                super::super::project_view::DropLine::After => section_head::H - 1.0,
            };
            hdr = hdr.child(
                el().key("pv-drop-line").absolute(0.0, y).w_full().h(2.0).radius(1.0).fill(p.bg_accent).a11y_hidden(),
            );
        }
        let project_id = match heading {
            SectionHeading::Project { project_id: Some(pid), .. } => Some(pid.clone()),
            _ => None,
        };
        if let Some(server) = menu_server {
            let server = server.clone();
            let unread = Rc::clone(&sec.unread);
            let read = Rc::clone(&sec.read);
            let (fold_id, folded, name) = (sec.id.clone(), sec.collapsed, label.clone());
            let pv_move = pv_project.clone();
            hdr = hdr.on_secondary_press(move |s: &mut App, press, tx| {
                if pv {
                    let mut has_base = false;
                    let mut menu = if projectless {
                        has_base = true;
                        Menu::new(t!("navigation.section.noProject")).item(Item::new("new", t!("command.session.new")))
                    } else if project_id.is_some() {
                        has_base = true;
                        let mut m = Menu::new(t!("common.moreOptions"));
                        if let Some((srv, pid)) = &pv_move {
                            let (up, down) = super::super::project_view::move_flags(s, srv, pid);
                            let pin_label = if super::super::project_view::pinned(s, srv, pid) {
                                t!("rune.navigation.project.unpin")
                            } else {
                                t!("rune.navigation.project.pin")
                            };
                            m = m
                                .item(Item::new("pv:new", t!("command.session.new")))
                                .item(Item::new("pv:pin", pin_label))
                                .item(Item::new("pv:move-up", t!("sidebar.recent.moveUp")).enabled(up))
                                .item(Item::new("pv:move-down", t!("sidebar.recent.moveDown")).enabled(down))
                                .separator();
                        }
                        m.item(Item::new("edit", t!("dialog.project.edit.title")))
                            .separator()
                            .item(Item::new("close", t!("common.close")))
                    } else {
                        Menu::new(t!("common.moreOptions"))
                    };
                    if !unread.is_empty() {
                        if has_base {
                            menu = menu.separator();
                        }
                        menu = menu.item(Item::new("sec:mark-read", t!("navigation.section.markAllRead")));
                    }
                    if hide_all {
                        if has_base || !unread.is_empty() {
                            menu = menu.separator();
                        }
                        let fold = if folded { t!("rune.navigation.section.expand") } else { t!("rune.navigation.section.collapse") };
                        menu = menu.item(Item::new("sec:fold", fold)).submenu(
                            "sec:hide-all",
                            t!("rune.navigation.section.hideAll"),
                            super::super::row_actions::hide_menu(t!("rune.navigation.section.hideAll"), false),
                        );
                    }
                    let (pid, srv, unread, read, fold_id) =
                        (project_id.clone(), server.clone(), Rc::clone(&unread), Rc::clone(&read), fold_id.clone());
                    let pv_move = pv_move.clone();
                    popup::open(s, menu, press, tx, move |s: &mut App, picked, tx| {
                        let Some(picked) = picked else { return };
                        tx.instant();
                        match picked {
                            "new" => s.start_scratch(crate::start_location::Scratch::New, tx),
                            "pv:new" => {
                                if let Some((m_srv, m_pid)) = &pv_move {
                                    super::super::project_view::new_session(s, m_srv, m_pid, tx);
                                }
                            }
                            "pv:pin" => {
                                if let Some((m_srv, m_pid)) = &pv_move {
                                    super::super::project_view::toggle_pin(s, m_srv, m_pid);
                                }
                            }
                            "pv:move-up" | "pv:move-down" => {
                                if let Some((m_srv, m_pid)) = &pv_move {
                                    let delta = if picked == "pv:move-up" { -1 } else { 1 };
                                    super::super::project_view::move_project(s, m_srv, m_pid, delta);
                                }
                            }
                            "edit" => {
                                if let Some(id) = &pid {
                                    s.open_project_settings(&srv, id, tx);
                                }
                            }
                            "close" => {
                                if let Some(id) = &pid {
                                    s.close_project(&srv, id, tx);
                                }
                            }
                            "sec:mark-read" => project_head::mark_read(s, &unread),
                            "sec:fold" => {
                                let c = &mut state_mut(s).collapsed;
                                if !c.remove(&fold_id) {
                                    c.insert(fold_id.clone());
                                }
                            }
                            hide if hide.starts_with("hide:") => {
                                let keys: Vec<_> = unread.iter().chain(read.iter()).cloned().collect();
                                project_head::hide_all(s, &keys, hide, tx);
                            }
                            _ => {}
                        }
                    });
                    return;
                }
                let fold_id = fold_id.clone();
                let fold: Rc<dyn Fn(&mut App, &mut Tx)> = Rc::new(move |s: &mut App, _: &mut Tx| {
                    let c = &mut state_mut(s).collapsed;
                    if !c.remove(&fold_id) {
                        c.insert(fold_id.clone());
                    }
                });
                if project {
                    let group = project_head::Group {
                        server: server.clone(),
                        name: name.clone(),
                        place: place.clone().map(|(_, place)| place),
                        unread: unread.to_vec(),
                        clear: project_head::Clear::Hide(unread.iter().chain(read.iter()).cloned().collect()),
                        collapsed: folded,
                        fold,
                    };
                    return project_head::open_menu(s, group, press.into(), tx);
                }
                let mut menu = Menu::new(t!("common.moreOptions"));
                if !unread.is_empty() {
                    menu = menu.item(Item::new("sec:mark-read", t!("navigation.section.markAllRead")));
                }
                if hide_all {
                    if !unread.is_empty() {
                        menu = menu.separator();
                    }
                    let fold = if folded { t!("rune.navigation.section.expand") } else { t!("rune.navigation.section.collapse") };
                    menu = menu.item(Item::new("sec:fold", fold)).submenu(
                        "sec:hide-all",
                        t!("rune.navigation.section.hideAll"),
                        super::super::row_actions::hide_menu(t!("rune.navigation.section.hideAll"), false),
                    );
                }
                let (unread, read) = (Rc::clone(&unread), Rc::clone(&read));
                popup::open(s, menu, press, tx, move |s: &mut App, picked, tx| {
                    let Some(picked) = picked else { return };
                    tx.instant();
                    match picked {
                        "sec:mark-read" => project_head::mark_read(s, &unread),
                        "sec:fold" => fold(s, tx),
                        hide if hide.starts_with("hide:") => {
                            let keys: Vec<_> = unread.iter().chain(read.iter()).cloned().collect();
                            project_head::hide_all(s, &keys, hide, tx);
                        }
                        _ => {}
                    }
                });
            });
        }
        hdr
    }))
}
