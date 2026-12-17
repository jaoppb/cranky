//! Sends a control to a media player as a method call on `org.mpris.MediaPlayer2.Player`, the
//! way a click on `ui.action.mpris` asks for it: the player name is data, never a shell string.
use cranky_dbus::domain::{BusObject, BusType, Destination, Path};
use cranky_dbus::ports::{DbusConnectionError, DbusConnectionPort};
use cranky_events::state::mpris::{MprisControl, PlayerState};
use thiserror::Error;
use zbus::names::WellKnownName;

use super::control_plan::plan;

/// Why a control did not reach its player.
#[derive(Debug, Error)]
pub enum MprisControlError {
    /// The player name is not a valid MPRIS bus name, so no call was made.
    #[error("{player:?} is not a valid MPRIS player name")]
    InvalidPlayer {
        /// The name as the script gave it.
        player: String,
    },
    /// A number is not one the player can be given: not finite, a volume outside 0 to 1, or a
    /// position before the start or past the end of the track.
    #[error("{value} is not a valid {what}")]
    InvalidValue {
        /// What the number stands for: `"seek offset"`, `"position"`, `"volume"` or
        /// `"volume step"`.
        what: &'static str,
        /// The number as the script gave it.
        value: f64,
    },
    /// The player is not one the hub knows, so its capabilities cannot be checked.
    #[error("{player:?} is not a known MPRIS player")]
    UnknownPlayer {
        /// The player as the script gave it.
        player: String,
    },
    /// The player does not support what was asked.
    #[error("{player:?} does not support {what}")]
    Unsupported {
        /// The player the control was for.
        player: String,
        /// What it cannot do: `"seek"` or `"volume"`.
        what: &'static str,
    },
    /// The player has no current track to position within.
    #[error("{player:?} has no current track")]
    NoTrack {
        /// The player the control was for.
        player: String,
    },
    /// The bus refused the call: the player left it, or the bus is not connected.
    #[error(transparent)]
    Bus(#[from] DbusConnectionError),
}

/// Asks the player of `control` over the session bus to run its command, discarding the reply.
/// `player` is the state the hub published for it, which the controls with a number are
/// validated against.
///
/// # Errors
///
/// Returns `InvalidPlayer` when `org.mpris.MediaPlayer2.` followed by the player name is not a
/// valid bus name, and the other validation errors when a number, the player or its capabilities
/// do not allow the control; none of them calls anything. `Bus` when the call fails (the player is
/// gone, or the bus is not connected).
pub async fn send(
    conn: &dyn DbusConnectionPort,
    control: &MprisControl,
    player: Option<&PlayerState>,
) -> Result<(), MprisControlError> {
    let given = control.player().as_str();
    let name = format!("org.mpris.MediaPlayer2.{given}");
    if WellKnownName::try_from(name.as_str()).is_err() {
        return Err(MprisControlError::InvalidPlayer {
            player: given.to_string(),
        });
    }
    let call = plan(control, player)?;
    let object = BusObject::new(
        BusType::Session,
        Destination::new(name),
        Path::new("/org/mpris/MediaPlayer2"),
    );
    if call.args().is_empty() {
        conn.call_method(&object, call.member()).await?;
    } else {
        conn.call(&object, &call).await?;
    }
    Ok(())
}
