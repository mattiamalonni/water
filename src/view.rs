//! Text shared by the Mac and Windows settings windows, so the two cannot
//! drift apart: the streak line and the diagnostics block.

use crate::{APP, config::Config, history, i18n, store};

/// "7 day streak", or nothing while there is no streak.
pub fn streak_text() -> String {
    let Some(app) = APP.get() else {
        return String::new();
    };
    let goal = app.config.lock().unwrap().goal;
    let stored = store::global().lock().unwrap().load();
    let days = history::streak(&stored.drank, &stored.goals, goal, history::today());
    let s = i18n::t();
    match days {
        0 => String::new(),
        1 => i18n::subst(s.streak_one, "1"),
        n => i18n::subst(s.streak_many, &n.to_string()),
    }
}

/// The block copied from the About page for bug reports. `os` names the
/// platform; `device` adds platform lines before the config section and
/// `extra` platform lines after it.
pub fn diagnostics_text(
    os: String,
    device: Vec<String>,
    extra: impl FnOnce(&Config) -> Vec<String>,
) -> String {
    let cfg = APP.get().map(|a| a.config.lock().unwrap().clone());
    let mut lines = vec![
        format!("Water {}", env!("CARGO_PKG_VERSION")),
        os,
        format!(
            "language: {} (UI {})",
            cfg.as_ref().map_or("?", |c| c.language.as_str()),
            i18n::choice()
        ),
    ];
    lines.extend(device);
    lines.push(format!(
        "login item: {}",
        crate::autostart::is_autostart_installed()
    ));
    if let Some(c) = cfg {
        lines.push(format!(
            "interval: {} min, goal: {}",
            c.interval_secs / 60,
            c.goal
        ));
        lines.push(format!(
            "quiet slots: {}, skip away: {}, stop at goal: {}",
            c.quiet_hours.len(),
            c.skip_when_away,
            c.stop_at_goal
        ));
        lines.push(format!("weekly summary: {}", c.weekly_summary));
        lines.extend(extra(&c));
        lines.push(format!(
            "days with data: {}",
            store::global().lock().unwrap().day_count()
        ));
        lines.push(format!("storage problems: {}", crate::storage_degraded()));
    }
    lines.join("\n")
}
