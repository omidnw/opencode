//! Navigation settings (Tabs or the Sidebar list)
//! (`packages/app/src/shell/navigation/{contract,seed}.ts`, `settings/model.tsx`, `opencode#67793`).

use serde_json::{Value, json};

use crate::prefs::named_enum;
use crate::row_layout::RowLayout;

named_enum! {
    NavMode {
        Tabs => "tabs", "navigation.setting.mode.tabs",
        Sessions => "sessions", "rune.navigation.mode.sidebar",
    } default Tabs
}

named_enum! {
    /// What the Sidebar's Recent/Running list shows: the flat session list, or projects with their sessions.
    SidebarView {
        List => "list", "rune.navigation.view.list",
        Projects => "projects", "rune.navigation.view.projects",
    } default List
}

/// Sidebar's Recent/Running/Project View display options; other Sidebar layouts ignore them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectViewOptions {
    pub pinned_projects_section: bool,
    pub pinned_sessions_section: bool,
    /// Root sessions shown per project; `0` shows all.
    pub sessions_per_project: usize,
    /// `None` shows every server; `Some(key)` limits Project View to one server.
    pub server_filter: Option<String>,
    /// Show the blue drop-insertion line while dragging projects or pinned sessions.
    pub show_drop_indicator: bool,
    /// Show pinned sessions in the sidebar strip below Automations in Sidebar Recent/Running.
    pub show_pinned_under_automations: bool,
    /// Temporarily lift projects/sessions with attention or running status in Recent/Running sort.
    pub lift_active: bool,
}

impl Default for ProjectViewOptions {
    fn default() -> Self {
        Self {
            pinned_projects_section: false,
            pinned_sessions_section: false,
            sessions_per_project: 5,
            server_filter: None,
            show_drop_indicator: true,
            show_pinned_under_automations: true,
            lift_active: true,
        }
    }
}

impl ProjectViewOptions {
    fn to_json(&self) -> Value {
        json!({
            "pinnedProjectsSection": self.pinned_projects_section,
            "pinnedSessionsSection": self.pinned_sessions_section,
            "sessionsPerProject": self.sessions_per_project,
            "serverFilter": self.server_filter,
            "showDropIndicator": self.show_drop_indicator,
            "showPinnedUnderAutomations": self.show_pinned_under_automations,
            "liftActive": self.lift_active,
        })
    }

    fn from_json(v: &Value) -> Self {
        let d = Self::default();
        if !v.is_object() {
            return d;
        }
        let sessions = v["sessionsPerProject"].as_u64().map(|n| n.min(999) as usize).unwrap_or(d.sessions_per_project);
        let server_filter = v["serverFilter"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
        Self {
            pinned_projects_section: v["pinnedProjectsSection"].as_bool().unwrap_or(false),
            pinned_sessions_section: v["pinnedSessionsSection"].as_bool().unwrap_or(false),
            sessions_per_project: sessions,
            server_filter,
            show_drop_indicator: v["showDropIndicator"].as_bool().unwrap_or(d.show_drop_indicator),
            show_pinned_under_automations: v["showPinnedUnderAutomations"].as_bool().unwrap_or(d.show_pinned_under_automations),
            lift_active: v["liftActive"].as_bool().unwrap_or(d.lift_active),
        }
    }
}

named_enum! {
    /// How the Sidebar orders its sessions: Recent lists every session, newest first; Manual lists
    /// the open tabs in the order a person drags them into; Running lifts running work first.
    SidebarSort {
        Recent => "recent", "rune.navigation.sort.recent",
        Manual => "manual", "rune.navigation.sort.manual",
        Running => "running", "rune.navigation.sort.running",
    } default Recent
}

named_enum! {
    /// Persisted `groupBy`; legacy `"manual"` maps to `None` (`settings/model.tsx:416`).
    GroupBy {
        None => "none", "navigation.setting.groupBy.none",
        Status => "status", "navigation.setting.groupBy.status",
        Project => "project", "navigation.setting.groupBy.project",
        Server => "server", "navigation.setting.groupBy.server",
        Date => "date", "navigation.setting.groupBy.date",
    } default None
}

impl GroupBy {
    /// The Group by choices the sidebar offers: status, project, or no grouping.
    pub fn for_servers(_servers: usize) -> Vec<Self> {
        vec![Self::None, Self::Status, Self::Project]
    }

    /// Grouping the list uses: Status and Project group; any other saved choice reads as None.
    pub fn effective(self, _servers: usize) -> Self {
        match self {
            Self::Status | Self::Project => self,
            Self::None | Self::Server | Self::Date => Self::None,
        }
    }
}

named_enum! {
    /// How the Sidebar sorted by Manual groups the open tabs no section holds.
    ManualGroupBy {
        None => "none", "rune.navigation.manualGroupBy.none",
        Project => "project", "navigation.setting.groupBy.project",
    } default None
}

named_enum! {
    RowDetails {
        Compact => "compact", "navigation.setting.rowDetails.compact",
        Detailed => "detailed", "navigation.setting.rowDetails.detailed",
        Custom => "custom", "navigation.setting.rowDetails.custom",
    } default Compact
}

named_enum! {
    RowAction {
        Pin => "pin", "navigation.rowAction.pin",
        MarkRead => "markRead", "navigation.rowAction.markRead",
        HideUntilReply => "hideUntilReply", "rune.navigation.rowAction.hide",
    } optional
}

named_enum! {
    /// What the Hide quick action does: ask each time, or always the one picked (`hide:<name>`).
    HideAction {
        Ask => "ask", "rune.navigation.hide.ask",
        Hour => "1h", "rune.navigation.hide.1h",
        FourHours => "4h", "rune.navigation.hide.4h",
        Day => "1d", "rune.navigation.hide.1d",
        Week => "1w", "rune.navigation.hide.1w",
        Reply => "reply", "rune.navigation.hide.reply",
        Forever => "forever", "rune.navigation.hide.forever",
    } default Ask
}

/// A saved row action: Archive, since replaced by Hide, becomes Hide.
fn saved_row_action(name: &str) -> Option<RowAction> {
    if name == "archive" { Some(RowAction::HideUntilReply) } else { RowAction::parse(name) }
}

/// Normalizes row actions to canonical `ROW_ACTIONS` order, deduplicated (`settings/model.tsx:420`).
pub fn normalize_row_actions(actions: &[RowAction]) -> Vec<RowAction> {
    RowAction::ALL.into_iter().filter(|a| actions.contains(a)).collect()
}

/// Toggles `action` in `list`, preserving canonical `ROW_ACTIONS` order (`row-actions.tsx:8-14`).
pub fn toggle_row_action(list: &[RowAction], action: RowAction, on: bool) -> Vec<RowAction> {
    if list.contains(&action) == on {
        return list.to_vec();
    }
    if !on {
        return list.iter().copied().filter(|&a| a != action).collect();
    }
    RowAction::ALL.into_iter().filter(|&a| a == action || list.contains(&a)).collect()
}

/// Persisted under `settings.v3` -> `navigation` (`NavigationSettings`, `model.ts:81-109`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationSettings {
    pub mode: NavMode,
    /// Only read in Sidebar mode; Tabs are always at the top.
    pub sidebar_sort: SidebarSort,
    pub group_by: GroupBy,
    pub manual_group_by: ManualGroupBy,
    pub row_details: RowDetails,
    pub row_layout: Option<RowLayout>,
    /// Each row's second line names its project.
    pub show_project: bool,
    /// Each row's second line names its server, once more than one is connected.
    pub show_server: bool,
    /// Each row's first line shows how long ago the session last changed.
    pub show_time: bool,
    /// A folded section's or group's header counts the sessions in it.
    pub show_count: bool,
    pub row_actions: Vec<RowAction>,
    pub hide_action: HideAction,
    /// Always off: the menu doesn't offer subagents, so a saved value is ignored.
    pub subagents: bool,
    /// Archived sessions and the running shelf are always off: the menu doesn't offer them.
    pub archived: bool,
    pub running_at_bottom: bool,
    /// The Sidebar's Recent list view: flat sessions or projects with their sessions.
    pub sidebar_view: SidebarView,
    /// Project View's pinned-section, session-limit and server-filter options.
    pub project_options: ProjectViewOptions,
}

/// Desktop defaults to Tabs, matching `TabLayout::Horizontal`; the Sidebar defaults to Recent.
impl Default for NavigationSettings {
    fn default() -> Self {
        Self {
            mode: NavMode::Tabs,
            sidebar_sort: SidebarSort::Recent,
            group_by: GroupBy::None,
            manual_group_by: ManualGroupBy::None,
            row_details: RowDetails::Compact,
            row_layout: None,
            show_project: false,
            show_server: false,
            show_time: false,
            show_count: true,
            row_actions: Vec::new(),
            hide_action: HideAction::Ask,
            subagents: false,
            archived: false,
            running_at_bottom: false,
            sidebar_view: SidebarView::List,
            project_options: ProjectViewOptions::default(),
        }
    }
}

impl NavigationSettings {
    /// The Sidebar ordered as a session list: Recent or Running, with the List options.
    pub fn recent_list(&self) -> bool {
        self.mode == NavMode::Sessions && self.sidebar_sort != SidebarSort::Manual
    }

    /// The Sidebar sorted by Manual: the open tabs down the side, in their sections.
    pub fn manual_list(&self) -> bool {
        self.mode == NavMode::Sessions && self.sidebar_sort == SidebarSort::Manual
    }

    /// Project View is an opt-in view of the Sidebar's flat Recent list.
    pub fn project_view(&self) -> bool {
        self.recent_list() && self.sidebar_view == SidebarView::Projects
    }

    /// Whether `server` passes Project View's optional per-server filter.
    pub fn project_server_allowed(&self, server: &str) -> bool {
        self.project_options.server_filter.as_deref().is_none_or(|only| only == server)
    }

    /// Running sessions move to the tray pinned to the bottom of the sidebar. Off: under Group by
    /// Status, Running is an ordinary section between Unread and Recent.
    pub fn running_tray(&self) -> bool {
        self.running_at_bottom
    }

    /// Time needs the multi-line layout; Project and Server alone fit the compact row's second
    /// line. Title and time read first, then project, then server.
    pub fn shown_layout(&self) -> Option<RowLayout> {
        use crate::row_layout::RowItem;
        if !self.show_time {
            return None;
        }
        let on = |item| match item {
            RowItem::Time => self.show_time,
            RowItem::ProjectName => self.show_project,
            RowItem::Server => self.show_server,
            _ => false,
        };
        let pick = |items: &[RowItem]| items.iter().copied().filter(|&i| on(i)).collect::<Vec<_>>();
        Some(RowLayout {
            line1: std::iter::once(RowItem::Title).chain(pick(&[RowItem::Time])).collect(),
            line2: pick(&[RowItem::ProjectName]),
            line3: pick(&[RowItem::Server]),
            hidden: RowItem::ALL.into_iter().filter(|&i| i != RowItem::Title && !on(i)).collect(),
            ..RowLayout::default_custom()
        })
    }

    #[allow(dead_code)]
    fn legacy_layout(&self) -> Option<RowLayout> {
        match self.row_details {
            RowDetails::Compact => None,
            RowDetails::Detailed => Some(RowLayout::default()),
            RowDetails::Custom => Some(self.row_layout.clone().unwrap_or_else(RowLayout::default_custom)),
        }
    }

    pub fn to_json(&self) -> Value {
        let actions: Vec<&str> = normalize_row_actions(&self.row_actions).into_iter().map(RowAction::name).collect();
        let mut obj = json!({
            "mode": self.mode.name(),
            "sidebarSort": self.sidebar_sort.name(),
            "groupBy": self.group_by.name(),
            "manualGroupBy": self.manual_group_by.name(),
            "rowDetails": self.row_details.name(),
            "showProject": self.show_project,
            "showServer": self.show_server,
            "showTime": self.show_time,
            "showCount": self.show_count,
            "rowActions": actions,
            "hideAction": self.hide_action.name(),
            "subagents": self.subagents,
            "sidebarView": self.sidebar_view.name(),
            "projectView": self.project_options.to_json(),
        });
        if let Some(layout) = &self.row_layout {
            obj["rowLayout"] = layout.to_json();
        }
        obj
    }

    pub fn from_json(v: &Value) -> Self {
        let d = Self::default();
        // Pre-#71934 builds persisted `enabled: false` alongside opt-in defaults
        // (`mode: "sessions"`, `tabPosition: "side"`); treat those as unopted-in defaults.
        if !v.is_object() || v["enabled"].as_bool() == Some(false) {
            return d;
        }
        let actions = v["rowActions"]
            .as_array()
            .map(|a| normalize_row_actions(&a.iter().filter_map(|x| saved_row_action(x.as_str()?)).collect::<Vec<_>>()))
            .unwrap_or(d.row_actions);
        // Side tabs were Tabs at the side; they're now the Sidebar sorted by Manual.
        let side_tabs = v["mode"].as_str() == Some("tabs") && v["tabPosition"].as_str() == Some("side");
        // Builds before the Sidebar view option persisted `projectView` as a mode; treat it as
        // the Sidebar's Recent list with Project View selected.
        let legacy_project_view = v["mode"].as_str() == Some("projectView");
        Self {
            mode: if side_tabs || legacy_project_view { NavMode::Sessions } else { NavMode::parse(v["mode"].as_str()) },
            sidebar_sort: if side_tabs {
                SidebarSort::Manual
            } else if legacy_project_view {
                SidebarSort::Recent
            } else {
                SidebarSort::parse(v["sidebarSort"].as_str())
            },
            sidebar_view: if legacy_project_view {
                SidebarView::Projects
            } else {
                SidebarView::parse(v["sidebarView"].as_str())
            },
            project_options: ProjectViewOptions::from_json(&v["projectView"]),
            group_by: GroupBy::parse(v["groupBy"].as_str()),
            manual_group_by: ManualGroupBy::parse(v["manualGroupBy"].as_str()),
            row_details: RowDetails::parse(v["rowDetails"].as_str()),
            show_project: v["showProject"].as_bool().unwrap_or(d.show_project),
            show_server: v["showServer"].as_bool().unwrap_or(d.show_server),
            show_time: v["showTime"].as_bool().unwrap_or(d.show_time),
            show_count: v["showCount"].as_bool().unwrap_or(d.show_count),
            row_layout: RowLayout::from_json(&v["rowLayout"]),
            row_actions: actions,
            hide_action: HideAction::parse(v["hideAction"].as_str()),
            subagents: false,
            archived: false,
            running_at_bottom: false,
        }
    }
}
