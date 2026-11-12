//! Random identifiers, tokens, text encodings and hashes (design §1.1).

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

/// Alphabet of pairing codes (Crockford base32, lowercase).
pub const CODE_ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
/// Length of a pairing code in characters (80 bits).
pub const CODE_LEN: usize = 16;

/// Fill a fresh buffer of `N` bytes from the OS CSPRNG.
///
/// # Panics
/// Panics when the operating system RNG is unavailable; nothing secure can
/// be generated in that case.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0_u8; N];
    getrandom::getrandom(&mut bytes).expect("OS random number generator unavailable");
    bytes
}

/// Base64url without padding.
pub fn b64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Decode base64url without padding.
pub fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text.trim()).ok()
}

/// Standard base64 (with padding), used for inner-protocol binary bodies.
pub fn b64std(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// Decode standard base64.
pub fn b64std_decode(text: &str) -> Option<Vec<u8>> {
    STANDARD.decode(text).ok()
}

/// Decode a base64url text form of a 32-byte key.
pub fn decode_key(text: &str) -> Option<[u8; 32]> {
    b64url_decode(text)?.try_into().ok()
}

/// 32 lowercase hex chars (16 random bytes).
pub fn new_machine_id() -> String {
    hex::encode(random_bytes::<16>())
}

/// 16 lowercase hex chars (8 random bytes): `token_id`, `device_id`, `pairing_id`.
pub fn new_short_id() -> String {
    hex::encode(random_bytes::<8>())
}

/// 32 random bytes, base64url: machine secrets, client tokens, approve keys.
pub fn new_secret() -> String {
    b64url(&random_bytes::<32>())
}

/// A fresh 16-character pairing code.
pub fn new_pairing_code() -> String {
    let bytes = random_bytes::<10>();
    let mut bits: u128 = 0;
    for byte in bytes {
        bits = (bits << 8) | u128::from(byte);
    }
    (0..CODE_LEN)
        .rev()
        .map(|index| CODE_ALPHABET[((bits >> (index * 5)) & 31) as usize] as char)
        .collect()
}

/// Whether `code` has the shape of a pairing code.
pub fn is_pairing_code(code: &str) -> bool {
    code.len() == CODE_LEN && code.bytes().all(|byte| CODE_ALPHABET.contains(&byte))
}

/// Whether `id` is `len` lowercase hex characters.
pub fn is_hex_id(id: &str, len: usize) -> bool {
    id.len() == len
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Lowercase hex SHA-256 of the UTF-8 text.
pub fn sha256_hex(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// Constant-time byte comparison (length leaks only).
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0_u8, |difference, (left, right)| {
            difference | (left ^ right)
        })
        == 0
}

/// Current Unix time in seconds.
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}
