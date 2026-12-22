//! `signals.audio` through the whole app: a module paints what the fake Pulse server reports.

use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::support::{Context, Outcome};
use crate::wayland::sway::Rgb;
use cranky_audio::test_support::FakePulse;

const HEIGHT: u32 = 40;
/// The bar while the sink is at [`VOLUME`].
const AT_VOLUME: Rgb = [0, 255, 0];
/// The bar at any other volume, or with no audio.
const ELSEWHERE: Rgb = [255, 0, 0];
const VOLUME: u32 = 37;

const SCRIPT: &str = r#"function init() end
function metadata() return { subscriptions = { "audio" }, styles = { "probe" } } end
function refresh() end
function render(monitor)
	local audio = signals.audio
	local sink = audio and audio.sink
	local class = "root"
	if sink and sink.volume == 37 then class = "root on" end
	return ui.flex({ class = class, children = {} })
end
"#;

const STYLE: &str = ".root { width: 100%; height: 100%; background-color: #ff0000; }
.root.on { background-color: #00ff00; }
";

pub(crate) fn cases() -> Vec<Case> {
    vec![case!(audio::paints_the_volume_of_the_default_sink)]
}

/// A configuration whose whole bar is the probe module above.
fn probe() -> Outcome<ConfigDir> {
    let config = ConfigDir::create(ELSEWHERE, HEIGHT)?;
    let dir = config.home().join("cranky");
    std::fs::write(dir.join("modules/probe.lua"), SCRIPT).context("write probe.lua")?;
    std::fs::write(dir.join("styles/probe.css"), STYLE).context("write probe.css")?;
    Ok(config)
}

async fn paints_the_volume_of_the_default_sink() -> Outcome {
    let config = probe()?;
    let socket = config.home().join("pulse-native");
    let fake = FakePulse::start(&socket).context("start the fake Pulse server")?;
    fake.set_sink_volume(VOLUME);
    let server = format!("unix:{}", socket.display());
    let mut app = RunningApp::start_with(&config, &[("PULSE_SERVER", &server)])?;
    let height = usize::try_from(HEIGHT).context("height")?;
    app.until_bar_shows(AT_VOLUME, height).await?;
    fake.set_sink_volume(80);
    fake.announce();
    app.until_bar_shows(ELSEWHERE, height).await?;
    app.stop_cleanly().await
}
