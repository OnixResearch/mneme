package ch.onixresearch.mneme;

import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioTrack;
import android.media.MediaCodec;
import android.media.MediaExtractor;
import android.media.MediaFormat;
import java.io.File;
import java.io.RandomAccessFile;
import java.nio.ByteBuffer;
import java.util.function.Consumer;

/** Decode a retained original and submit only PCM frames inside the requested interval. */
final class PcmPlayback implements AutoCloseable {
    private final File file;
    private final long startUs, endUs;
    private final Consumer<String> report;
    private volatile boolean stopped;
    private volatile AudioTrack output;
    private int outputRate, outputChannels;
    private ByteBuffer mixed;
    PcmPlayback(File file, long startUs, long endUs, Consumer<String> report) {
        if (startUs < 0 || endUs <= startUs || endUs > 14_400_000_000L)
            throw new IllegalArgumentException("playback interval outside four-hour bound");
        this.file = file; this.startUs = startUs; this.endUs = endUs; this.report = report;
    }
    void start() { new Thread(this::run, "mneme-playback").start(); }
    @Override public synchronized void close() {
        stopped = true;
        AudioTrack track = output;
        if (track != null) { try { track.pause(); track.flush(); } catch (IllegalStateException ignored) {} }
    }
    private static final int MAX_SAMPLE_RATE = 384_000;
    private synchronized void track(int rate, int channels) {
        if (stopped) return;
        if (rate <= 0 || rate > MAX_SAMPLE_RATE || channels < 1 || channels > 8) throw new IllegalArgumentException("audio output format outside admitted bounds");
        outputRate = rate;
        outputChannels = channels <= 2 ? channels : 1;
        int mask = outputChannels == 1 ? AudioFormat.CHANNEL_OUT_MONO : AudioFormat.CHANNEL_OUT_STEREO;
        int bytes = AudioTrack.getMinBufferSize(rate, mask, AudioFormat.ENCODING_PCM_16BIT);
        if (bytes <= 0) throw new IllegalStateException("no compatible Android audio output");
        AudioTrack track = new AudioTrack.Builder().setAudioAttributes(new AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
            .setAudioFormat(new AudioFormat.Builder().setSampleRate(rate).setChannelMask(mask)
                .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
            .setBufferSizeInBytes(Math.max(8192, bytes)).setTransferMode(AudioTrack.MODE_STREAM).build();
        if (track.getState() != AudioTrack.STATE_INITIALIZED) { track.release(); throw new IllegalStateException("audio output initialization failed"); }
        output = track; track.play();
    }
    private void run() {
        try {
            if (!stopped && !wav()) decode();
            if (!stopped) report.accept("Passage finished");
        } catch (Exception error) { if (!stopped) report.accept("Playback failed: " + error); }
        finally {
            AudioTrack track = output; output = null;
            if (track != null) { try { track.stop(); } catch (IllegalStateException ignored) {} track.release(); }
            if (file.exists() && !file.delete()) report.accept("Playback cache cleanup failed: " + file.getName());
            File parent = file.getParentFile();
            if (parent != null && parent.isDirectory() && !parent.delete() && parent.exists())
                report.accept("Playback directory cleanup failed: " + parent.getName());
        }
    }
    private void write(ByteBuffer data, int channels) {
        if (stopped) return;
        if (channels > 2) {
            data.order(java.nio.ByteOrder.LITTLE_ENDIAN);
            int size = data.remaining() / channels;
            if (mixed == null || mixed.capacity() < size) mixed = ByteBuffer.allocate(size).order(java.nio.ByteOrder.LITTLE_ENDIAN);
            ByteBuffer mono = mixed;
            mono.clear();
            while (data.remaining() >= channels * 2) {
                int sum = 0;
                for (int channel = 0; channel < channels; channel++) sum += data.getShort();
                mono.putShort((short)(sum / channels));
            }
            mono.flip();
            data = mono;
        }
        long lastWrite = android.os.SystemClock.elapsedRealtime();
        while (!stopped && data.hasRemaining()) {
            int written = output.write(data, data.remaining(), AudioTrack.WRITE_NON_BLOCKING);
            if (written < 0) throw new IllegalStateException("audio output interrupted: " + written);
            if (written == 0) {
                if (android.os.SystemClock.elapsedRealtime() - lastWrite > 3000)
                    throw new IllegalStateException("audio output stopped accepting frames for three seconds");
                android.os.SystemClock.sleep(5);
            } else lastWrite = android.os.SystemClock.elapsedRealtime();
        }
    }
    private void drain(long frames) throws InterruptedException {
        long heard = 0, lastProgress = android.os.SystemClock.elapsedRealtime();
        while (!stopped && heard < frames) {
            long next = Integer.toUnsignedLong(output.getPlaybackHeadPosition());
            if (next != heard) lastProgress = android.os.SystemClock.elapsedRealtime();
            else if (android.os.SystemClock.elapsedRealtime() - lastProgress > 3000)
                throw new IllegalStateException("audio playback clock stopped before the passage ended");
            heard = next;
            Thread.sleep(10);
        }
    }
    private boolean wav() throws Exception {
        try (RandomAccessFile input = new RandomAccessFile(file, "r")) {
            if (input.length() < 44) return false;
            byte[] header = new byte[44]; input.readFully(header);
            ByteBuffer h = ByteBuffer.wrap(header).order(java.nio.ByteOrder.LITTLE_ENDIAN);
            if (h.getInt(0) != 0x46464952 || h.getInt(8) != 0x45564157 || h.getInt(36) != 0x61746164 || h.getShort(20) != 1 || h.getShort(34) != 16) return false;
            int channels = h.getShort(22), rate = h.getInt(24), stride = channels * 2;
            if (rate <= 0 || rate > MAX_SAMPLE_RATE || channels < 1 || channels > 8) throw new IllegalArgumentException("invalid WAV format");
            long first = (startUs * rate + 999_999) / 1_000_000, last = endUs * rate / 1_000_000;
            long dataBytes = Integer.toUnsignedLong(h.getInt(40));
            if (dataBytes > input.length() - 44 || h.getShort(32) != stride) throw new IllegalArgumentException("invalid WAV frame extent");
            last = Math.min(last, dataBytes / stride);
            if (first >= last) throw new IllegalArgumentException("passage is outside original audio");
            track(rate, channels); input.seek(44 + first * stride);
            byte[] bytes = new byte[8192 / stride * stride];
            ByteBuffer buffer = ByteBuffer.wrap(bytes);
            long left = (last - first) * stride;
            while (!stopped && left > 0) {
                int count = (int)Math.min(bytes.length, left); input.readFully(bytes, 0, count);
                buffer.clear(); buffer.limit(count);
                write(buffer, channels); left -= count;
            }
            drain(last - first); return true;
        }
    }
    private void decode() throws Exception {
        MediaExtractor extractor = new MediaExtractor();
        MediaCodec codec = null;
        try {
            extractor.setDataSource(file.getPath());
            MediaFormat format = null;
            for (int i = 0; i < extractor.getTrackCount(); i++) {
                MediaFormat candidate = extractor.getTrackFormat(i);
                if (candidate.getString(MediaFormat.KEY_MIME).startsWith("audio/")) { extractor.selectTrack(i); format = candidate; break; }
            }
            if (format == null) throw new IllegalArgumentException("original has no decodable audio track");
            codec = MediaCodec.createDecoderByType(format.getString(MediaFormat.KEY_MIME));
            format.setInteger(MediaFormat.KEY_PCM_ENCODING, AudioFormat.ENCODING_PCM_16BIT);
            codec.configure(format, null, null, 0); codec.start();
            extractor.seekTo(startUs, MediaExtractor.SEEK_TO_PREVIOUS_SYNC);
            boolean inputDone = false, outputDone = false;
            int rate = format.getInteger(MediaFormat.KEY_SAMPLE_RATE), channels = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT);
            long frames = 0;
            long lastOutput = android.os.SystemClock.elapsedRealtime();
            MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
            while (!stopped && !outputDone) {
                if (!inputDone) {
                    int index = codec.dequeueInputBuffer(10_000);
                    if (index >= 0) {
                        ByteBuffer buffer = codec.getInputBuffer(index);
                        int size = extractor.readSampleData(buffer, 0);
                        inputDone = size < 0;
                        codec.queueInputBuffer(index, 0, Math.max(0, size), inputDone ? 0 : extractor.getSampleTime(), inputDone ? MediaCodec.BUFFER_FLAG_END_OF_STREAM : 0);
                        if (!inputDone) extractor.advance();
                    }
                }
                int index = codec.dequeueOutputBuffer(info, 10_000);
                if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                    MediaFormat decoded = codec.getOutputFormat();
                    rate = decoded.getInteger(MediaFormat.KEY_SAMPLE_RATE); channels = decoded.getInteger(MediaFormat.KEY_CHANNEL_COUNT);
                    if (decoded.containsKey(MediaFormat.KEY_PCM_ENCODING) && decoded.getInteger(MediaFormat.KEY_PCM_ENCODING) != AudioFormat.ENCODING_PCM_16BIT)
                        throw new IllegalStateException("decoder did not produce PCM16");
                } else if (index >= 0) {
                    lastOutput = android.os.SystemClock.elapsedRealtime();
                    if (rate <= 0 || rate > MAX_SAMPLE_RATE || channels < 1 || channels > 8) throw new IllegalArgumentException("decoder output outside admitted audio bounds");
                    if (output != null && (rate != outputRate || (channels <= 2 ? channels : 1) != outputChannels))
                        throw new IllegalArgumentException("decoder changed audio format inside this passage");
                    int stride = channels * 2;
                    long startDeltaUs = startUs - info.presentationTimeUs;
                    long first = startDeltaUs <= 0 ? 0 : (startDeltaUs * rate + 999_999) / 1_000_000;
                    long endDeltaUs = endUs - info.presentationTimeUs;
                    long last = endDeltaUs <= 0 ? 0 : Math.min(info.size / stride, endDeltaUs * rate / 1_000_000);
                    if (last > first) {
                        if (output == null) track(rate, channels);
                        ByteBuffer buffer = codec.getOutputBuffer(index);
                        buffer.position(info.offset + (int)first * stride); buffer.limit(info.offset + (int)last * stride);
                        write(buffer, channels); frames += last - first;
                    }
                    outputDone = info.presentationTimeUs >= endUs || (info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0;
                    codec.releaseOutputBuffer(index, false);
                }
                if (android.os.SystemClock.elapsedRealtime() - lastOutput > 30_000)
                    throw new IllegalStateException("decoder produced no audio buffer for thirty seconds");
            }
            if (output != null) drain(frames); else if (!stopped) throw new IllegalArgumentException("no audio frames in requested passage");
        } finally { if (codec != null) { codec.stop(); codec.release(); } extractor.release(); }
    }
}
