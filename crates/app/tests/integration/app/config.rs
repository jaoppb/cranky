//! The configuration directory a full app runs on: a `config.toml` whose root module is a script
//! of this directory, which paints one colour over the whole bar and runs a command when clicked.

use crate::support::{Context, Outcome};
use crate::wayland::sway::Rgb;
use std::path::{Path, PathBuf};

/// Name of the root module, its script and its style sheet.
pub(crate) const PROBE: &str = "probe";

/// The probe's script. `{marker}` is replaced by the file its click action creates.
const SCRIPT: &str = r#"function init() end
function metadata() return { subscriptions = {}, styles = { "probe" } } end
function refresh() end
function render(monitor)
	return ui.flex({ class = "root", on_click = ui.action.exec("touch {marker}"), children = {} })
end
"#;

/// The script of the top bar of `create_with_drawer`: a click and a scroll each create a marker.
const SCROLL_SCRIPT: &str = r#"function init() end
function scrolled(ctx) sys.exec("touch {scrolled}") end
function metadata() return { subscriptions = {}, styles = { "probe" } } end
function refresh() end
function render(monitor)
	return ui.flex({ class = "root", children = { ui.flex({ class = "item", on_click = ui.action.exec("touch {marker}"), on_scroll = ui.action.call("scrolled"), children = {} }) } })
end
"#;

/// The script of the drawer of `create_with_drawer`: a plain panel.
const PANEL_SCRIPT: &str = r#"function init() end
function metadata() return { subscriptions = {}, styles = { "panel" } } end
function refresh() end
function render(monitor)
	return ui.flex({ class = "root", children = {} })
end
"#;

/// The colour of the top bar of `create_with_drawer` while the pointer is over it.
pub(crate) const HOVER: Rgb = [0x00, 0xff, 0x00];

/// What the frozen probe logs from `render` before it stops answering.
pub(crate) const FROZEN_MARKER: &str = "the probe is about to freeze";

/// The script of a bar whose `render` never returns: scripts have no instruction limit and run
/// on the thread of the bar, so it stands for a module stuck in a loop.
const FROZEN_SCRIPT: &str = r#"function init() end
function metadata() return { subscriptions = {}, styles = { "probe" } } end
function refresh() end
function render(monitor)
	sys.log.info("the probe is about to freeze")
	while true do end
end
"#;

/// The script of a bar that hosts the built-in clock, whose click opens its calendar popup.
const CLOCK_SCRIPT: &str = r#"function init() end
function metadata() return { subscriptions = {}, styles = { "probe" } } end
function refresh() end
function render(monitor)
	return ui.flex({ class = "root", children = { ui.module("clock") } })
end
"#;

/// The script of a bar that hosts the `slow` module below.
const SLOW_ROOT_SCRIPT: &str = r#"function init() end
function metadata() return { subscriptions = {}, styles = { "probe" } } end
function refresh() end
function render(monitor)
	return ui.flex({ class = "root", children = { ui.module("slow") } })
end
"#;

/// A module whose `render` spends 50 ms of the thread of the bar, busy: `sys.exec` only spawns a
/// process and does not wait for it.
const SLOW_SCRIPT: &str = r#"function init() end
function metadata() return { subscriptions = {}, styles = { "probe" } } end
function refresh() end
function render(monitor)
	local stop = os.clock() + 0.05
	while os.clock() < stop do end
	return ui.flex({ class = "item", children = {} })
end
"#;

/// The root of `create_painted`: it embeds the module `inner` and creates a marker when clicked.
const PAINTED_ROOT: &str = r#"function init() end
function metadata() return { subscriptions = {}, styles = { "probe" } } end
function refresh() end
function render(monitor)
	return ui.flex({ class = "root", on_click = ui.action.exec("touch {marker}"), children = { ui.module("inner") } })
end
"#;

/// The root of `create_cursor`, left to right: a button that opens a clickable popup, a slider, a
/// box whose sheet declares a cursor, the module `inner` and the plain rest; it also opens a panel
/// with a button below the start of the bar.
const CURSOR_ROOT: &str = r#"local open = false
function init() end
function metadata() return { subscriptions = {}, styles = { "probe" } } end
function refresh() end
function toggle() open = not open end
function slid() end
function nothing() end
local function box(class)
	return ui.flex({ class = class, on_click = ui.action.call("nothing"), children = {} })
end
function render(monitor)
	local popup = open and ui.popup({ content = box("popped"), anchor = "bottom" }) or nil
	local button = ui.flex({ class = "button", popup = popup, on_click = ui.action.call("toggle"), children = {} })
	local slider = ui.slider(50, { class = "slider", on_change = ui.action.call("slid") })
	local busy = ui.flex({ class = "busy", children = {} })
	local children = { button, slider, busy, ui.module("inner") }
	return ui.flex({ class = "root", panel = ui.panel({ content = box("paneled") }), children = children })
end
"#;

/// The module `inner` of `create_painted`: a box that a click creates `inner-clicked` for and
/// makes taller, and a scroll turns cyan.
const PAINTED_INNER: &str = r#"local tall = false
local scrolled = false
function init() end
function metadata() return { subscriptions = {}, styles = { "inner" } } end
function refresh() end
function clicked() tall = not tall; sys.exec("touch {marker}") end
function wheel() scrolled = true end
function render(monitor)
	local class = "box"
	if tall then class = class .. " tall" end
	if scrolled then class = class .. " scrolled" end
	return ui.flex({ class = class, on_click = ui.action.call("clicked"), on_scroll = ui.action.call("wheel"), children = {} })
end
"#;

/// The style of the module `inner`: 200 by 40 green, yellow under the pointer, 80 tall once
/// clicked and cyan once scrolled.
const PAINTED_INNER_CSS: &str = ".box { width: 200px; height: 40px; background-color: #00ff00; }
.box:hover { background-color: #ffff00; }
.box.tall { height: 80px; }
.box.scrolled, .box.scrolled:hover { background-color: #00ffff; }
";

/// The root of `create_stacked`: the modules `upper` and `lower` in a column, 40 apart, on a surface
/// that paints nothing else.
const STACK_ROOT: &str = r#"function init() end
function metadata() return { subscriptions = {}, styles = { "probe" } } end
function refresh() end
function render(monitor)
	return ui.flex({ class = "root", children = { ui.module("upper"), ui.module("lower") } })
end
"#;

/// A clickable box, the whole of the module or surface it is the root of. `__MARKER__` is replaced by
/// the file its click creates and `__STYLE__` by its sheet.
const BLOCK_SCRIPT: &str = r#"function init() end
function metadata() return { subscriptions = {}, styles = { "__STYLE__" } } end
function refresh() end
function render(monitor)
	return ui.flex({ class = "block", on_click = ui.action.exec("touch __MARKER__"), children = {} })
end
"#;

/// A throwaway `XDG_CONFIG_HOME` holding the probe module, inside the sandbox's runtime directory
/// and so removed with it.
#[derive(Debug)]
pub(crate) struct ConfigDir {
    home: PathBuf,
}

impl ConfigDir {
    /// Writes a configuration whose bar is `height` pixels tall and `colour` from edge to edge.
    pub(crate) fn create(colour: Rgb, height: u32) -> Outcome<Self> {
        let toml = format!("[bar.main]\nmodule = \"{PROBE}\"\nsize = {height}\n");
        Self::write(colour, &toml, SCRIPT)
    }

    /// Writes a configuration of `toml` whose root, painted by `root_css`, embeds the module
    /// `inner`: a green 200 by 40 box, yellow under the pointer, taller once clicked and cyan once
    /// scrolled. A click on the root creates `clicked`, a click on the box `inner-clicked`.
    pub(crate) fn create_painted(toml: &str, root_css: &str) -> Outcome<Self> {
        let config = Self::write([0, 0, 255], toml, PAINTED_ROOT)?;
        let dir = config.cranky_dir();
        let inner = PAINTED_INNER.replace("{marker}", &config.inner_marker().to_string_lossy());
        for (file, content) in [
            ("modules/inner.lua", inner.as_str()),
            ("styles/inner.css", PAINTED_INNER_CSS),
            ("styles/probe.css", root_css),
        ] {
            std::fs::write(dir.join(file), content).context(&format!("write {file}"))?;
        }
        Ok(config)
    }

    /// Writes a configuration of `create_painted` whose root is the script of [`CURSOR_ROOT`],
    /// styled by `root_css`.
    pub(crate) fn create_cursor(toml: &str, root_css: &str) -> Outcome<Self> {
        let config = Self::create_painted(toml, root_css)?;
        std::fs::write(config.cranky_dir().join("modules/probe.lua"), CURSOR_ROOT)
            .context("write modules/probe.lua")?;
        Ok(config)
    }

    /// Writes a configuration of `toml` whose probe is `script`, painted `colour`.
    pub(crate) fn create_probed(colour: Rgb, toml: &str, script: &str) -> Outcome<Self> {
        Self::write(colour, toml, script)
    }

    /// Writes a configuration of `toml` with a surface rooted at `probe`, a stack of two 200 by 60
    /// blocks 40 apart, and one rooted at `under`, a 400 by 200 box of `under`. A click on either
    /// block creates `block_marker`, one on the box `under_marker`.
    pub(crate) fn create_stacked(toml: &str, blocks: Rgb, under: Rgb) -> Outcome<Self> {
        let config = Self::write(blocks, toml, STACK_ROOT)?;
        let upper = block_script("block", &config.block_marker());
        let lower = upper.clone();
        let under_script = block_script("under", &config.under_marker());
        for (file, content) in [
            ("modules/upper.lua", upper),
            ("modules/lower.lua", lower),
            ("modules/under.lua", under_script),
            ("styles/block.css", block_sheet(blocks, (200, 60))),
            ("styles/under.css", block_sheet(under, (400, 200))),
            (
                "styles/probe.css",
                ".root { display: flex; flex-direction: column; gap: 40px; }\n".to_string(),
            ),
        ] {
            std::fs::write(config.cranky_dir().join(file), content)
                .context(&format!("write {file}"))?;
        }
        Ok(config)
    }

    /// The file a click on a block of `create_stacked` creates.
    pub(crate) fn block_marker(&self) -> PathBuf {
        self.home.join("block-clicked")
    }

    /// The file a click on the box under the blocks of `create_stacked` creates.
    pub(crate) fn under_marker(&self) -> PathBuf {
        self.home.join("under-clicked")
    }

    /// Replaces the `config.toml` of this directory, which the running app reloads.
    pub(crate) fn rewrite(&self, toml: &str) -> Outcome {
        std::fs::write(self.cranky_dir().join("config.toml"), toml).context("rewrite config.toml")
    }

    /// The file the click on the box of `create_painted` creates.
    pub(crate) fn inner_marker(&self) -> PathBuf {
        self.home.join("inner-clicked")
    }

    /// Writes a configuration whose bar is `height` pixels tall and `colour`, and whose root
    /// embeds the module `slow`, which takes 50 ms to render.
    pub(crate) fn create_with_slow_child(colour: Rgb, height: u32) -> Outcome<Self> {
        Self::write_slow(colour, height, "")
    }

    /// Like [`Self::create_with_slow_child`], and recording the stats every 10 seconds, the
    /// shortest interval, so that only the flush of a stop can write a line in a short test.
    pub(crate) fn create_recording_slow_child(colour: Rgb, height: u32) -> Outcome<Self> {
        Self::write_slow(
            colour,
            height,
            "\n[stats]\nrecord = true\ninterval_secs = 10\n",
        )
    }

    /// Writes the slow child's configuration with `extra` appended to its `config.toml`.
    fn write_slow(colour: Rgb, height: u32, extra: &str) -> Outcome<Self> {
        let toml = format!("[bar.main]\nmodule = \"{PROBE}\"\nsize = {height}\n{extra}");
        let config = Self::write(colour, &toml, SLOW_ROOT_SCRIPT)?;
        std::fs::write(config.cranky_dir().join("modules/slow.lua"), SLOW_SCRIPT)
            .context("write modules/slow.lua")?;
        Ok(config)
    }

    /// Writes a configuration whose only module freezes the bar in `render`, after logging
    /// [`FROZEN_MARKER`]; it never paints.
    pub(crate) fn create_frozen() -> Outcome<Self> {
        let toml = format!("[bar.main]\nmodule = \"{PROBE}\"\nsize = 40\n");
        Self::write([255, 0, 255], &toml, FROZEN_SCRIPT)
    }

    /// Writes a configuration whose bar, `height` pixels tall and `colour`, takes the keyboard
    /// while shown and is dismissed by Escape.
    pub(crate) fn create_drawer(colour: Rgb, height: u32) -> Outcome<Self> {
        let toml = format!(
            "[bar.main]\nmodule = \"{PROBE}\"\nsize = {height}\nkeyboard = \"exclusive\"\ndismiss = [\"escape\"]\n"
        );
        Self::write(colour, &toml, SCRIPT)
    }

    /// Writes a configuration whose bar, `height` pixels tall and `colour`, is dismissed by a
    /// click outside it and asks for no keyboard.
    pub(crate) fn create_click_outside(colour: Rgb, height: u32) -> Outcome<Self> {
        let toml = format!(
            "[bar.main]\nmodule = \"{PROBE}\"\nsize = {height}\ndismiss = [\"click_outside\"]\n"
        );
        Self::write(colour, &toml, SCRIPT)
    }

    /// Writes a configuration of two bars: `main`, `height` pixels tall and `colour` across the top,
    /// whose click creates the marker, and `drawer`, hidden until shown, on the right edge over the
    /// windows, `panel` coloured, listing `dismiss` (the names of the triggers).
    pub(crate) fn create_with_drawer(
        (colour, height): (Rgb, u32),
        panel: Rgb,
        dismiss: &[&str],
    ) -> Outcome<Self> {
        let listed: Vec<String> = dismiss.iter().map(|name| format!("\"{name}\"")).collect();
        let toml = format!(
            "[bar.main]\nmodule = \"{PROBE}\"\nsize = {height}\n\n\
             [bar.drawer]\nmodule = \"panel\"\nedge = \"right\"\nsize = 200\n\
             margin = {{ top = {height}, right = 8, bottom = 8, left = 0 }}\n\
             layer = \"overlay\"\nexclusive = false\nvisible = false\ndismiss = [{}]\n",
            listed.join(", ")
        );
        let scrolled = Self::write(colour, &toml, SCROLL_SCRIPT)?;
        let config = scrolled.with_scroll_marker(colour)?;
        let [red, green, blue] = panel;
        let style = format!(
            ".root {{ width: 100%; height: 100%; background-color: #{red:02x}{green:02x}{blue:02x}; }}\n"
        );
        let script = PANEL_SCRIPT;
        for (file, content) in [("modules/panel.lua", script), ("styles/panel.css", &style)] {
            std::fs::write(config.cranky_dir().join(file), content)
                .context(&format!("write {file}"))?;
        }
        Ok(config)
    }

    /// Points the `{scrolled}` of the probe's script at `scrolled_marker` and gives the probe a hover
    /// style, `HOVER`.
    fn with_scroll_marker(self, colour: Rgb) -> Outcome<Self> {
        let path = self.cranky_dir().join("modules/probe.lua");
        let script = std::fs::read_to_string(&path).context("read probe.lua")?;
        let marker = self.scrolled_marker().to_string_lossy().into_owned();
        std::fs::write(&path, script.replace("{scrolled}", &marker)).context("write probe.lua")?;
        let style = self.cranky_dir().join("styles/probe.css");
        let css = std::fs::read_to_string(&style).context("read probe.css")?;
        let [red, green, blue] = HOVER;
        let [base_red, base_green, base_blue] = colour;
        let css = format!(
            "{css}.item {{ width: 100%; height: 100%; background-color: #{base_red:02x}{base_green:02x}{base_blue:02x}; }}\n\
             .item:hover {{ background-color: #{red:02x}{green:02x}{blue:02x}; }}\n"
        );
        std::fs::write(&style, css).context("write probe.css")?;
        Ok(self)
    }

    /// The file the probe's scroll action creates.
    pub(crate) fn scrolled_marker(&self) -> PathBuf {
        self.home.join("scrolled")
    }

    /// Copies the example drawer of `language` with the drawer's `dismiss` replaced by `dismiss`.
    pub(crate) fn from_example_dismissing(language: &str, dismiss: &str) -> Outcome<Self> {
        let config = Self::from_example(language)?;
        let path = config.cranky_dir().join("config.toml");
        let text = std::fs::read_to_string(&path).context("read config.toml")?;
        let original = "dismiss = [\"click_outside\"]";
        if !text.contains(original) {
            return Err(crate::support::Failure::new(
                "the example's dismiss changed",
            ));
        }
        std::fs::write(
            &path,
            text.replace(original, &format!("dismiss = [{dismiss}]")),
        )
        .context("write config.toml")?;
        Ok(config)
    }

    /// Writes a configuration whose bar, `height` pixels tall and `colour`, fades when it is shown
    /// and hidden.
    pub(crate) fn create_fade(colour: Rgb, height: u32) -> Outcome<Self> {
        let toml = format!(
            "[bar.main]\nmodule = \"{PROBE}\"\nsize = {height}\n\n\
             [bar.main.animation]\nkind = \"fade\"\nduration_ms = 150\n"
        );
        Self::write(colour, &toml, SCRIPT)
    }

    /// Writes a configuration whose bar sits on the left edge, `thickness` pixels wide and
    /// `colour`, hosting the built-in clock.
    pub(crate) fn create_with_clock_on_the_left(colour: Rgb, thickness: u32) -> Outcome<Self> {
        let toml =
            format!("[bar.main]\nmodule = \"{PROBE}\"\nedge = \"left\"\nsize = {thickness}\n");
        Self::write(colour, &toml, CLOCK_SCRIPT)
    }

    /// Writes a configuration whose bar sits on the left edge, `thickness` pixels wide, and is the
    /// built-in `bar` module holding every built-in module, with no user module of its own.
    pub(crate) fn create_left_bar_of_every_module(thickness: u32) -> Outcome<Self> {
        let toml = format!(
            "[bar.main]\nedge = \"left\"\nsize = {thickness}\n\n[bar.main.options]\n\
             left = [\"workspace\"]\ncenter = [\"clock\"]\nright = [\"metrics\", \"systray\", \"mpris\"]\n"
        );
        Self::write_config_only(&toml)
    }

    /// Writes the configuration of the "Quick-actions panel" recipe: a top bar of `height` pixels
    /// holding the built-in `drawer_toggle`, and a hidden drawer on the right edge whose root is
    /// the built-in `quick_actions`, with no module or style sheet of its own.
    pub(crate) fn create_quick_actions(height: u32) -> Outcome<Self> {
        let toml = format!(
            "[bar.main]\nsize = {height}\n\n[bar.main.options]\nright = [\"drawer_toggle\"]\n\n\
             [bar.drawer]\nmodule = \"quick_actions\"\nedge = \"right\"\nsize = \"auto\"\n\
             margin = {{ top = {height}, right = 8, bottom = 8, left = 0 }}\nlayer = \"overlay\"\n\
             exclusive = false\nvisible = false\ndismiss = [\"click_outside\"]\n"
        );
        Self::write_config_only(&toml)
    }

    /// The same drawer with notifications received and their section the only one of the panel.
    pub(crate) fn create_notifications_drawer(height: u32) -> Outcome<Self> {
        let config = Self::create_quick_actions(height)?;
        let file = config.cranky_dir().join("config.toml");
        let toml = std::fs::read_to_string(&file).context("read config.toml")?;
        let added = "\n[notifications]\nenabled = true\n\n\
                     [modules.quick_actions]\nsections = [\"notifications\"]\n";
        std::fs::write(&file, toml + added).context("write config.toml")?;
        Ok(config)
    }

    /// Writes `toml` as the whole configuration directory.
    fn write_config_only(toml: &str) -> Outcome<Self> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
        let home = Path::new(&runtime).join(format!("config-{}", std::process::id()));
        let config = Self { home };
        std::fs::create_dir_all(config.cranky_dir())
            .context("create the configuration directory")?;
        std::fs::write(config.cranky_dir().join("config.toml"), toml)
            .context("write config.toml")?;
        Ok(config)
    }

    /// Copies the example configuration in `examples/drawer/<language>` of the repository, as a
    /// user would copy it into their config directory.
    pub(crate) fn from_example(language: &str) -> Outcome<Self> {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/drawer")
            .join(language);
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
        let home = Path::new(&runtime).join(format!("config-{}", std::process::id()));
        let config = Self { home };
        copy_dir(&source, &config.cranky_dir())?;
        Ok(config)
    }

    /// Puts `script`, in the engine of `extension`, in the place of the probe's script.
    pub(crate) fn replace_probe(&self, extension: &str, script: &str) -> Outcome {
        let modules = self.cranky_dir().join("modules");
        std::fs::remove_file(modules.join(format!("{PROBE}.lua")))
            .context("remove the probe's script")?;
        std::fs::write(modules.join(format!("{PROBE}.{extension}")), script)
            .context("write the probe's new script")
    }

    /// Writes `toml`, the probe's `script` and a style sheet painting it `colour`.
    fn write(colour: Rgb, toml: &str, script: &str) -> Outcome<Self> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
        let home = Path::new(&runtime).join(format!("config-{}", std::process::id()));
        let config = Self { home };
        let dir = config.cranky_dir();
        for part in ["modules", "styles"] {
            std::fs::create_dir_all(dir.join(part))
                .context("create the configuration directory")?;
        }
        let script = script.replace("{marker}", &config.marker().to_string_lossy());
        let [red, green, blue] = colour;
        let style = format!(
            ".root {{ width: 100%; height: 100%; background-color: #{red:02x}{green:02x}{blue:02x}; }}\n"
        );
        for (file, content) in [
            ("config.toml".to_string(), toml.to_string()),
            (format!("modules/{PROBE}.lua"), script),
            (format!("styles/{PROBE}.css"), style),
        ] {
            std::fs::write(dir.join(&file), content).context(&format!("write {file}"))?;
        }
        Ok(config)
    }

    /// The value `XDG_CONFIG_HOME` takes for an app that reads this configuration.
    pub(crate) fn home(&self) -> &Path {
        &self.home
    }

    /// The file the probe's click action creates.
    pub(crate) fn marker(&self) -> PathBuf {
        self.home.join("clicked")
    }

    fn cranky_dir(&self) -> PathBuf {
        self.home.join("cranky")
    }
}

/// [`BLOCK_SCRIPT`] styled by the sheet `style`, whose click creates `marker`.
fn block_script(style: &str, marker: &Path) -> String {
    BLOCK_SCRIPT
        .replace("__STYLE__", style)
        .replace("__MARKER__", &marker.to_string_lossy())
}

/// The sheet of a `width` by `height` box of one colour.
fn block_sheet([red, green, blue]: Rgb, (width, height): (u32, u32)) -> String {
    format!(
        ".block {{ width: {width}px; height: {height}px; background-color: #{red:02x}{green:02x}{blue:02x}; }}\n"
    )
}

/// Copies the directory `source` and everything in it to `destination`.
fn copy_dir(source: &Path, destination: &Path) -> Outcome {
    std::fs::create_dir_all(destination).context("create a directory of the example")?;
    for entry in std::fs::read_dir(source).context("read the example")? {
        let entry = entry.context("read an entry of the example")?;
        let target = destination.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target).context("copy a file of the example")?;
        }
    }
    Ok(())
}
