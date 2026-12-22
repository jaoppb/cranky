//! A strict walk over the tags of a payload, before the protocol crate decodes it.
//!
//! The crate allocates the length an arbitrary value announces before reading it, and a failed
//! allocation aborts the process, so a length over the bytes left is refused here.

/// The most channels a channel map or volume may hold.
const MAX_CHANNELS: u8 = 32;

/// Whether `payload` is a whole run of known tags whose sizes all fit in it.
pub(super) fn is_well_formed(payload: &[u8]) -> bool {
    let mut rest = payload;
    while let Some((&tag, after)) = rest.split_first() {
        let Some(next) = skip(tag, after) else {
            return false;
        };
        rest = next;
    }
    true
}

/// What follows the body of a value tagged `tag`, or `None` when it is unknown or does not fit.
fn skip(tag: u8, body: &[u8]) -> Option<&[u8]> {
    match tag {
        b't' => string(body),
        // A format info and a proplist hold ordinary tags.
        b'N' | b'1' | b'0' | b'P' | b'f' => Some(body),
        b'L' | b'V' => take(body, 4),
        b'B' => take(body, 1),
        b'R' | b'r' | b'U' | b'T' => take(body, 8),
        b'a' => take(body, 6),
        b'm' => counted(body, 1),
        b'v' => counted(body, 4),
        b'x' => arbitrary(body),
        _ => None,
    }
}

fn take(body: &[u8], length: usize) -> Option<&[u8]> {
    body.split_at_checked(length).map(|(_, rest)| rest)
}

fn string(body: &[u8]) -> Option<&[u8]> {
    let end = body.iter().position(|byte| *byte == 0)?;
    take(body, end.checked_add(1)?)
}

/// A count byte of at most [`MAX_CHANNELS`], then `width` bytes for each.
fn counted(body: &[u8], width: usize) -> Option<&[u8]> {
    let (&count, rest) = body.split_first()?;
    if count > MAX_CHANNELS {
        return None;
    }
    take(rest, usize::from(count).checked_mul(width)?)
}

/// A `u32` length, then that many bytes.
fn arbitrary(body: &[u8]) -> Option<&[u8]> {
    let (length, rest) = body.split_first_chunk::<4>()?;
    take(rest, usize::try_from(u32::from_be_bytes(*length)).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::frames;
    use pulseaudio::protocol::{
        Command, DESCRIPTOR_SIZE, MAX_VERSION, ServerInfo, SinkInfo, SourceInfo, TagStructRead,
        TagStructReader,
    };
    use std::io::Cursor;

    fn payload(frame: &[u8]) -> Vec<u8> {
        frame[DESCRIPTOR_SIZE..].to_vec()
    }

    fn sink_payload() -> Vec<u8> {
        payload(&frames::reply(1, &frames::sink()))
    }

    /// Whether the walker and the crate's decoder both take `bytes` as a reply of type `T`.
    fn accepted<T: TagStructRead>(bytes: &[u8]) -> bool {
        let mut cursor = Cursor::new(bytes);
        let mut reader = TagStructReader::new(&mut cursor, MAX_VERSION);
        is_well_formed(bytes)
            && reader.read_u32().is_ok()
            && reader.read_u32().is_ok()
            && reader.read::<T>().is_ok()
    }

    #[test]
    fn test_every_reply_and_event_the_fake_writes_passes() {
        assert!(accepted::<ServerInfo>(&payload(&frames::reply(
            1,
            &frames::server_info()
        ))));
        assert!(accepted::<SinkInfo>(&sink_payload()));
        assert!(accepted::<SourceInfo>(&payload(&frames::reply(
            1,
            &frames::source()
        ))));
        let event = payload(&frames::event());
        assert!(is_well_formed(&event));
        let mut cursor = Cursor::new(event.as_slice());
        assert!(matches!(
            Command::read_tag_prefixed(&mut cursor, MAX_VERSION),
            Ok((_, Command::SubscribeEvent(_)))
        ));
    }

    /// The position of the first occurrence of `needle`.
    fn find(bytes: &[u8], needle: &[u8]) -> usize {
        bytes
            .windows(needle.len())
            .position(|window| window == needle)
            .unwrap()
    }

    #[test]
    fn test_an_arbitrary_length_past_the_end_is_refused() {
        let mut bytes = sink_payload();
        let value = find(&bytes, frames::PROPERTY_VALUE);
        let length = value.checked_sub(4).unwrap();
        bytes[length..value].copy_from_slice(&0xFFFF_FFF0_u32.to_be_bytes());
        assert!(!is_well_formed(&bytes));
    }

    #[test]
    fn test_a_channel_count_of_33_is_refused() {
        let mut bytes = sink_payload();
        let count = find(&bytes, &[b'v', 2]).checked_add(1).unwrap();
        bytes[count] = 33;
        assert!(!is_well_formed(&bytes));
    }

    #[test]
    fn test_unknown_tags_and_unterminated_strings_are_refused() {
        assert!(!is_well_formed(b"Z"));
        assert!(!is_well_formed(b"tno end"));
        let mut trailing = sink_payload();
        trailing.push(b'L');
        assert!(!is_well_formed(&trailing));
    }

    #[test]
    fn test_every_truncation_is_refused_without_a_panic() {
        let bytes = sink_payload();
        for length in 0..bytes.len() {
            assert!(!accepted::<SinkInfo>(&bytes[..length]), "{length}");
        }
    }
}
