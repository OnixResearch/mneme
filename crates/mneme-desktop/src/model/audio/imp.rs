/// Samples written to a recording at a time, so little is lost when the
/// program stops abruptly.
const RECORDING_CHUNK_SAMPLES: usize = 4096;
/// Chunks waiting for the disk: about a minute of 16 kHz mono, so a
/// slow disk never stops the input being drained.
const WRITE_QUEUE_CHUNKS: usize = 256;
/// Chunks waiting for a recognizer: about four seconds at 16 kHz mono.
const STREAM_QUEUE_CHUNKS: usize = 16;
/// Channel counts a recording asks the input for, in order: speech needs one.
const RECORDING_CHANNELS: [u16; 2] = [1, 2];
/// Sample rates a recording asks the input for, in order: 16 kHz is the
/// recognizer's own rate and keeps an hour of 16-bit mono to 115 MB; the
/// input's own configuration is kept when it supports none of them.
const RECORDING_RATES: [u32; 3] = [16_000, 48_000, 44_100];

static DEFAULT_INPUT_BUSY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// The recorder thread owns this through native input teardown, even when
/// the caller stops waiting for it.
struct InputLease;

impl InputLease {
    fn acquire() -> Result<Self, String> {
        DEFAULT_INPUT_BUSY
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::Acquire,
                std::sync::atomic::Ordering::Relaxed,
            )
            .map(|_| Self)
            .map_err(|_| "the microphone is still in use by another Mneme recording".to_owned())
    }
}

impl Drop for InputLease {
    fn drop(&mut self) {
        DEFAULT_INPUT_BUSY.store(false, std::sync::atomic::Ordering::Release);
    }
}

trait InputSource: Iterator<Item = f32> {
    fn channels(&self) -> u16;
    fn sample_rate(&self) -> u32;
}

impl InputSource for rodio::microphone::Microphone {
    fn channels(&self) -> u16 {
        rodio::Source::channels(self).get()
    }

    fn sample_rate(&self) -> u32 {
        rodio::Source::sample_rate(self).get()
    }
}

struct StreamSink {
    sender: std::sync::mpsc::SyncSender<super::Chunk>,
    lost: std::sync::Arc<std::sync::atomic::AtomicU64>,
    interrupted: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// Open the default input, then write what it hears to `path` until
/// asked to stop.
pub(super) fn start_recording(path: std::path::PathBuf) -> Result<super::Recording, String> {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    start_with(InputLease::acquire()?, path, stop, None, open_microphone)
}

/// Open the default input and expose the same samples to a bounded stream,
/// observing `cancel` while the microphone is opening.
pub(super) fn start_streaming_cancellable(
    path: std::path::PathBuf,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<(super::Recording, super::Stream), String> {
    let input = InputLease::acquire()?;
    let (sender, chunks) = std::sync::mpsc::sync_channel(STREAM_QUEUE_CHUNKS);
    let lost_samples = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let interrupted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let sink = StreamSink {
        sender,
        lost: lost_samples.clone(),
        interrupted: interrupted.clone(),
    };
    let recording = start_with(input, path, cancel, Some(sink), open_microphone)?;
    Ok((
        recording,
        super::Stream {
            chunks,
            lost_samples,
            interrupted,
        },
    ))
}

/// Shared recorder construction for ordinary and live-stream captures.
fn start_with<S, F>(
    input: InputLease,
    path: std::path::PathBuf,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    stream: Option<StreamSink>,
    open: F,
) -> Result<super::Recording, String>
where
    S: InputSource,
    F: FnOnce() -> Result<S, String> + Send + 'static,
{
    let samples = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (ready, opened) = std::sync::mpsc::sync_channel::<Result<(u16, u32), String>>(1);
    let (finished, done) = std::sync::mpsc::sync_channel::<Result<super::Recorded, String>>(1);
    let thread = {
        let (path, stop, samples) = (path.clone(), stop.clone(), samples.clone());
        spawn_recorder(input, finished, move || {
            record_with(&path, (&stop, &samples), &ready, stream, open)
        })?
    };
    let rate = opened
        .recv()
        .map_err(|_| "the recording could not start: its thread ended".to_owned())??;
    Ok(super::Recording {
        path,
        stop,
        samples,
        rate,
        done,
        thread: Some(thread),
    })
}

fn spawn_recorder(
    input: InputLease,
    finished: std::sync::mpsc::SyncSender<Result<super::Recorded, String>>,
    run: impl FnOnce() -> Result<super::Recorded, String> + Send + 'static,
) -> Result<std::thread::JoinHandle<()>, String> {
    std::thread::Builder::new()
        .name("mneme-recording".to_owned())
        .spawn(move || {
            let result = run();
            drop(input);
            // Nobody waits once a stop gave up on an unanswering input.
            if finished.send(result).is_err() {
                eprintln!("a recording finished after it was given up");
            }
        })
        .map_err(|error| format!("the recording could not start: {error}"))
}

/// An error and the errors it wraps: the audio stack's outermost message
/// alone ("Could not open microphone") does not say why.
fn with_causes(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(inner) = cause {
        message.push_str(": ");
        message.push_str(&inner.to_string());
        cause = inner.source();
    }
    message
}

/// The recording thread: the input is opened here, since its stream stays
/// on the thread that opened it. If `stop` is already set before or right
/// after opening completes, the device is dropped immediately without
/// creating capture bytes, while the input lease stays held until teardown.
fn record_with<S, F>(
    path: &std::path::Path,
    (stop, written): (
        &std::sync::atomic::AtomicBool,
        &std::sync::atomic::AtomicU64,
    ),
    ready: &std::sync::mpsc::SyncSender<Result<(u16, u32), String>>,
    stream: Option<StreamSink>,
    open: F,
) -> Result<super::Recorded, String>
where
    S: InputSource,
    F: FnOnce() -> Result<S, String>,
{
    if stop.load(std::sync::atomic::Ordering::Acquire) {
        return Err(refuse(ready, super::CANCELLED_OPEN_ERROR.to_owned()));
    }
    let microphone = open().map_err(|error| refuse(ready, error))?;
    if stop.load(std::sync::atomic::Ordering::Acquire) {
        drop(microphone);
        return Err(refuse(ready, super::CANCELLED_OPEN_ERROR.to_owned()));
    }
    let channels = microphone.channels();
    let sample_rate = microphone.sample_rate();
    let file = create_file(path, channels, sample_rate).map_err(|error| refuse(ready, error))?;
    if ready.send(Ok((channels, sample_rate))).is_err() {
        drop(file);
        if let Err(error) = std::fs::remove_file(path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("failed to remove abandoned recording: {error}");
        }
        drop(microphone);
        return Err("the recording was abandoned".to_owned());
    }
    let max_samples = maximum_samples(channels, sample_rate)?;
    let heard = capture(
        microphone,
        file,
        (stop, written),
        (channels, max_samples),
        stream.as_ref(),
    )?;
    let mut file = heard.file;
    finish(&mut file, (channels, sample_rate), heard.samples)?;
    Ok(super::Recorded {
        path: path.to_path_buf(),
        channels,
        sample_rate,
        samples: heard.samples,
        is_cut_short: heard.is_cut_short,
        has_input_error: heard.has_input_error,
        lost_samples: heard.lost_samples,
        is_unresponsive: false,
    })
}

/// Tell the caller waiting on `ready` why the recording could not start,
/// and return the error the thread ends with; a failed send means the
/// caller gave up.
fn refuse(
    ready: &std::sync::mpsc::SyncSender<Result<(u16, u32), String>>,
    error: String,
) -> String {
    if ready.send(Err(error.clone())).is_ok() {
        error
    } else {
        "the recording was abandoned".to_owned()
    }
}

/// Open the default input, preferring the channel counts and sample
/// rates speech needs.
fn open_microphone() -> Result<rodio::microphone::Microphone, String> {
    rodio::microphone::MicrophoneBuilder::new()
        .default_device()
        .and_then(|builder| builder.default_config())
        .map(|builder| {
            builder
                .prefer_channel_counts(
                    RECORDING_CHANNELS
                        .into_iter()
                        .filter_map(std::num::NonZero::new),
                )
                .prefer_sample_rates(
                    RECORDING_RATES
                        .into_iter()
                        .filter_map(std::num::NonZero::new),
                )
        })
        .map_err(|error| format!("no microphone is available: {}", with_causes(&error)))
        .and_then(|builder| {
            builder.open_stream().map_err(|error| {
                format!(
                    "the microphone could not be opened: {}",
                    with_causes(&error)
                )
            })
        })
}

/// Create a recording's file with a header that declares no data yet.
fn create_file(
    path: &std::path::Path,
    channels: u16,
    sample_rate: u32,
) -> Result<std::fs::File, String> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| {
            std::io::Write::write_all(&mut file, &super::wav_header(channels, sample_rate, 0))
                .map(|()| file)
        })
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// What a capture wrote to its file.
struct Heard {
    file: std::fs::File,
    samples: u64,
    lost_samples: u64,
    is_cut_short: bool,
    has_input_error: bool,
}

/// One chunk read from the input: its PCM bytes, the interleaved samples
/// they hold, and whether the input ended while it was read.
struct InputChunk {
    bytes: Vec<u8>,
    count: u64,
    is_ended: bool,
}

fn no_channels() -> String {
    "the input declares no channels".to_owned()
}

/// Read up to one chunk of whole frames from the input.
fn read_chunk<S: InputSource>(microphone: &mut S, channels: u16) -> Result<InputChunk, String> {
    let mut bytes = Vec::with_capacity(RECORDING_CHUNK_SAMPLES.saturating_mul(2));
    let mut count = 0_u64;
    let chunk_samples = RECORDING_CHUNK_SAMPLES
        - RECORDING_CHUNK_SAMPLES
            .checked_rem(usize::from(channels))
            .ok_or_else(no_channels)?;
    for _ in 0..chunk_samples {
        let Some(sample) = microphone.next() else {
            return Ok(InputChunk {
                bytes,
                count,
                is_ended: true,
            });
        };
        bytes.extend_from_slice(&super::pcm(sample).to_le_bytes());
        count = count.saturating_add(1);
    }
    Ok(InputChunk {
        bytes,
        count,
        is_ended: false,
    })
}

/// Cut a chunk that would pass the recording's sample bound to the whole
/// frames that still fit in `room` samples.
fn clip(chunk: &mut InputChunk, room: u64, frame_samples: u64) -> Result<(), String> {
    let whole = room.saturating_sub(room.checked_rem(frame_samples).ok_or_else(no_channels)?);
    let byte_count = usize::try_from(whole)
        .ok()
        .and_then(|value| value.checked_mul(usize::from(super::PCM_BYTES)))
        .ok_or("the recording reached its sample bound")?;
    chunk.bytes.truncate(byte_count);
    chunk.count = whole;
    Ok(())
}

/// Offer a written chunk to a listening recognizer. A chunk it has no
/// room for, or that it stopped listening for, is counted as lost to it.
fn offer(stream: Option<&StreamSink>, chunk: super::Chunk, count: u64) {
    if let Some(sink) = stream {
        match sink.sender.try_send(chunk) {
            Ok(()) => {}
            Err(
                std::sync::mpsc::TrySendError::Full(_)
                | std::sync::mpsc::TrySendError::Disconnected(_),
            ) => {
                sink.lost
                    .fetch_add(count, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
}

/// Hand what the input hears to a writer thread a chunk at a time, until
/// asked to stop or the input ends. The input is drained however slow
/// the disk is: a chunk the writer has no room for is counted as lost.
fn capture<S: InputSource>(
    mut microphone: S,
    file: std::fs::File,
    (stop, written): (
        &std::sync::atomic::AtomicBool,
        &std::sync::atomic::AtomicU64,
    ),
    (channels, max_samples): (u16, u64),
    stream: Option<&StreamSink>,
) -> Result<Heard, String> {
    let (chunks, queue) =
        std::sync::mpsc::sync_channel::<std::sync::Arc<Vec<u8>>>(WRITE_QUEUE_CHUNKS);
    let writer = std::thread::Builder::new()
        .name("mneme-recording-writer".to_owned())
        .spawn(move || write_chunks(file, &queue))
        .map_err(|error| format!("the recording could not start its writer: {error}"))?;
    let (mut samples, mut lost_samples) = (0_u64, 0_u64);
    let frame_samples = u64::from(channels);
    let mut is_cut_short = false;
    let mut has_input_error = false;
    while !stop.load(std::sync::atomic::Ordering::Acquire) && !is_cut_short && samples < max_samples
    {
        let mut read = read_chunk(&mut microphone, channels)?;
        // Rodio's live input iterator ends only after a stream error.
        // A successfully closed WAV header does not establish continuity.
        has_input_error = read.is_ended;
        is_cut_short = has_input_error;
        if has_input_error {
            let available = read.count;
            clip(&mut read, available, frame_samples)?;
            if let Some(sink) = stream {
                sink.interrupted
                    .store(true, std::sync::atomic::Ordering::Release);
            }
        }
        if samples.saturating_add(read.count) > max_samples {
            clip(
                &mut read,
                max_samples.saturating_sub(samples),
                frame_samples,
            )?;
            is_cut_short = true;
        }
        let count = read.count;
        if count == 0 {
            break;
        }
        let chunk = std::sync::Arc::new(read.bytes);
        match chunks.try_send(chunk.clone()) {
            Ok(()) => {
                let written_chunk = super::Chunk {
                    start_frame: samples.checked_div(frame_samples).ok_or_else(no_channels)?,
                    frames: count.checked_div(frame_samples).ok_or_else(no_channels)?,
                    bytes: chunk,
                };
                samples = samples.saturating_add(count);
                written.store(samples, std::sync::atomic::Ordering::Relaxed);
                if !has_input_error && !stop.load(std::sync::atomic::Ordering::Acquire) {
                    offer(stream, written_chunk, count);
                }
            }
            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                lost_samples = lost_samples.saturating_add(count);
                if let Some(sink) = stream {
                    sink.lost
                        .fetch_add(count, std::sync::atomic::Ordering::Relaxed);
                    sink.interrupted
                        .store(true, std::sync::atomic::Ordering::Release);
                    // Never concatenate samples from after an unwritten
                    // block. Even a process crash leaves a true prefix of
                    // the original clock, not a compacted live recording.
                    is_cut_short = true;
                }
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => break,
        }
    }
    // Closing the queue lets the writer finish what it holds.
    drop(chunks);
    let file = writer
        .join()
        .map_err(|_| "the recording's writer stopped unexpectedly".to_owned())??;
    Ok(Heard {
        file,
        samples,
        lost_samples,
        is_cut_short,
        has_input_error,
    })
}

/// Append each chunk to the recording file as it arrives.
fn write_chunks(
    mut file: std::fs::File,
    queue: &std::sync::mpsc::Receiver<std::sync::Arc<Vec<u8>>>,
) -> Result<std::fs::File, String> {
    for chunk in queue {
        std::io::Write::write_all(&mut file, chunk.as_slice())
            .map_err(|error| format!("the recording could not be written: {error}"))?;
    }
    Ok(file)
}

/// Bound one recording by both the audio file byte cap and its maximum
/// decoded duration, counting interleaved sample values.
fn maximum_samples(channels: u16, sample_rate: u32) -> Result<u64, String> {
    let by_duration = u64::from(sample_rate)
        .saturating_mul(super::MAX_AUDIO_MS)
        .saturating_mul(u64::from(channels))
        / 1000;
    // Interleaved samples the audio file byte cap holds after its header.
    let by_file = super::MAX_AUDIO_BYTES
        .checked_sub(super::WAV_HEADER_BYTES)
        .and_then(|bytes| bytes.checked_div(usize::from(super::PCM_BYTES)))
        .and_then(|samples| u64::try_from(samples).ok())
        .ok_or("the audio byte bound holds no whole sample")?;
    Ok(by_file.min(by_duration))
}

/// Write the sizes into the header of a finished recording.
fn finish(
    file: &mut std::fs::File,
    (channels, sample_rate): (u16, u32),
    samples: u64,
) -> Result<(), String> {
    let data_bytes = samples
        .checked_mul(u64::from(super::PCM_BYTES))
        .and_then(|bytes| u32::try_from(bytes).ok())
        .ok_or("the recording is too long for a WAV file")?;
    std::io::Seek::seek(file, std::io::SeekFrom::Start(0)).map_err(|error| error.to_string())?;
    std::io::Write::write_all(file, &super::wav_header(channels, sample_rate, data_bytes))
        .map_err(|error| error.to_string())?;
    std::io::Write::flush(file).map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())
}

/// The default output device, opened when first needed, and the
/// interval playing on it.
#[derive(Default)]
pub(super) struct Player {
    device: Option<rodio::MixerDeviceSink>,
    current: Option<(super::Interval, rodio::Player)>,
}

impl Player {
    pub(super) fn play(&mut self, interval: super::Interval, bytes: Vec<u8>) -> Result<(), String> {
        self.stop();
        let start = duration(interval.start_seconds)?;
        let end = duration(interval.end_seconds)?;
        let source = passage(bytes, start, end)?;
        if self.device.is_none() {
            let device = rodio::DeviceSinkBuilder::open_default_sink()
                .map_err(|error| format!("no audio output is available: {error}"))?;
            self.device = Some(device);
        }
        let Some(device) = self.device.as_ref() else {
            return Err("no audio output is available".to_owned());
        };
        let player = rodio::Player::connect_new(device.mixer());
        player.append(source);
        self.current = Some((interval, player));
        Ok(())
    }

    pub(super) fn stop(&mut self) {
        if let Some((_, player)) = self.current.take() {
            player.stop();
        }
    }

    pub(super) fn poll(&mut self) -> super::State {
        let Some((interval, player)) = self.current.as_ref() else {
            return super::State::Idle;
        };
        let position_seconds = interval.start_seconds.max(0.0) + player.get_pos().as_secs_f64();
        if player.empty() || position_seconds >= interval.end_seconds {
            self.stop();
            return super::State::Idle;
        }
        super::State::Playing {
            interval: *interval,
            position_seconds,
        }
    }
}

/// Position the decoder before enqueueing it: the mixer must never see the
/// prefix or be required to acknowledge a seek on the UI thread.
fn passage(
    bytes: Vec<u8>,
    start: std::time::Duration,
    end: std::time::Duration,
) -> Result<impl rodio::Source + Send, String> {
    let byte_len = u64::try_from(bytes.len()).map_err(|error| error.to_string())?;
    // For in-memory input the decoder cannot discover the length itself.
    let mut decoder = rodio::Decoder::builder()
        .with_data(std::io::Cursor::new(bytes))
        .with_byte_len(byte_len)
        .build()
        .map_err(|error| format!("the original cannot be decoded: {error}"))?;
    if !start.is_zero() {
        rodio::Source::try_seek(&mut decoder, start)
            .map_err(|error| format!("the original cannot be sought: {error}"))?;
    }
    Ok(rodio::Source::take_duration(
        decoder,
        end.saturating_sub(start),
    ))
}

/// `seconds` into the original as a duration, refusing a time no decoder
/// can reach.
fn duration(seconds: f64) -> Result<std::time::Duration, String> {
    std::time::Duration::try_from_secs_f64(seconds.max(0.0))
        .map_err(|error| format!("the interval is outside the original: {error}"))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    static TEST_INPUT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct FakeMicrophone {
        channels: u16,
        sample_rate: u32,
        samples: std::vec::IntoIter<f32>,
        pulled: std::sync::Arc<std::sync::atomic::AtomicU64>,
        dropped: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    impl Iterator for FakeMicrophone {
        type Item = f32;

        fn next(&mut self) -> Option<Self::Item> {
            self.pulled
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.samples.next()
        }
    }

    impl Drop for FakeMicrophone {
        fn drop(&mut self) {
            self.dropped
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }

    impl super::InputSource for FakeMicrophone {
        fn channels(&self) -> u16 {
            self.channels
        }

        fn sample_rate(&self) -> u32 {
            self.sample_rate
        }
    }

    #[test]
    fn a_detached_input_refuses_another_until_its_worker_releases_it() {
        let _serial = TEST_INPUT_LOCK.lock().expect("input test lock");
        let input = super::InputLease::acquire().expect("first input is available");
        let (finished, done) = std::sync::mpsc::sync_channel(1);
        let (entered, running) = std::sync::mpsc::sync_channel(0);
        let (release, resume) = std::sync::mpsc::sync_channel(0);
        let thread = super::spawn_recorder(input, finished, move || {
            entered.send(()).map_err(|error| error.to_string())?;
            resume.recv().map_err(|error| error.to_string())?;
            Err("fixture input closed".to_owned())
        })
        .expect("open first input");
        running.recv().expect("first input started");
        // A stop can give up on waiting without closing the actual input.
        drop(done);
        assert!(super::InputLease::acquire().is_err());

        release.send(()).expect("release first input");
        thread.join().expect("first input ended");
        let input = super::InputLease::acquire().expect("input is available again");
        let (finished, done) = std::sync::mpsc::sync_channel(1);
        let thread = super::spawn_recorder(input, finished, || Err("next input ran".to_owned()))
            .expect("start next recorder");
        assert_eq!(
            done.recv().expect("second input outcome"),
            Err("next input ran".to_owned())
        );
        thread.join().expect("second input ended");
    }

    #[test]
    fn cancelling_before_open_completes_serializes_lease_and_drops_device_without_capture() {
        let _serial = TEST_INPUT_LOCK.lock().expect("input test lock");
        let temp = tempfile::tempdir().expect("tempdir");
        let wav_path = temp.path().join("cancelled-open.wav");
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let pulled = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (opening_tx, opening_rx) = std::sync::mpsc::sync_channel::<()>(0);
        let (release_tx, release_rx) = std::sync::mpsc::sync_channel::<()>(0);

        let input = super::InputLease::acquire().expect("first lease");
        let opener = {
            let wav_path = wav_path.clone();
            let cancel = cancel.clone();
            let pulled = pulled.clone();
            let dropped = dropped.clone();
            std::thread::spawn(move || {
                super::start_with(input, wav_path, cancel, None, move || {
                    opening_tx.send(()).map_err(|error| error.to_string())?;
                    release_rx.recv().map_err(|error| error.to_string())?;
                    Ok(FakeMicrophone {
                        channels: 1,
                        sample_rate: 16_000,
                        samples: vec![0.25; 8192].into_iter(),
                        pulled,
                        dropped,
                    })
                })
            })
        };

        opening_rx.recv().expect("entered open");
        // Cancel while the microphone handshake is blocked.
        cancel.store(true, std::sync::atomic::Ordering::Release);
        // A second microphone open MUST be refused until the blocked open releases.
        assert!(super::InputLease::acquire().is_err());

        // Release the blocked open; the late device must close immediately without
        // creating the WAV file or reading any samples.
        release_tx.send(()).expect("release blocked open");
        let outcome = opener.join().expect("opener finished");
        assert_eq!(
            outcome.err().as_deref(),
            Some(super::super::CANCELLED_OPEN_ERROR)
        );
        assert!(
            dropped.load(std::sync::atomic::Ordering::Acquire),
            "late opened microphone was not dropped"
        );
        assert_eq!(
            pulled.load(std::sync::atomic::Ordering::Relaxed),
            0,
            "cancelled opening read samples from the microphone"
        );
        assert!(
            !wav_path.exists(),
            "cancelled opening created a capture WAV file"
        );

        // Once the recorder thread finishes teardown, the lease is free again.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            if let Ok(lease) = super::InputLease::acquire() {
                drop(lease);
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "input lease stayed stranded after cancelled open"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn simulated_disconnect_mid_stereo_frame_interrupts_stream_and_keeps_whole_frames() {
        let _serial = TEST_INPUT_LOCK.lock().expect("input test lock");
        let temp = tempfile::tempdir().expect("tempdir");
        let wav_path = temp.path().join("disconnect.wav");
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let pulled = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (sender, chunks) = std::sync::mpsc::sync_channel(super::STREAM_QUEUE_CHUNKS);
        let lost = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let interrupted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stream = super::super::Stream {
            chunks,
            lost_samples: lost.clone(),
            interrupted: interrupted.clone(),
        };
        let sink = super::StreamSink {
            sender,
            lost,
            interrupted,
        };
        // One full 4096-sample chunk (2048 stereo frames) followed by an odd 5-sample
        // partial disconnect chunk (2 whole stereo frames + 1 orphan sample).
        let samples: Vec<f32> = vec![0.25; super::RECORDING_CHUNK_SAMPLES + 5];
        let input = super::InputLease::acquire().expect("lease");
        let recording = super::start_with(input, wav_path.clone(), stop, Some(sink), move || {
            Ok(FakeMicrophone {
                channels: 2,
                sample_rate: 16_000,
                samples: samples.into_iter(),
                pulled,
                dropped,
            })
        })
        .expect("start streaming");

        // First full chunk arrives normally; the disconnected tail chunk must not be
        // offered to the live recognizer, and the stream must flag interruption.
        let first = stream
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("first whole chunk");
        assert_eq!(first.start_frame, 0);
        assert_eq!(first.frames, (super::RECORDING_CHUNK_SAMPLES / 2) as u64);
        assert!(
            matches!(
                stream.recv_timeout(std::time::Duration::from_secs(2)),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
            ),
            "post-disconnect chunk leaked to streaming recognizer"
        );
        assert!(stream.is_interrupted());

        let recorded = recording.stop().expect("stop after disconnect");
        assert!(recorded.has_input_error);
        assert!(recorded.is_cut_short);
        assert_eq!(
            recorded.samples,
            (super::RECORDING_CHUNK_SAMPLES + 4) as u64,
            "half stereo frame was not clipped"
        );
        assert_eq!(recorded.check_clock(), Err("microphone was interrupted"));
        let bytes = std::fs::read(&wav_path).expect("finished wav");
        let probed = super::super::probe(&bytes).expect("valid whole-frame wav");
        assert_eq!((probed.channels, probed.sample_rate), (2, 16_000));
    }

    #[test]
    fn a_retained_slice_excludes_the_prefix_and_suffix() {
        // 16 kHz places samples two and three inside 125–282 µs.
        let samples = [0_i16, -8192, 8192, 16384, -16384, 0];
        let mut wav = super::super::wav_header(1, 16_000, 12);
        wav.extend(samples.into_iter().flat_map(i16::to_le_bytes));
        let start = std::time::Duration::from_micros(125);
        let end = std::time::Duration::from_micros(282);
        let rendered: Vec<f32> = super::passage(wav, start, end)
            .expect("seekable WAV")
            .collect();
        assert_eq!(rendered, [0.25, 0.5]);
    }
}
