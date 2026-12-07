//! The RFC 6455 opening-handshake values the relay transport probe sends and
//! checks: a `Sec-WebSocket-Key` from a fresh nonce, and the
//! `Sec-WebSocket-Accept` a server must derive from it.
//!
//! The derivation needs SHA-1 and base64, and only for these few bytes, so
//! both are written out here (FIPS 180-4 §6.1 and RFC 4648 §4) instead of
//! adding crates for them. SHA-1 is not used for any security property: the
//! accept value only proves the server read this request's key.

/// The GUID RFC 6455 §1.3 appends to the key before hashing.
const ACCEPT_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// The base64 alphabet of RFC 4648 §4.
const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/// SHA-1's initial hash value (FIPS 180-4 §5.3.1).
const SHA1_INITIAL: [u32; 5] = [
    0x6745_2301,
    0xEFCD_AB89,
    0x98BA_DCFE,
    0x1032_5476,
    0xC3D2_E1F0,
];

/// The `Sec-WebSocket-Key` for a 16-byte `nonce` (RFC 6455 §4.1).
pub(crate) fn encode_key(nonce: [u8; 16]) -> String {
    base64(&nonce)
}

/// The `Sec-WebSocket-Accept` a server must answer `key` with: base64 of the
/// SHA-1 of the key followed by the RFC 6455 GUID.
pub(crate) fn accept_for(key: &str) -> String {
    base64(&sha1(format!("{key}{ACCEPT_GUID}").as_bytes()))
}

/// Padded base64 of `bytes`.
fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3).saturating_mul(4));
    for chunk in bytes.chunks(3) {
        debug_assert!(!chunk.is_empty(), "chunks are never empty");
        debug_assert!(chunk.len() <= 3, "a base64 group holds three bytes");
        let mut group = [0_u8; 3];
        group
            .iter_mut()
            .zip(chunk)
            .for_each(|(slot, byte)| *slot = *byte);
        let bits = u32::from_be_bytes([0, group[0], group[1], group[2]]);
        for (position, shift) in [18_u32, 12, 6, 0].into_iter().enumerate() {
            // A chunk of `n` bytes fills `n + 1` symbols; the rest are padding.
            if position > chunk.len() {
                out.push('=');
                continue;
            }
            let symbol = usize::try_from((bits >> shift) & 0x3F)
                .ok()
                .and_then(|index| BASE64_ALPHABET.get(index));
            if let Some(symbol) = symbol {
                out.push(char::from(*symbol));
            }
        }
    }
    out
}

/// The SHA-1 digest of `message` (FIPS 180-4 §6.1.2). The message length is
/// appended in bits modulo 2⁶⁴, as §5.1.1 defines it, so it is counted with
/// wrapping arithmetic rather than converted.
fn sha1(message: &[u8]) -> [u8; 20] {
    let length_bits = message.iter().fold(0_u64, |bits, _| bits.wrapping_add(8));
    let mut padded = message.to_vec();
    padded.push(0x80);
    while padded.len() & 0x3F != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&length_bits.to_be_bytes());
    debug_assert!(padded.len() > message.len(), "padding only appends");
    let (blocks, rest) = padded.as_chunks::<64>();
    debug_assert!(rest.is_empty(), "padding fills whole blocks");
    let mut state = SHA1_INITIAL;
    for block in blocks {
        state = compress(state, block);
    }
    let mut digest = [0_u8; 20];
    for (out, word) in digest.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *out = word.to_be_bytes();
    }
    digest
}

/// `state` with one 64-byte block folded in.
fn compress(state: [u32; 5], block: &[u8; 64]) -> [u32; 5] {
    let working = message_schedule(block)
        .into_iter()
        .enumerate()
        .fold(state, |working, (round, word)| step(working, round, word));
    let mut next = state;
    for (slot, value) in next.iter_mut().zip(working) {
        *slot = slot.wrapping_add(value);
    }
    next
}

/// One of the eighty SHA-1 rounds over working variables `a..e`.
fn step([a, b, c, d, e]: [u32; 5], round: usize, word: u32) -> [u32; 5] {
    let (mixed, constant) = match round {
        0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
        20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
        40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
        _ => (b ^ c ^ d, 0xCA62_C1D6),
    };
    let next = a
        .rotate_left(5)
        .wrapping_add(mixed)
        .wrapping_add(e)
        .wrapping_add(constant)
        .wrapping_add(word);
    [next, a, b.rotate_left(30), c, d]
}

/// The eighty schedule words of one block: its sixteen big-endian words,
/// then each later word the rotated XOR of four earlier ones.
fn message_schedule(block: &[u8; 64]) -> [u32; 80] {
    let mut words = [0_u32; 80];
    for (slot, bytes) in words.iter_mut().zip(block.as_chunks::<4>().0) {
        *slot = u32::from_be_bytes(*bytes);
    }
    for index in 16_usize..80 {
        let earlier = |back: usize| words[index.wrapping_sub(back)];
        words[index] = (earlier(3) ^ earlier(8) ^ earlier(14) ^ earlier(16)).rotate_left(1);
    }
    words
}
