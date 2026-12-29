//! A bar painted into one buffer, on the sandbox's sway: the pointer reaches the module under it
//! with no subsurface of its own, a module's repaint damages only its rectangle, an `auto` bar
//! follows its content, a fade is one group, and a reload changes how the bar paints.

use super::{OUTPUT_HEIGHT, OUTPUT_WIDTH, file_exists};
use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::input::Devices;
use crate::support::{Context, Failure, Outcome, ensure, within, within_for};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::time::Duration;

const GREEN: Rgb = [0, 255, 0];
const BLUE: Rgb = [0, 0, 255];
const YELLOW: Rgb = [255, 255, 0];
const CYAN: Rgb = [0, 255, 255];
const BLACK: Rgb = [0, 0, 0];

/// A point inside the embedded module, one on the root beside it and one on the desktop below.
const INNER: (usize, usize) = (100, 20);
const ROOT: (usize, usize) = (700, 20);
const DESKTOP: (usize, usize) = (100, 400);

const ROOT_CSS: &str = ".root { width: 100%; height: 100%; background-color: #0000ff; }\n";
const AUTO_CSS: &str = ".root { width: 100%; background-color: #0000ff; }\n";
const FIXED: &str = "[bar.main]\nmodule = \"probe\"\nsize = 40\n";
const FIXED_SUBSURFACE: &str =
    "[bar.main]\nmodule = \"probe\"\nsize = 40\npaint = \"subsurface\"\n";
const AUTO: &str = "[bar.main]\nmodule = \"probe\"\nsize = \"auto\"\n";
const AUTO_SUBSURFACE: &str =
    "[bar.main]\nmodule = \"probe\"\nsize = \"auto\"\npaint = \"subsurface\"\n";
const FADE: &str =
    "[bar.main.animation]\nkind = \"fade\"\neasing = \"linear\"\nduration_ms = 5000\n";

/// How long a fade case waits for a screenshot taken half way through the fade.
const MID_FADE: Duration = Duration::from_secs(10);

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(composite::routes_the_pointer_and_damages_only_the_module),
        case!(composite::follows_its_content_when_auto),
        case!(composite::follows_its_content_when_auto_with_subsurfaces),
        case!(composite::fades_as_one_group),
        case!(composite::fades_surface_by_surface_with_subsurfaces),
        case!(composite::converts_to_subsurfaces_on_a_reload),
        case!(composite::converts_to_composite_on_a_reload),
    ]
}

async fn pixel(point: (usize, usize)) -> Outcome<Rgb> {
    Screenshot::take()
        .await?
        .pixel(point.0, point.1)
        .context("the screenshot is smaller than the probe")
}

/// Waits until `point` is `colour`, failing with what it was instead.
async fn until(what: &str, point: (usize, usize), colour: Rgb) -> Outcome {
    let seen = within(what, wait_for_colour(point, colour)).await;
    match seen {
        Ok(result) => result,
        Err(_) => Err(Failure::new(format!(
            "{what}: {point:?} is {:?}, not {colour:?}",
            pixel(point).await?
        ))),
    }
}

async fn wait_for_colour(point: (usize, usize), colour: Rgb) -> Outcome {
    while pixel(point).await? != colour {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}

/// Starts the app on `toml` and waits until the module and the root are painted.
async fn start(
    toml: &str,
    css: &str,
    envs: &[(&str, &str)],
) -> Outcome<(Devices, ConfigDir, RunningApp)> {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    // An earlier case may have left the pointer where the module is about to be painted.
    devices.move_pointer(640, 400)?;
    let config = ConfigDir::create_painted(toml, css)?;
    let app = RunningApp::start_with(&config, envs)?;
    // A bar with an animation makes it on its first map too, which `FADE` makes 5 s long.
    let mapped = wait_for_colour(INNER, GREEN);
    within_for(MID_FADE, "the embedded module to be painted", mapped).await??;
    until("the root to be painted", ROOT, BLUE).await?;
    Ok((devices, config, app))
}

/// The `x, y, w, h` of the last `wl_surface.damage_buffer` the app logged, with `WAYLAND_DEBUG`.
fn last_damage(app: &RunningApp) -> Option<String> {
    app.logged()
        .lines()
        .rev()
        .find_map(|line| line.split("damage_buffer(").nth(1).map(str::to_string))
        .map(|rest| rest.trim_end_matches(')').to_string())
}

/// Hover, leave, click and scroll reach the module under the pointer, which has no surface of its
/// own, and a hover that repaints the module damages only its own rectangle of the bar.
async fn routes_the_pointer_and_damages_only_the_module() -> Outcome {
    let (mut devices, config, app) = start(FIXED, ROOT_CSS, &[("WAYLAND_DEBUG", "1")]).await?;
    hover_and_leave_twice(&mut devices).await?;
    ensure_only_the_module_was_damaged(&app)?;
    clicks_reach_what_is_under_the_pointer(&mut devices, &config).await?;
    devices.scroll()?;
    until("the scrolled module to turn cyan", INNER, CYAN).await?;
    until("the root to stay blue", ROOT, BLUE).await?;
    app.stop_cleanly().await
}

/// Hovers the module and leaves it, twice: the first repaints after a resize still copy the whole
/// bar into the other slot.
async fn hover_and_leave_twice(devices: &mut Devices) -> Outcome {
    for _ in 0..2 {
        devices.move_pointer(700, 20)?;
        until("the module to be green", INNER, GREEN).await?;
        devices.move_pointer(100, 20)?;
        until("the hovered module to turn yellow", INNER, YELLOW).await?;
    }
    Ok(())
}

/// Fails unless the last damage of the app is the module's 200 by 40, and no subsurface was made.
fn ensure_only_the_module_was_damaged(app: &RunningApp) -> Outcome {
    let damage = last_damage(app).unwrap_or_default();
    ensure(
        || damage == "0, 0, 200, 40",
        || format!("a hover on the module damaged {damage}, not its 200 by 40"),
    )?;
    ensure(
        || !app.logged().contains("get_subsurface"),
        || "the composite bar made a subsurface".to_string(),
    )
}

/// A click on the root runs the root's action alone, and one on the module the module's.
async fn clicks_reach_what_is_under_the_pointer(
    devices: &mut Devices,
    config: &ConfigDir,
) -> Outcome {
    devices.move_pointer(700, 20)?;
    until("the module to leave its hover", INNER, GREEN).await?;
    devices.click()?;
    within(
        "the root's click action to run",
        file_exists(&config.marker()),
    )
    .await?;
    let inner = config.inner_marker();
    ensure(
        || !inner.exists(),
        || "a click on the root reached the module".to_string(),
    )?;
    devices.move_pointer(100, 20)?;
    devices.click()?;
    within("the module's click action to run", file_exists(&inner)).await
}

/// An `auto` bar grows and shrinks with its module, and the module the pointer stays over after
/// the bar grew under it is still hover-coloured.
async fn follows_its_content_when_auto() -> Outcome {
    grows_and_shrinks_with_its_module(AUTO).await
}

/// [`follows_its_content_when_auto`] with a subsurface for the module.
async fn follows_its_content_when_auto_with_subsurfaces() -> Outcome {
    grows_and_shrinks_with_its_module(AUTO_SUBSURFACE).await
}

async fn grows_and_shrinks_with_its_module(toml: &str) -> Outcome {
    let (mut devices, _config, app) = start(toml, AUTO_CSS, &[]).await?;
    until("the bar to start 40 tall", (100, 60), BLACK).await?;
    hover_the_module(&mut devices).await?;
    grows_under_the_pointer(&mut devices).await?;
    shrinks_under_the_pointer(&mut devices).await?;
    app.stop_cleanly().await
}

/// A click that makes the module taller makes the bar grow, the module still hovered.
async fn grows_under_the_pointer(devices: &mut Devices) -> Outcome {
    devices.click()?;
    let below = (100, 60);
    until(
        "the bar to grow with its module, still hovered",
        below,
        YELLOW,
    )
    .await?;
    until("the root to grow with it", (700, 60), BLUE).await?;
    until("the module to stay hovered", INNER, YELLOW).await
}

/// A second click makes the module short again and the bar shrinks, the module still hovered.
async fn shrinks_under_the_pointer(devices: &mut Devices) -> Outcome {
    devices.click()?;
    until("the bar to shrink again", (100, 60), BLACK).await?;
    until("the module to stay hovered", INNER, YELLOW).await
}

/// Puts the pointer on the module and waits until it is hover-coloured.
async fn hover_the_module(devices: &mut Devices) -> Outcome {
    devices.move_pointer(700, 20)?;
    devices.move_pointer(100, 20)?;
    // A module on a subsurface of its own learns where the pointer is from a motion after the
    // enter, which the device of the sandbox does not send by itself.
    devices.move_pointer(101, 20)?;
    until("the module to be hovered", INNER, YELLOW).await
}

/// The module's pixel and the root's of the first screenshot whose root blue is strictly between
/// `low` and `high`.
async fn until_mid_fade((low, high): (u8, u8)) -> Outcome<(Rgb, Rgb)> {
    loop {
        let shot = Screenshot::take().await?;
        let module = shot.pixel(INNER.0, INNER.1).context("a short screenshot")?;
        let root = shot.pixel(ROOT.0, ROOT.1).context("a short screenshot")?;
        if (low.saturating_add(1)..high).contains(&root[2]) {
            return Ok((module, root));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Hides the bar of `toml`, which fades for 5 s, and takes screenshots until the root's blue is
/// strictly between `low` and `high`: the module's and the root's pixels of that one screenshot.
async fn caught_mid_fade(toml: &str, (low, high): (u8, u8)) -> Outcome<(Rgb, Rgb)> {
    let (_devices, _config, app) = start(&format!("{toml}\n{FADE}"), ROOT_CSS, &[]).await?;
    let desktop = pixel(DESKTOP).await?;
    ensure(
        || desktop == BLACK,
        || format!("the desktop is {desktop:?}, not black: the fade cannot be told from it"),
    )?;
    let status = app.command(&["bar", "hide"]).await?;
    ensure(
        || status.success(),
        || format!("bar hide ended with {status}"),
    )?;
    let waiting = until_mid_fade((low, high));
    let caught = within_for(MID_FADE, "a screenshot half way through the fade", waiting)
        .await
        .map_err(|_| Failure::new("never caught a frame half way through the fade: the screenshots stayed outside the window, or the fade is over before the first one"))??;
    app.stop_cleanly().await?;
    Ok(caught)
}

/// One buffer: half way through a fade the module is as dim as the root, with none of the
/// root's blue showing through its opaque green.
async fn fades_as_one_group() -> Outcome {
    let (module, root) = caught_mid_fade(FIXED, (40, 215)).await?;
    ensure(
        || module[2] <= 2,
        || format!("the root shows through the module: {module:?}, root {root:?}"),
    )?;
    ensure(
        || module[1].abs_diff(root[2]) <= 2,
        || format!("the module is {module:?}, not as dim as the root {root:?}"),
    )
}

/// Today's subsurfaces, for contrast: each surface fades on its own, so the root shows through
/// the module.
async fn fades_surface_by_surface_with_subsurfaces() -> Outcome {
    let (module, root) = caught_mid_fade(FIXED_SUBSURFACE, (64, 191)).await?;
    ensure(
        || module[2] > 10,
        || format!("no bleed: the module is {module:?}, the root {root:?}"),
    )
}

/// Reloads `from` as `target` and checks that the bar looks the same and still takes a click on
/// its module, once `converted` says the app has changed how it paints.
async fn reloads_as(from: &str, target: &str, converted: fn(&str) -> bool) -> Outcome {
    let (mut devices, config, app) = start(from, ROOT_CSS, &[("WAYLAND_DEBUG", "1")]).await?;
    let before = (pixel(INNER).await?, pixel(ROOT).await?);
    config.rewrite(target)?;
    let log = || app.logged();
    within(
        "the app to change how it paints",
        until_logged(log, converted),
    )
    .await?;
    looks_and_clicks_as_before(&mut devices, &config, before).await?;
    app.stop_cleanly().await
}

/// The module and the root have the colours of `before`, and a click on the module runs its action.
async fn looks_and_clicks_as_before(
    devices: &mut Devices,
    config: &ConfigDir,
    (inner, root): (Rgb, Rgb),
) -> Outcome {
    until("the module to look the same", INNER, inner).await?;
    until("the root to look the same", ROOT, root).await?;
    devices.move_pointer(100, 20)?;
    devices.click()?;
    let marker = config.inner_marker();
    within("the module's click action to run", file_exists(&marker)).await
}

/// Waits until `seen` holds for the log `log` returns.
async fn until_logged(log: impl Fn() -> String, seen: fn(&str) -> bool) {
    while !seen(&log()) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A reload that sets `paint = "subsurface"` gives the module a subsurface.
async fn converts_to_subsurfaces_on_a_reload() -> Outcome {
    reloads_as(FIXED, FIXED_SUBSURFACE, |log| {
        log.contains("get_subsurface")
    })
    .await
}

/// A reload that drops `paint = "subsurface"` takes the subsurface away.
async fn converts_to_composite_on_a_reload() -> Outcome {
    reloads_as(FIXED_SUBSURFACE, FIXED, |log| {
        log.lines()
            .any(|line| line.contains("wl_subsurface@") && line.contains("destroy"))
    })
    .await
}
