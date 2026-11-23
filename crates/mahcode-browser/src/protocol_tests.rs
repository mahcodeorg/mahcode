use super::protocol::{MAX_TO_EXTENSION, extension_origin, read_frame, write_frame};

#[tokio::test]
async fn frames_round_trip_with_little_endian_length() {
    let mut buffer = Vec::new();
    write_frame(&mut buffer, br#"{"a":1}"#).await.unwrap();
    assert_eq!(&buffer[..4], &7u32.to_le_bytes());
    let mut reader = buffer.as_slice();
    let frame = read_frame(&mut reader, MAX_TO_EXTENSION).await.unwrap();
    assert_eq!(frame.as_deref(), Some(&br#"{"a":1}"#[..]));
    assert_eq!(read_frame(&mut reader, MAX_TO_EXTENSION).await.unwrap(), None);
}

#[tokio::test]
async fn oversized_frames_are_rejected() {
    let mut buffer = Vec::new();
    buffer.extend_from_slice(&100u32.to_le_bytes());
    buffer.extend_from_slice(&[b'x'; 100]);
    let mut reader = buffer.as_slice();
    assert!(read_frame(&mut reader, 10).await.is_err());
}

#[test]
fn origin_names_the_fixed_extension_id() {
    assert_eq!(extension_origin(), "chrome-extension://bojpmkekkpnccfmlfnmjbomceikioike/");
}
