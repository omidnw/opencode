//! List options menu for New navigation's Sessions sidebar
//! (`packages/app/src/shell/navigation/view-menu.tsx`, `opencode#68927`): Sort first, then Group by,
//! Show on row and Actions (sorted by Manual, its own Group by).

use opencode_feature_settings::new_navigation::{GroupBy, HideAction, ManualGroupBy, RowAction, SidebarSort, SidebarView, toggle_row_action};
use opencode_i18n::t;
use opencode_kit::servers::ServerKey;
use opencode_ui::focus::FocusExt;
use opencode_ui::palette::Pal;
use opencode_ui::popup::{self, Item, Menu, MenuButton as _};
use rune::{Align, Color, El, Tx, el, icon};
use rune_theme_opencode::icons as ic;

use crate::App;

pub(crate) const ANCHOR: &str = "navigation-view";

// Close in packages/app/src/shell/navigation/sidebar.tsx hides the project until it's used
// again. Offer the reverse here too: otherwise even the last project can disappear with no
// way to bring it back from the list. Only look up closed folders when opening the menu.
fn closed_projects(s: &App, targets: &mut Vec<(ServerKey, String)>) -> Menu {
    let (input, _) = super::cached_view(s);
    let mut items = Vec::new();
    for server in &input.servers {
        let mut collect = |projects: &[opencode_kit::model::Project], closed: &[String]| {
            if closed.is_empty() {
                return;
            }
            let mut seen = rustc_hash::FxHashSet::default();
            for p in projects.iter().filter(|p| closed.contains(&p.id)) {
                if !seen.insert(opencode_servers::home::same_directory_key(&p.directory)) {
                    continue;
                }
                let mut item = Item::new(format!("navv:open:{}", targets.len()), p.name.clone());
                if input.servers.len() > 1 {
                    item = item.hint(server.name.clone());
                }
                targets.push((server.key.clone(), p.id.clone()));
                items.push(item);
            }
        };
        if server.key == *crate::servers::runtime::active(s) {
            collect(&s.projects, &s.project_state.closed);
        } else {
            s.checkout.with_parked_nav(&server.key, |link, closed, _, _, _| {
                link.with_home_data(|projects, _, _, _, _| collect(projects, closed))
            });
        }
    }
    Menu::new(t!("command.project.open")).items(items)
}

fn reopen(s: &mut App, server: &ServerKey, id: &str, tx: &mut Tx) {
    // Use the same persisted, directory-aware path as opening one of its sessions
    // (packages/app/src/runtime/server/registry.tsx), without changing the active session.
    crate::servers::runtime::with_server(s, server, |s| {
        if s.project(id).is_some() && s.is_project_closed(id) {
            s.touch_project(id);
        }
    });
    let section = format!("project:{}\0{id}", server.as_str());
    super::state_mut(s).collapsed.remove(&section);
    tx.scroll_into_view_in(super::list::SCROLL_KEY, format!("nav-vhdr-{section}"));
}

const PROJECT_LIMITS: [usize; 6] = [3, 5, 9, 12, 15, 0];

fn project_limit_label(limit: usize) -> String {
    if limit == 0 { t!("rune.navigation.project.all").to_owned() } else { limit.to_string() }
}

/// Project View's own options: pinned section toggles, sessions-per-project limit and
/// multi-server filter.
fn project_view_menu(s: &App) -> Menu {
    let opts = &s.settings.new_navigation.project_options;
    let limits = PROJECT_LIMITS.into_iter().fold(
        Menu::new(t!("rune.navigation.project.sessionsPerProject")).min_width(160.0),
        |m, n| m.item(Item::new(format!("navv:pv:limit:{n}"), project_limit_label(n)).radio(opts.sessions_per_project == n)),
    );
    let mut menu = Menu::new(t!("rune.navigation.view.projects"))
        .min_width(220.0)
        .item(
            Item::new("navv:pv:pinned-projects", t!("rune.navigation.project.pinnedProjects"))
                .checked(opts.pinned_projects_section)
                .keep_open(),
        )
        .item(
            Item::new("navv:pv:pinned-sessions", t!("rune.navigation.project.pinnedSessions"))
                .checked(opts.pinned_sessions_section)
                .keep_open(),
        )
        .item(
            Item::new("navv:pv:lift-active", t!("rune.navigation.project.liftActive"))
                .checked(opts.lift_active)
                .keep_open(),
        )
        .item(
            Item::new("navv:pv:drop-indicator", t!("rune.navigation.project.showDropIndicator"))
                .checked(opts.show_drop_indicator)
                .keep_open(),
        )
        .item(
            Item::new("navv:pv:pinned-strip", t!("rune.navigation.project.showPinnedUnderAutomations"))
                .checked(opts.show_pinned_under_automations)
                .keep_open(),
        )
        .submenu_value(
            "navv:pv:limit",
            t!("rune.navigation.project.sessionsPerProject"),
            project_limit_label(opts.sessions_per_project),
            limits,
        );
    if crate::servers::registry::visible(s).len() > 1 {
        let (input, _) = super::cached_view(s);
        let current = opts
            .server_filter
            .as_deref()
            .and_then(|only| input.servers.iter().find(|srv| srv.key.as_str() == only).map(|srv| srv.name.clone()))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| t!("rune.navigation.project.allServers").to_owned());
        let mut servers = Menu::new(t!("rune.navigation.project.servers"))
            .min_width(160.0)
            .item(Item::new("navv:pv:server:all", t!("rune.navigation.project.allServers")).radio(opts.server_filter.is_none()));
        for srv in input.servers.iter() {
            let key = srv.key.as_str();
            if key.is_empty() || key.contains('\0') {
                continue;
            }
            let label = if srv.name.is_empty() { key.to_owned() } else { srv.name.clone() };
            servers = servers.item(
                Item::new(format!("navv:pv:server:{key}"), label).radio(opts.server_filter.as_deref() == Some(key)),
            );
        }
        menu = menu.submenu_value("navv:pv:server", t!("rune.navigation.project.servers"), current, servers);
    }
    menu
}

/// View: the Sidebar's Recent list as flat sessions or projects with their sessions.
fn view_submenu(s: &App) -> Menu {
    let current = s.settings.new_navigation.sidebar_view;
    SidebarView::ALL.into_iter().fold(
        Menu::new(t!("rune.navigation.view.view")).min_width(160.0),
        |m, o| m.item(Item::new(format!("navv:view:{}", o.name()), o.label()).radio(o == current)),
    )
}

/// Sort: Recent (every session), Manual (open tabs, like side tabs), or Running (active work first).
fn sort_submenu(s: &App) -> Menu {
    let current = s.settings.new_navigation.sidebar_sort;
    SidebarSort::ALL.into_iter().fold(
        Menu::new(t!("rune.navigation.sort.title")).min_width(160.0),
        |m, o| m.item(Item::new(format!("navv:sort:{}", o.name()), o.label()).radio(o == current)),
    )
}

fn sort_menu(s: &App) -> Menu {
    let current = s.settings.new_navigation.sidebar_sort;
    Menu::new(t!("navigation.view.title"))
        .align(Align::End)
        .min_width(220.0)
        .gap(4.0)
        .submenu_value("navv:sort", t!("rune.navigation.sort.title"), current.label(), sort_submenu(s))
}

/// Show on row: toggles that stay open. Server only while more than one server is connected.
/// Session count is the badge on a folded section's header.
fn row_menu(s: &App) -> Menu {
    let nav = &s.settings.new_navigation;
    let servers = crate::servers::registry::visible(s).len();
    Menu::new(t!("rune.navigation.view.row"))
        .min_width(160.0)
        .item(Item::new("navv:toggle:time", t!("navigation.layout.item.time")).checked(nav.show_time).keep_open())
        .item(Item::new("navv:toggle:project", t!("rune.navigation.row.project")).checked(nav.show_project).keep_open())
        .items((servers > 1).then(|| Item::new("navv:toggle:server", t!("rune.navigation.row.server")).checked(nav.show_server).keep_open()))
        .item(Item::new("navv:toggle:count", t!("rune.navigation.row.count")).checked(nav.show_count).keep_open())
}

/// Actions: the row's hover buttons, toggles that stay open. Hide picks what its button does:
/// off, always one choice, or ask each time; Manual (open tabs) has no Hide.
fn actions_menu(s: &App, manual: bool) -> Menu {
    let nav = &s.settings.new_navigation;
    RowAction::ALL.iter().filter(|&&a| !(manual && a == RowAction::HideUntilReply)).fold(Menu::new(t!("rune.navigation.view.actions")).min_width(160.0), |m, &a| {
        let on = nav.row_actions.contains(&a);
        if a != RowAction::HideUntilReply {
            return m.item(Item::new(format!("navv:action:{}", a.name()), a.label()).checked(on).keep_open());
        }
        let pick = |h: HideAction| Item::new(format!("navv:hide:{}", h.name()), h.label()).radio(on && nav.hide_action == h).keep_open();
        let hide = Menu::new(a.label())
            .min_width(160.0)
            .item(Item::new("navv:hide:off", t!("rune.navigation.hide.off")).radio(!on).keep_open())
            .separator()
            .items(HideAction::ALL.into_iter().filter(|&h| h != HideAction::Ask).map(pick))
            .separator()
            .item(pick(HideAction::Ask));
        let value = if on { nav.hide_action.label() } else { t!("rune.navigation.hide.off") };
        m.submenu_value("navv:hideAction", a.label(), value, hide)
    })
}

/// The Sidebar sorted by Manual's menu: Sort, Group by (none, or project), Show on row and Actions.
fn manual_menu(s: &App) -> Menu {
    let current = s.settings.new_navigation.manual_group_by;
    let group_by = ManualGroupBy::ALL.into_iter().fold(
        Menu::new(t!("navigation.setting.groupBy.title")).min_width(160.0),
        |m, g| m.item(Item::new(format!("navv:manualGroupBy:{}", g.name()), g.label()).radio(g == current)),
    );
    sort_menu(s)
        .submenu_value("navv:manualGroupBy", t!("navigation.setting.groupBy.title"), current.label(), group_by)
        .submenu("navv:row", t!("rune.navigation.view.row"), row_menu(s))
        .submenu("navv:actions", t!("rune.navigation.view.actions"), actions_menu(s, true))
}

fn build_menu(s: &App) -> Menu {
    if s.settings.new_navigation.manual_list() {
        return manual_menu(s);
    }
    let nav = &s.settings.new_navigation;
    let servers = crate::servers::registry::visible(s).len();
    let eff_group = nav.group_by.effective(servers);
    let group_by = GroupBy::for_servers(servers).into_iter().fold(
        Menu::new(t!("navigation.setting.groupBy.title")).min_width(160.0),
        |m, g| m.item(Item::new(format!("navv:groupBy:{}", g.name()), g.label()).radio(g == eff_group)),
    );
    // Sidebar Recent (List and Project view) opens the menu from the sliders button towards the
    // main pane, as the plugin's List options does.
    let mut menu = Menu::new(t!("navigation.view.title"))
        .min_width(220.0)
        .gap(4.0)
        .submenu_value("navv:view", t!("rune.navigation.view.view"), nav.sidebar_view.label(), view_submenu(s))
        .submenu_value("navv:sort", t!("rune.navigation.sort.title"), nav.sidebar_sort.label(), sort_submenu(s));
    if nav.project_view() {
        menu = menu.submenu("navv:pv", t!("rune.navigation.view.projects"), project_view_menu(s));
    } else {
        menu = menu.submenu_value("navv:groupBy", t!("navigation.setting.groupBy.title"), eff_group.label(), group_by);
    }
    menu.submenu("navv:row", t!("rune.navigation.view.row"), row_menu(s))
        .submenu("navv:actions", t!("rune.navigation.view.actions"), actions_menu(s, false))
}

fn handle_pick(s: &mut App, picked: &str, tx: &mut Tx) {
    let Some(rest) = picked.strip_prefix("navv:") else { return };
    if let Some(option) = rest.strip_prefix("pv:") {
        if option == "pinned-projects" {
            s.change_settings(|x| {
                let o = &mut x.new_navigation.project_options;
                o.pinned_projects_section = !o.pinned_projects_section;
            });
        } else if option == "pinned-sessions" {
            s.change_settings(|x| {
                let o = &mut x.new_navigation.project_options;
                o.pinned_sessions_section = !o.pinned_sessions_section;
            });
        } else if option == "lift-active" {
            s.change_settings(|x| {
                let o = &mut x.new_navigation.project_options;
                o.lift_active = !o.lift_active;
            });
        } else if option == "drop-indicator" {
            s.change_settings(|x| {
                let o = &mut x.new_navigation.project_options;
                o.show_drop_indicator = !o.show_drop_indicator;
            });
        } else if option == "pinned-strip" {
            s.change_settings(|x| {
                let o = &mut x.new_navigation.project_options;
                o.show_pinned_under_automations = !o.show_pinned_under_automations;
            });
        } else if let Some(v) = option.strip_prefix("limit:") {
            let next = v.parse::<usize>().unwrap_or(5).min(999);
            s.change_settings(|x| x.new_navigation.project_options.sessions_per_project = next);
        } else if let Some(v) = option.strip_prefix("server:") {
            let next = if v == "all" { None } else { Some(v.to_owned()) };
            s.change_settings(|x| x.new_navigation.project_options.server_filter = next);
        }
        return;
    }
    if let Some(v) = rest.strip_prefix("view:") {
        let next = SidebarView::parse(Some(v));
        s.change_settings(|x| x.new_navigation.sidebar_view = next);
        return;
    }
    if let Some(v) = rest.strip_prefix("sort:") {
        let next = SidebarSort::parse(Some(v));
        s.change_settings(|x| x.new_navigation.sidebar_sort = next);
        s.sync_tab_layout(tx);
        return;
    }
    if let Some(v) = rest.strip_prefix("manualGroupBy:") {
        let next = ManualGroupBy::parse(Some(v));
        s.change_settings(|x| x.new_navigation.manual_group_by = next);
        return;
    }
    if let Some(v) = rest.strip_prefix("groupBy:") {
        let next = GroupBy::parse(Some(v));
        s.change_settings(|x| x.new_navigation.group_by = next);
        return;
    }
    if let Some(v) = rest.strip_prefix("hide:") {
        let off = v == "off";
        let next = HideAction::parse(Some(v));
        s.change_settings(|x| {
            let nav = &mut x.new_navigation;
            nav.row_actions = toggle_row_action(&nav.row_actions, RowAction::HideUntilReply, !off);
            if !off {
                nav.hide_action = next;
            }
        });
        return;
    }
    if let Some(action) = rest.strip_prefix("action:").and_then(RowAction::parse) {
        s.change_settings(|x| {
            let on = !x.new_navigation.row_actions.contains(&action);
            x.new_navigation.row_actions = toggle_row_action(&x.new_navigation.row_actions, action, on);
        });
        return;
    }
    match rest {
        "toggle:time" => s.change_settings(|x| x.new_navigation.show_time = !x.new_navigation.show_time),
        "toggle:project" => s.change_settings(|x| x.new_navigation.show_project = !x.new_navigation.show_project),
        "toggle:server" => s.change_settings(|x| x.new_navigation.show_server = !x.new_navigation.show_server),
        "toggle:count" => s.change_settings(|x| x.new_navigation.show_count = !x.new_navigation.show_count),
        _ => {}
    }
}

/// The List options menu with Recent's Open project rows, `targets` taking each one's project.
fn full_menu(s: &App, targets: &mut Vec<(ServerKey, String)>) -> Menu {
    let menu = build_menu(s);
    if !(s.settings.new_navigation.recent_list()
        && !s.settings.new_navigation.project_view()
        && s.settings.new_navigation.group_by == GroupBy::Project)
    {
        return menu;
    }
    let projects = closed_projects(s, targets);
    if projects.is_empty() { menu } else { menu.separator().submenu("navv:open", t!("command.project.open"), projects) }
}

/// Sliders icon button opening the List options menu (`NavigationViewMenu`), on the list's
/// Sessions header (`section_head::list_header`).
pub fn button(s: &App, p: &Pal) -> El {
    let open = s.popup.open_at(ANCHOR);
    el()
        .key(ANCHOR)
        .role("button")
        .label_static(t!("navigation.view.title"))
        .help(t!("navigation.view.title"))
        .expanded(open)
        .size(24.0, 24.0)
        .radius(4.0)
        .center()
        .focus_inset(p)
        .fill(if open { p.pressed } else { Color::TRANSPARENT })
        .hover(if open { p.pressed } else { p.hover })
        .press(p.pressed)
        .menu_button(ANCHOR, |s: &mut App, tx: &mut Tx| {
            let mut targets = Vec::new();
            full_menu(s, &mut targets);
            // Show on row and Actions are toggles: flipping one leaves the menu open.
            let rows = |s: &App| full_menu(s, &mut Vec::new());
            let toggle = |s: &mut App, id: &str, tx: &mut Tx| {
                tx.instant();
                handle_pick(s, id, tx);
            };
            popup::open_drawn_live(s, rows, ANCHOR.to_owned(), tx, toggle, move |s: &mut App, picked, tx| {
                if let Some(id) = picked {
                    tx.instant();
                    let picked = id.strip_prefix("navv:open:").and_then(|n| n.parse::<usize>().ok());
                    if let Some((server, project)) = picked.and_then(|i| targets.get(i)) {
                        reopen(s, server, project, tx);
                    } else {
                        handle_pick(s, id, tx);
                    }
                }
            });
        })
        // 15 pt: the sliders glyph then spans the same width as the rows' 14 pt activity ring.
        .child(icon(&ic::SLIDERS, 15.0).color(if open { p.icon } else { p.icon_muted }))
        .hover_alone()
}
