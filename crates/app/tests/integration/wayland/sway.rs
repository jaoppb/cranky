//! What the headless sway itself reports, independently of the adapter.

use crate::support::{Context, Outcome, ensure};
use serde_json::Value;
use tokio::process::Command;

/// One pixel of a screenshot, as red, green, blue.
pub(crate) type Rgb = [u8; 3];

pub(crate) async fn output_of(program: &str, args: &[&str]) -> Outcome<Vec<u8>> {
    let output = Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .output()
        .await
        .context(program)?;
    ensure(
        || output.status.success(),
        || {
            format!(
                "{program} {args:?} ended with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            )
        },
    )?;
    Ok(output.stdout)
}

/// The top edge of the first workspace: how much room layer surfaces took.
pub(crate) async fn workspace_top() -> Outcome<i64> {
    workspace_rect("y").await
}

/// The left edge of the first workspace: how much room layer surfaces took.
pub(crate) async fn workspace_left() -> Outcome<i64> {
    workspace_rect("x").await
}

/// `field` of the first workspace's rect.
async fn workspace_rect(field: &str) -> Outcome<i64> {
    let reply = output_of("swaymsg", &["-t", "get_workspaces", "-r"]).await?;
    let workspaces: Value = serde_json::from_slice(&reply).context("swaymsg JSON")?;
    workspaces
        .get(0)
        .and_then(|workspace| workspace.get("rect"))
        .and_then(|rect| rect.get(field))
        .and_then(Value::as_i64)
        .context(&format!("swaymsg reported no workspace rect.{field}"))
}

/// Sets the scale of `output`, which sway announces to every client.
pub(crate) async fn set_scale(output: &str, scale: impl std::fmt::Display + Send) -> Outcome {
    let scale = scale.to_string();
    output_of("swaymsg", &["output", output, "scale", &scale])
        .await
        .map(|_| ())
}

/// Turns `output` by `transform`, as sway names it (`normal`, `90`, ...).
pub(crate) async fn set_transform(output: &str, transform: &str) -> Outcome {
    output_of("swaymsg", &["output", output, "transform", transform])
        .await
        .map(|_| ())
}

/// The names of the outputs sway has.
async fn output_names() -> Outcome<Vec<String>> {
    let reply = output_of("swaymsg", &["-t", "get_outputs", "-r"]).await?;
    let outputs: Value = serde_json::from_slice(&reply).context("swaymsg JSON")?;
    let names = outputs.as_array().context("swaymsg reported no outputs")?;
    Ok(names
        .iter()
        .filter_map(|output| output.get("name").and_then(Value::as_str))
        .map(str::to_string)
        .collect())
}

/// Plugs in a headless output, as a monitor being connected, and returns its name.
pub(crate) async fn create_output() -> Outcome<String> {
    let before = output_names().await?;
    output_of("swaymsg", &["create_output"]).await?;
    output_names()
        .await?
        .into_iter()
        .find(|name| !before.contains(name))
        .context("sway created no new output")
}

/// Unplugs `output`, as a monitor being disconnected.
pub(crate) async fn unplug(output: &str) -> Outcome {
    output_of("swaymsg", &["output", output, "unplug"])
        .await
        .map(|_| ())
}

/// A screenshot of the whole output, taken through sway by `grim`.
pub(crate) struct Screenshot {
    width: usize,
    pixels: Vec<u8>,
}

impl Screenshot {
    pub(crate) async fn take() -> Outcome<Self> {
        let ppm = output_of("grim", &["-t", "ppm", "-"]).await?;
        Self::parse(&ppm).context("grim did not print a binary PPM")
    }

    /// Binary PPM: `P6`, width, height, maximum value, then RGB bytes.
    fn parse(ppm: &[u8]) -> Option<Self> {
        let mut rest = ppm;
        let mut header = [0_usize; 3];
        ppm_token(&mut rest).filter(|magic| *magic == b"P6")?;
        for field in &mut header {
            *field = std::str::from_utf8(ppm_token(&mut rest)?)
                .ok()?
                .parse()
                .ok()?;
        }
        let [width, height, maximum] = header;
        let pixels = rest.get(1..)?.to_vec();
        let expected = width.checked_mul(height)?.checked_mul(3)?;
        (maximum == 255 && pixels.len() == expected).then_some(Self { width, pixels })
    }

    /// Whether the pixel at `point`, as `(x, y)`, is `colour`.
    pub(crate) fn shows_at(&self, point: (usize, usize), colour: Rgb) -> Outcome<bool> {
        let pixel = self
            .pixel(point.0, point.1)
            .context("the screenshot is smaller than the probe")?;
        Ok(pixel == colour)
    }

    /// Whether the bar, `bar_height` pixels tall, is `colour` from edge to
    /// edge and the output below it is not.
    pub(crate) fn shows_bar(&self, colour: Rgb, bar_height: usize) -> Outcome<bool> {
        if !self.corners_show(colour, bar_height)? {
            return Ok(false);
        }
        let below = self
            .pixel(0, bar_height)
            .context("the screenshot ends at the bar")?;
        ensure(
            || below != colour,
            || format!("{colour:?} also covers the output below the bar"),
        )?;
        Ok(true)
    }

    /// Whether the left edge of the output is `colour` for `thickness` pixels
    /// and the output beside it is not.
    pub(crate) fn shows_side_bar(&self, colour: Rgb, thickness: usize) -> Outcome<bool> {
        let edge = self.pixel(0, 0).context("the screenshot is empty")?;
        let inner = self
            .pixel(thickness.saturating_sub(1), 0)
            .context("the screenshot is narrower than the bar")?;
        if edge != colour || inner != colour {
            return Ok(false);
        }
        let beside = self
            .pixel(thickness, 0)
            .context("the screenshot ends at the bar")?;
        ensure(
            || beside != colour,
            || format!("{colour:?} also covers the output beside the bar"),
        )?;
        Ok(true)
    }

    /// The smallest box, as `(left, top, right, bottom)`, holding every pixel that is `colour`,
    /// or `None` when no pixel is.
    pub(crate) fn bounds_of(&self, colour: Rgb) -> Option<(usize, usize, usize, usize)> {
        let rows = self.pixels.len().checked_div(self.width.checked_mul(3)?)?;
        let hits = (0..rows)
            .flat_map(|y| (0..self.width).map(move |x| (x, y)))
            .filter(|&(x, y)| self.pixel(x, y) == Some(colour));
        hits.fold(None, |found, (x, y)| {
            let (left, top, right, bottom) = found.unwrap_or((x, y, x, y));
            Some((left.min(x), top.min(y), right.max(x), bottom.max(y)))
        })
    }

    /// Whether some pixel of the `width` by `height` box at the top left corner is not `colour`:
    /// something is painted over the bar's own colour.
    pub(crate) fn paints_over(&self, colour: Rgb, size: (usize, usize)) -> bool {
        (0..size.1).any(|y| (0..size.0).any(|x| self.pixel(x, y).is_some_and(|px| px != colour)))
    }

    /// Whether all four corners of the bar are `colour`; fails at the first
    /// corner the screenshot does not reach, unless one before it is off.
    fn corners_show(&self, colour: Rgb, bar_height: usize) -> Outcome<bool> {
        let last_row = bar_height.saturating_sub(1);
        let last_column = self.width.saturating_sub(1);
        let corners = [
            (0, 0),
            (last_column, 0),
            (0, last_row),
            (last_column, last_row),
        ];
        corners
            .into_iter()
            .map(|(x, y)| {
                let pixel = self.pixel(x, y);
                pixel
                    .context("the screenshot is smaller than the bar")
                    .map(|pixel| pixel == colour)
            })
            .find(|matched| !matches!(matched, Ok(true)))
            .unwrap_or(Ok(true))
    }

    /// The colour of the pixel at `x`, `y`, `None` outside the screenshot.
    pub(crate) fn pixel(&self, x: usize, y: usize) -> Option<Rgb> {
        let start = y.checked_mul(self.width)?.checked_add(x)?.checked_mul(3)?;
        let end = start.checked_add(3)?;
        self.pixels.get(start..end)?.try_into().ok()
    }
}

/// The next whitespace-separated token of a PPM header.
fn ppm_token<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let start = rest.iter().position(|byte| !byte.is_ascii_whitespace())?;
    let tail = rest.get(start..)?;
    let len = tail.iter().position(u8::is_ascii_whitespace)?;
    let (token, after) = tail.split_at_checked(len)?;
    *rest = after;
    Some(token)
}
