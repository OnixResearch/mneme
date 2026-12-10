use super::*;

/// A recording as written before it was stopped: the header's sizes
/// still zero, then `frames` stereo frames and `stray` bytes of a frame
/// that was not finished.
fn left_behind(frames: usize, stray: usize) -> Vec<u8> {
    let mut bytes = wav_header(2, 16_000, 0);
    for index in 0..frames {
        let sample = i16::try_from(index % 1000).expect("small");
        bytes.extend_from_slice(&sample.to_le_bytes());
        bytes.extend_from_slice(&(-sample).to_le_bytes());
    }
    bytes.extend(std::iter::repeat_n(0x7f, stray));
    bytes
}

/// Loudness in 10 ms frames: speech everywhere except the quiet frames.
fn speech_with_quiet(duration_ms: u64, quiet_ms: &[(u64, u64)]) -> Vec<f32> {
    (0..duration_ms / PLAN_FRAME_MS)
        .map(|frame| {
            let ms = frame * PLAN_FRAME_MS;
            let is_quiet = quiet_ms.iter().any(|(from, to)| (*from..*to).contains(&ms));
            if is_quiet { 0.0 } else { 0.25 }
        })
        .collect()
}

#[test]
fn loudness_frames_keep_their_time_at_any_sample_rate() {
    // Silence, then sound from 29.5 s: the first loud frame is the one at
    // 29.5 s, also where a 10 ms frame is not a whole number of samples.
    for rate in [16_000_u32, 22_050, 11_025] {
        let total = rate * 30;
        let start = rate * 59 / 2;
        let mut wav = wav_header(1, rate, total * 2);
        for index in 0..total {
            let sample: i16 = if index >= start { 8_000 } else { 0 };
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        let loudness = pcm::loudness(wav, PLAN_FRAME_MS).expect("loudness");
        let first = loudness.iter().position(|level| *level > 0.0);
        assert_eq!(first, Some(2_950), "at {rate} Hz");
    }
}

#[test]
fn units_end_in_the_pause_nearest_their_length() {
    // Pauses at 29.4 s and 30.8 s; the one nearer 30 s wins, and the next
    // unit is measured from it.
    let loudness = speech_with_quiet(
        70_000,
        &[(29_300, 29_500), (30_700, 30_900), (59_600, 59_700)],
    );
    assert_eq!(quiet_ends(&loudness, 70_000, 30_000), vec![29_420, 59_620]);
}

#[test]
fn a_pause_up_to_half_a_unit_away_is_preferred_to_a_cut_in_speech() {
    // Speech runs through the 30 s mark; the nearest pause is at 27 s.
    let loudness = speech_with_quiet(60_000, &[(27_000, 27_300)]);
    assert_eq!(quiet_ends(&loudness, 60_000, 30_000), vec![27_220, 57_220]);
}

#[test]
fn continuous_sound_ends_a_unit_at_its_length_and_no_unit_is_shorter_than_a_second() {
    let loudness = speech_with_quiet(61_500, &[]);
    // No pause: the end stays where the length puts it; the last 1.5 s
    // is a unit of its own, the last half second of 30.5 s would not be.
    assert_eq!(quiet_ends(&loudness, 61_500, 30_000), vec![30_000, 60_000]);
    assert_eq!(quiet_ends(&loudness, 30_500, 30_000), Vec::<u64>::new());
}

#[test]
fn a_recording_left_behind_is_recovered_as_its_whole_frames() {
    let recovered = recovered_wav(left_behind(1600, 3)).expect("recovered");
    assert_eq!(recovered.len(), WAV_HEADER_BYTES + 1600 * 4);
    let riff = u32::from_le_bytes(recovered[4..8].try_into().expect("riff size"));
    let data = u32::from_le_bytes(recovered[40..44].try_into().expect("data size"));
    assert_eq!((riff, data), (36 + 6400, 6400));
    let probe = probe(&recovered).expect("decodes");
    assert_eq!(
        (probe.channels, probe.sample_rate, probe.duration_ms),
        (2, 16_000, 100)
    );
}

#[test]
fn a_recording_without_a_whole_frame_is_not_recovered() {
    assert_eq!(recovered_wav(left_behind(0, 3)), None);
    assert_eq!(recovered_wav(left_behind(0, 0)), None);
    assert_eq!(recovered_wav(b"RIFF".to_vec()), None);
}

#[test]
fn formats_are_told_apart_by_their_first_bytes() {
    assert_eq!(sniff(&wav_header(1, 8000, 0)), Some("audio/wav"));
    assert_eq!(sniff(b"fLaC\0\0\0\x22"), Some("audio/flac"));
    assert_eq!(sniff(b"OggS\0\x02"), Some("audio/ogg"));
    assert_eq!(sniff(b"ID3\x04\0"), Some("audio/mpeg"));
    assert_eq!(sniff(&[0xff, 0xfb, 0x90, 0x64]), Some("audio/mpeg"));
    assert_eq!(sniff(b"RIFF\0\0\0\0AVI "), None);
    assert_eq!(sniff(b"%PDF-1.7"), None);
}
