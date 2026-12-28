//! The approved matrix of #549: the cases of every built-in module.
//!
//! Each case is a row in a horizontal and a vertical bar. #566 composes the `default` cases and #551 checks the rows. Adding or dropping a
//! case needs the maintainer.

use crate::case::{Case, Host, Orientation};
use crate::signals::{desktop, media, metrics, nothing, notifications, power, tray};

/// Every case of the matrix, in the order of the approved table.
pub(crate) fn cases() -> Vec<Case> {
    [
        bar_item_cases(),
        status_cases(),
        calendar_cases(),
        metrics_panel_cases(),
        media_panel_cases(),
        popup_cases(),
        toast_cases(),
        indicator_cases(),
        list_cases(),
        composed_cases(),
    ]
    .concat()
}

/// Every case in both orientations.
pub(crate) fn rows() -> Vec<(Case, Orientation)> {
    cases()
        .into_iter()
        .flat_map(|case| Orientation::BOTH.map(|orientation| (case, orientation)))
        .collect()
}

const DRAWER: &str = r#"
[bar.drawer]
module = "quick_actions"
edge = "right"
size = "auto"
exclusive = false
visible = false
"#;

fn bar_item_cases() -> Vec<Case> {
    [
        workspace_cases(),
        clock_cases(),
        systray_cases(),
        metrics_cases(),
        mpris_cases(),
    ]
    .concat()
}

fn workspace_cases() -> Vec<Case> {
    let case = |name, feed| Case::new(("workspace", name), Host::Bar, feed);
    vec![
        // First, so that the golden of `.item.active:hover` is a workspace without focus.
        case("unfocused", desktop::unfocused),
        case("default", desktop::workspaces),
        case("no-data", nothing).empty(),
        case("long-text", desktop::long_names),
        case("special-open", desktop::special_open),
    ]
}

fn clock_cases() -> Vec<Case> {
    let case = |name| Case::new(("clock", name), Host::Bar, nothing);
    vec![
        case("default"),
        case("no-date").over(
            "[modules.clock]\nformat = \"%H:%M:%S\"\ndate_format = \"\"\nvertical_date_format = \"\"",
        ),
        case("long-text").over(
            r#"[modules.clock]
format = "%A, %d %B %Y, week %V, %H:%M:%S %Z"
vertical_format = "%H\n%M\n%S\n%d\n%b"
date_format = ""
vertical_date_format = """#,
        ),
        case("ligatures").over(
            r#"[modules.clock]
format = "%H:%M -> %d != %m"
vertical_format = "->\n!="
date_format = ""
vertical_date_format = """#,
        ),
    ]
}

fn systray_cases() -> Vec<Case> {
    const TITLES: &str = "[modules.systray]\nshow_titles = true";
    let case = |name, feed| Case::new(("systray", name), Host::Bar, feed);
    vec![
        case("default", tray::three_items),
        case("no-data", tray::no_items),
        case("titles", tray::three_items).over(TITLES),
        case("long-text", tray::long_titles).over(TITLES),
        case("titles-only", tray::three_items)
            .over("[modules.systray]\nshow_titles = true\nshow_icons = false"),
        case("over-limit", tray::eight_items).over("[modules.systray]\nmax_items = 6"),
    ]
}

fn metrics_cases() -> Vec<Case> {
    const EVERY: &str = "[modules.metrics]\nnetwork = true\ntemperature = true";
    let case = |name, feed| Case::new(("metrics", name), Host::Bar, feed);
    vec![
        case("default", metrics::usual_readings),
        case("no-data", nothing).empty(),
        case("levels", metrics::levels),
        case("temperature-warning", metrics::temperature_warning)
            .over("[modules.metrics]\ntemperature = true"),
        case("temperature-critical", metrics::temperature_critical)
            .over("[modules.metrics]\ntemperature = true"),
        case("text-readings", metrics::text_readings).over(EVERY),
        case("long-text", metrics::widest_without_sensor).over(EVERY),
        case("all-disabled", metrics::all_disabled).empty(),
    ]
}

fn mpris_cases() -> Vec<Case> {
    let case = |name, feed| Case::new(("mpris", name), Host::Bar, feed);
    vec![
        case("default", media::playing),
        case("no-data", media::no_players).empty(),
        case("long-text", media::long_text),
        case("paused", media::paused_untitled),
        case("two-players", media::two_players),
    ]
}

fn status_cases() -> Vec<Case> {
    [
        battery_cases(),
        brightness_cases(),
        volume_cases(),
        drawer_toggle_cases(),
    ]
    .concat()
}

fn battery_cases() -> Vec<Case> {
    let case = |name, feed| Case::new(("battery", name), Host::Bar, feed);
    vec![
        case("default", power::battery),
        case("no-data", nothing).empty(),
        case("low", power::battery_low),
        case("critical", power::battery_critical),
        case("charging", power::battery_charging),
        case("no-percentage", power::battery).over("[modules.battery]\nshow_percentage = false"),
    ]
}

fn brightness_cases() -> Vec<Case> {
    let case = |name, feed| Case::new(("brightness", name), Host::Bar, feed);
    vec![
        case("default", power::backlight),
        case("no-data", nothing).empty(),
        case("no-percentage", power::backlight)
            .over("[modules.brightness]\nshow_percentage = false"),
    ]
}

fn volume_cases() -> Vec<Case> {
    let case = |name, feed| Case::new(("volume", name), Host::Bar, feed);
    vec![
        case("default", power::volume),
        case("no-data", nothing).empty(),
        case("muted", power::muted),
        case("source", power::volume).over("[modules.volume]\ndevice = \"source\""),
        case("over-100", power::loud),
        case("no-percentage", power::volume).over("[modules.volume]\nshow_percentage = false"),
    ]
}

fn drawer_toggle_cases() -> Vec<Case> {
    const GLYPH: &str = concat!(
        "[bar.drawer]\nmodule = \"quick_actions\"\nedge = \"right\"\nsize = \"auto\"\n",
        "exclusive = false\nvisible = false\n",
        "[modules.drawer_toggle]\nicon = \"󰍜\"",
    );
    let case = |name, feed| Case::new(("drawer_toggle", name), Host::Bar, feed).over(DRAWER);
    vec![
        case("default", desktop::drawer_hidden),
        Case::new(("drawer_toggle", "no-data"), Host::Bar, nothing).empty(),
        case("pressed", desktop::drawer_shown),
        case("icon-option", desktop::drawer_hidden).over(GLYPH),
        case("icon-option-pressed", desktop::drawer_shown).over(GLYPH),
        case("long-text", desktop::drawer_hidden).over(concat!(
            "[bar.drawer]\nmodule = \"quick_actions\"\nedge = \"right\"\nsize = \"auto\"\n",
            "exclusive = false\nvisible = false\n",
            "[modules.drawer_toggle]\nicon = \"Quick actions\"",
        )),
    ]
}

fn calendar_cases() -> Vec<Case> {
    const WIDTH: u32 = 280;
    let case = |name| Case::new(("calendar", name), Host::Popup, nothing).in_width(WIDTH);
    vec![
        case("default"),
        case("other-month").calling(&["next_month"]),
        case("week-numbers")
            .over("[modules.calendar]\nweek_numbers = true\nfirst_day_of_week = \"monday\""),
        Case::new(("calendar", "full"), Host::Panel, nothing)
            .over("[modules.calendar]\nsize = \"full\""),
    ]
}

fn metrics_panel_cases() -> Vec<Case> {
    [metrics_popup_cases(), metrics_card_cases()].concat()
}

fn metrics_popup_cases() -> Vec<Case> {
    let case = |name, feed| Case::new(("metrics_popup", name), Host::Popup, feed);
    vec![
        case("default", metrics::popup),
        case("no-data", nothing),
        case("long-text", metrics::popup_long_text),
        case("many-cores", metrics::popup_many_cores),
        case("sampling", metrics::popup_sampling),
        case("by-memory", metrics::popup).calling(&["toggle_sort"]),
        case("minimal", metrics::popup_minimal),
        case("hot", metrics::popup_hot),
        case("busy-process", metrics::popup_busy_process),
    ]
}

fn metrics_card_cases() -> Vec<Case> {
    let case = |name, feed| Case::new(("metrics_card", name), Host::Panel, feed);
    vec![
        case("default", metrics::card),
        case("no-data", nothing).empty(),
        case("levels", metrics::card_levels),
        case("long-text", metrics::card_widest),
        case("all-disabled", metrics::all_disabled).empty(),
        case("disk-only", metrics::card_disk),
    ]
}

fn media_panel_cases() -> Vec<Case> {
    [mpris_popup_cases(), mpris_card_cases()].concat()
}

fn mpris_popup_cases() -> Vec<Case> {
    const PLAYER: &str = "[modules.mpris_popup]\nplayer = \"org.mpris.MediaPlayer2.tunes\"";
    let case = |name, feed| Case::new(("mpris_popup", name), Host::Popup, feed).over(PLAYER);
    vec![
        case("default", media::playing),
        case("no-data", media::no_players),
        case("no-cover", media::no_cover),
        case("long-text", media::long_track_over_an_hour),
        case("disabled", media::uncontrollable),
    ]
}

fn mpris_card_cases() -> Vec<Case> {
    let case = |name, feed| Case::new(("mpris_card", name), Host::Panel, feed);
    vec![
        case("default", media::playing),
        case("no-data", media::no_players).empty(),
        case("no-cover", media::no_cover),
        case("long-text", media::long_track_over_an_hour),
        case("no-seek", media::no_seek),
        case("two-players", media::two_players),
        case("disabled", media::alone_and_paused),
    ]
}

fn popup_cases() -> Vec<Case> {
    let case = |module, name, feed| {
        Case::new((module, name), Host::Popup, feed)
            .calling(&["toggle_popup"])
            .open_popup()
    };
    vec![
        case("battery", "popup", power::battery),
        case("battery", "popup-unknown", power::battery_unknown),
        case("battery", "popup-two-batteries", power::batteries),
        case(
            "battery",
            "popup-long-text",
            power::batteries_with_long_names,
        ),
        case("brightness", "popup", power::backlight),
        case("brightness", "popup-two-monitors", power::two_backlights),
        case("brightness", "popup-long-text", power::long_backlight_name),
    ]
}

fn toast_cases() -> Vec<Case> {
    const WIDTH: u32 = 360;
    let case =
        |name, feed| Case::new(("notification_toasts", name), Host::Panel, feed).in_width(WIDTH);
    vec![
        case("default", notifications::toasts),
        case("no-data", nothing).empty(),
        case("critical", notifications::critical),
        case("over-limit", notifications::burst),
        case("long-text", notifications::long_text),
        case("older", notifications::days_apart),
        case("actions", notifications::with_actions),
        case("pictures", notifications::with_pictures),
    ]
}

fn indicator_cases() -> Vec<Case> {
    let case = |name, feed| Case::new(("notifications", name), Host::Bar, feed);
    vec![
        case("default", notifications::unread),
        case("no-data", nothing).empty(),
        case("all-read", notifications::all_read),
        case("urgent", notifications::urgent),
        case("do-not-disturb", notifications::quiet),
    ]
}

fn list_cases() -> Vec<Case> {
    // The width inside the popup's frame and padding.
    const WIDTH: u32 = 332;
    const BY_AGE: &str = "[modules.notifications_list]\ntime_format = \"age\"";
    let case =
        |name, feed| Case::new(("notifications_list", name), Host::Panel, feed).in_width(WIDTH);
    vec![
        case("default", notifications::listed),
        case("no-data", nothing).empty(),
        case("empty", notifications::nothing_listed),
        case("do-not-disturb", notifications::listed_quietly),
        case("over-limit", notifications::burst),
        case("long-text", notifications::long_text),
        case("older", notifications::days_apart),
        case("by-age", notifications::days_apart).over(BY_AGE),
        case("actions", notifications::with_actions),
        case("pictures", notifications::with_pictures),
    ]
}

fn composed_cases() -> Vec<Case> {
    const EMPTY_SLOTS: &str = "[surface.main.options]\nleft = []\ncenter = []\nright = []";
    let bar = |name| Case::new(("bar", name), Host::Bar, nothing).tree_only();
    let panel = |name, feed| Case::new(("quick_actions", name), Host::Panel, feed).tree_only();
    vec![
        bar("default"),
        bar("no-data").over(EMPTY_SLOTS),
        panel("default", media::full_panel),
        panel("no-data", nothing),
        panel("empty-list", media::full_panel_nothing_listed),
        panel("muted", media::panel_muted),
        panel("some-sections", media::panel)
            .over("[modules.quick_actions]\nsections = [\"calendar\", \"volume\"]"),
    ]
}
