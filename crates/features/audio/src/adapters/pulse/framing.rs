//! One frame off the socket, and one command onto it.
use pulseaudio::protocol::{self, Command, DESCRIPTOR_SIZE};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::ports::AudioError;

/// Largest payload accepted; checked before the payload buffer is allocated.
pub(crate) const MAX_FRAME_LENGTH: u32 = 1024 * 1024;

/// Reads one descriptor and returns its payload.
///
/// # Errors
///
/// When the socket fails or the payload is over [`MAX_FRAME_LENGTH`].
pub(crate) async fn read_frame<R: AsyncRead + Unpin + Send>(
    reader: &mut R,
) -> Result<Vec<u8>, AudioError> {
    let mut header = [0_u8; DESCRIPTOR_SIZE];
    reader.read_exact(&mut header).await.map_err(failed)?;
    let descriptor = protocol::read_descriptor(&mut header.as_slice()).map_err(failed)?;
    if descriptor.length > MAX_FRAME_LENGTH {
        return Err(AudioError::Connection("a frame over the bound".into()));
    }
    let length = usize::try_from(descriptor.length).map_err(failed)?;
    let mut payload = vec![0; length];
    reader.read_exact(&mut payload).await.map_err(failed)?;
    Ok(payload)
}

/// Writes one command frame.
///
/// # Errors
///
/// When the command cannot be encoded or the socket fails.
pub(crate) async fn write_command<W: AsyncWrite + Unpin + Send>(
    writer: &mut W,
    (seq, command): (u32, &Command),
) -> Result<(), AudioError> {
    let mut buffer = Vec::new();
    protocol::write_command_message(&mut buffer, seq, command, protocol::MAX_VERSION)
        .map_err(failed)?;
    writer.write_all(&buffer).await.map_err(failed)
}

/// A connection failure that says what `error` says.
pub(crate) fn failed(error: impl std::fmt::Display) -> AudioError {
    AudioError::Connection(error.to_string())
}
