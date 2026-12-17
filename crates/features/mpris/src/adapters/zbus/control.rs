//! Sends a control to a media player as a method call on `org.mpris.MediaPlayer2.Player`, the
//! way a click on `ui.action.mpris` asks for it: the player name is data, never a shell string.
use cranky_dbus::domain::{
    BusObject, BusType, Destination, Interface, Member, Path, QualifiedMember,
};
use cranky_dbus::ports::{DbusConnectionError, DbusConnectionPort};
use cranky_events::state::mpris::{MprisCommand, MprisControl};
use thiserror::Error;
use zbus::names::WellKnownName;

/// Why a control did not reach its player.
#[derive(Debug, Error)]
pub enum MprisControlError {
    /// The player name is not a valid MPRIS bus name, so no call was made.
    #[error("{player:?} is not a valid MPRIS player name")]
    InvalidPlayer {
        /// The name as the script gave it.
        player: String,
    },
    /// The bus refused the call: the player left it, or the bus is not connected.
    #[error(transparent)]
    Bus(#[from] DbusConnectionError),
}

/// The method of `org.mpris.MediaPlayer2.Player` that `command` calls.
const fn method(command: MprisCommand) -> &'static str {
    match command {
        MprisCommand::PlayPause => "PlayPause",
        MprisCommand::Next => "Next",
        MprisCommand::Previous => "Previous",
        MprisCommand::Play => "Play",
        MprisCommand::Pause => "Pause",
        MprisCommand::Stop => "Stop",
    }
}

/// Asks the player of `control` over the session bus to run its command, discarding the reply.
///
/// # Errors
///
/// Returns `InvalidPlayer` when `org.mpris.MediaPlayer2.` followed by the player name is not a
/// valid bus name, without calling anything, and `Bus` when the call fails (the player is gone,
/// or the bus is not connected).
pub async fn send(
    conn: &dyn DbusConnectionPort,
    control: &MprisControl,
) -> Result<(), MprisControlError> {
    let player = control.player().as_str();
    let name = format!("org.mpris.MediaPlayer2.{player}");
    if WellKnownName::try_from(name.as_str()).is_err() {
        return Err(MprisControlError::InvalidPlayer {
            player: player.to_string(),
        });
    }
    let object = BusObject::new(
        BusType::Session,
        Destination::new(name),
        Path::new("/org/mpris/MediaPlayer2"),
    );
    let member = QualifiedMember::new(
        Interface::new("org.mpris.MediaPlayer2.Player"),
        Member::new(method(control.command())),
    );
    conn.call_method(&object, &member).await?;
    Ok(())
}
