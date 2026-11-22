//! The bounded decoder shared by desktop and Android admission.
/// Loudness frames begin at their sample-clock time, including at 22.05 kHz.
pub(super) fn loudness(original: Vec<u8>, frame_ms: u64) -> Result<Vec<f32>, String> {
    let decoder = rodio::Decoder::new(std::io::Cursor::new(original))
        .map_err(|error| format!("the audio cannot be decoded: {error}"))?;
    let channels = u64::from(rodio::Source::channels(&decoder).get());
    let rate = u64::from(rodio::Source::sample_rate(&decoder).get());
    if rate.saturating_mul(frame_ms) < 1000 {
        return Err("the audio declares no sample rate".to_owned());
    }
    // The first interleaved sample of frame `index`.
    let frame_start = |index: u64| {
        index
            .saturating_mul(rate)
            .saturating_mul(frame_ms)
            .checked_div(1000)
            .map(|frames| frames.saturating_mul(channels))
            .ok_or("the frame length is zero")
    };
    let max_frames = super::MAX_AUDIO_MS
        .checked_div(frame_ms)
        .and_then(|frames| usize::try_from(frames).ok())
        .ok_or("the frame length is zero")?;
    let mut loudness = Vec::new();
    let mut decoded = decoder.peekable();
    let mut start = 0_u64;
    while decoded.peek().is_some() {
        if loudness.len() > max_frames {
            return Err("the audio is longer than four hours".to_owned());
        }
        let next = u64::try_from(loudness.len())
            .map_err(|error| error.to_string())
            .and_then(|index| frame_start(index.saturating_add(1)).map_err(str::to_owned))?;
        let frame =
            usize::try_from(next.saturating_sub(start)).map_err(|error| error.to_string())?;
        start = next;
        let (sum, count) = decoded
            .by_ref()
            .take(frame)
            .fold((0.0_f32, 0_u16), |(sum, count), sample| {
                (sample.mul_add(sample, sum), count.saturating_add(1))
            });
        loudness.push(sum / f32::from(count.max(1)));
    }
    Ok(loudness)
}

/// Decode every sample of an original: its channels, sample rate and
/// interleaved sample count, never more than the duration bound holds.
pub(super) fn decode(bytes: &[u8]) -> Result<(u16, u32, u64), String> {
    let decoder = rodio::Decoder::new(std::io::Cursor::new(bytes.to_vec()))
        .map_err(|error| format!("the audio cannot be decoded: {error}"))?;
    let channels = rodio::Source::channels(&decoder).get();
    let sample_rate = rodio::Source::sample_rate(&decoder).get();
    let bound = u128::from(super::MAX_AUDIO_MS)
        .saturating_mul(u128::from(sample_rate))
        .saturating_mul(u128::from(channels))
        .checked_div(super::MS_PER_SECOND)
        .and_then(|samples| usize::try_from(samples).ok())
        .ok_or("the audio declares no sample rate")?;
    let samples = decoder.take(bound.saturating_add(1)).count();
    if samples > bound {
        return Err("the audio is longer than four hours".to_owned());
    }
    let samples = u64::try_from(samples).map_err(|error| error.to_string())?;
    Ok((channels, sample_rate, samples))
}
