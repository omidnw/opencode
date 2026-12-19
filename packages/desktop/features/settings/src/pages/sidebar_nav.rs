//! Settings > Preferences > Navigation: Tabs or Sidebar; the sidebar's own List options menu holds
//! the rest, its Sort included (`packages/app/src/shell/navigation/settings-page.tsx`,
//! `opencode#67793`, `opencode#67795`).

use opencode_i18n::{key, t};
use opencode_ui::palette::Pal;
use opencode_ui::popup::PopupHost;
use rune::{El, Tx};

use crate::host::SettingsHost;
use crate::mode_card::{Sketch, card, group};
use crate::new_navigation::{NavMode, SidebarSort};
use crate::preferences::{PreferenceKey, PreferencePage, PreferenceRow};
use crate::{Settings, change_settings, setting_at};

fn pick_mode(host: &mut dyn SettingsHost, mode: NavMode, tx: &mut Tx) {
    change_settings(host, |x| x.new_navigation.mode = mode);
    host.sync_tab_layout(tx);
}

fn project_view_active(st: &Settings, _: &dyn SettingsHost) -> bool {
    st.new_navigation.project_view()
}

fn sidebar_recent_active(st: &Settings, _: &dyn SettingsHost) -> bool {
    st.new_navigation.recent_list()
}

/// Project View switches shown in Settings › Preferences › Navigation while Project View is active.
pub(crate) const PREFERENCES: &[PreferenceRow] = &[
    PreferenceRow::switch(
        PreferencePage::General,
        PreferenceKey::new("settings-project-lift-active", "project-lift-active-switch"),
        key!("rune.navigation.project.liftActive"),
        key!("rune.navigation.project.liftActiveDescription"),
        |st| st.new_navigation.project_options.lift_active,
        |st, on| st.new_navigation.project_options.lift_active = on,
    )
    .keywords("sort recent running lift active notification projects sessions")
    .visible(project_view_active),
    PreferenceRow::switch(
        PreferencePage::General,
        PreferenceKey::new("settings-project-drop-indicator", "project-drop-indicator-switch"),
        key!("rune.navigation.project.showDropIndicator"),
        key!("rune.navigation.project.showDropIndicatorDescription"),
        |st| st.new_navigation.project_options.show_drop_indicator,
        |st, on| st.new_navigation.project_options.show_drop_indicator = on,
    )
    .keywords("drag drop reorder indicator line project view pinned sessions projects")
    .visible(project_view_active),
    PreferenceRow::switch(
        PreferencePage::General,
        PreferenceKey::new("settings-project-pinned-strip", "project-pinned-strip-switch"),
        key!("rune.navigation.project.showPinnedUnderAutomations"),
        key!("rune.navigation.project.showPinnedUnderAutomationsDescription"),
        |st| st.new_navigation.project_options.show_pinned_under_automations,
        |st, on| st.new_navigation.project_options.show_pinned_under_automations = on,
    )
    .keywords("automations pinned sessions strip hide show project view sidebar")
    .visible(sidebar_recent_active),
];

/// Navigation rows at the top of Settings > Preferences.
pub(crate) fn rows<H: SettingsHost + PopupHost + 'static>(s: &H, p: &Pal) -> Vec<(&'static str, El)> {
    let nav = &s.settings().new_navigation;
    let cards = NavMode::ALL.into_iter().fold(
        group("new-navigation-mode", t!("navigation.setting.mode.title")),
        |r, mode| {
            let (key, sketch) = match mode {
                NavMode::Tabs => ("new-nav-mode-tabs", Sketch::Top),
                NavMode::Sessions if nav.sidebar_sort == SidebarSort::Manual => ("new-nav-mode-sessions", Sketch::Side),
                NavMode::Sessions => ("new-nav-mode-sessions", Sketch::List),
            };
            r.child(
                card(p, key, mode.label(), sketch, mode == nav.mode)
                    .on_press(move |s: &mut H, tx: &mut Tx| pick_mode(s, mode, tx)),
            )
        },
    );
    let mut rows = vec![(
        "settings-navigation-mode",
        setting_at(
            p,
            "settings-navigation-mode",
            t!("navigation.setting.mode.title"),
            t!("navigation.setting.mode.description"),
            cards,
            false,
        ),
    )];
    crate::preferences::push_rows(s, p, PREFERENCES, &mut rows);
    rows
}
