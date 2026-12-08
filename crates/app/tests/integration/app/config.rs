//! The configuration directory a full app runs on: a `config.toml` whose root module is a script
//! of this directory, which paints one colour over the whole bar and runs a command when clicked.

use crate::support::{Context, Outcome};
use crate::wayland::sway::Rgb;
use std::path::{Path, PathBuf};

/// Name of the root module, its script and its style sheet.
const PROBE: &str = "probe";

/// The probe's script. `{marker}` is replaced by the file its click action creates.
const SCRIPT: &str = r#"function init() end
function metadata() return { subscriptions = {}, styles = { "probe" } } end
function refresh() end
function render(monitor)
	return ui.flex({ class = "root", on_click = ui.action.exec("touch {marker}"), children = {} })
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
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
        let home = Path::new(&runtime).join(format!("config-{}", std::process::id()));
        let config = Self { home };
        let dir = config.cranky_dir();
        for part in ["modules", "styles"] {
            std::fs::create_dir_all(dir.join(part))
                .context("create the configuration directory")?;
        }
        let toml = format!("[root]\nname = \"{PROBE}\"\nheight = {height}\n");
        let script = SCRIPT.replace("{marker}", &config.marker().to_string_lossy());
        let [red, green, blue] = colour;
        let style = format!(
            ".root {{ width: 100%; height: 100%; background-color: #{red:02x}{green:02x}{blue:02x}; }}\n"
        );
        for (file, content) in [
            ("config.toml".to_string(), toml),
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
