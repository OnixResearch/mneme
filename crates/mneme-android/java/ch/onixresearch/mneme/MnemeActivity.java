package ch.onixresearch.mneme;

import android.Manifest;
import android.app.NativeActivity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.pdf.PdfRenderer;
import android.media.AudioFormat;
import android.media.AudioRecord;
import android.media.MediaRecorder;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.provider.MediaStore;
import org.json.JSONArray;
import org.json.JSONObject;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.RandomAccessFile;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayDeque;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Platform effects only. Rust owns admission, scope, capture identity and jobs. */
public final class MnemeActivity extends NativeActivity {
    private static final int PICK = 7301, CAMERA = 7302;
    private static final long MAX_BYTES = 256L * 1024 * 1024;
    private final Object captureLock = new Object();
    private final ArrayDeque<JSONObject> events = new ArrayDeque<>();
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private final Handler main = new Handler(Looper.getMainLooper());
    private JSONObject pending;
    private JSONObject pendingGrantedRecord;
    private String permissionCapture;
    private volatile boolean stopping, foreground, recordingInterrupted;
    private Thread recording;
    private PcmPlayback playback;

    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        String request = getPreferences(0).getString("pending", null);
        try { if (request != null) pending = new JSONObject(request); }
        catch (Exception error) { event("", "failed", error.toString()); }
        // A process killed while recording cannot resume a microphone silently.
        if (pending != null && pending.optString("op").equals("record")) {
            JSONObject lost = pending;
            clearPending();
            if (lost.optBoolean("awaitingPermission", false) || lost.optBoolean("permissionGranted", false)) {
                io.execute(() -> terminal(lost, "cancelled", "Recording process ended before microphone opened.", "", 0));
            } else {
                io.execute(() -> terminal(lost, "interrupted", "Recording process ended; recover complete PCM frames.", "audio/wav", 0));
            }
        }
    }

    @Override public void onResume() {
        super.onResume();
        foreground = true;
        JSONObject granted;
        synchronized (captureLock) {
            granted = pendingGrantedRecord;
            pendingGrantedRecord = null;
        }
        if (granted != null) {
            synchronized (captureLock) {
                if (pending == null || !pending.optString("id").equals(granted.optString("id"))) {
                    return;
                }
                granted.remove("permissionGranted");
                remember(granted);
            }
            try { startMicrophone(granted); }
            catch (Exception error) { clearPending(); terminal(granted, "failed", error.toString(), "", 0); }
        }
    }
    @Override public void onPause() {
        foreground = false;
        InkInput.configure("", 0, 0, 0, 0, 1);
        stopRecording(true);
        stopPlayback();
        super.onPause();
    }
    @Override public void onStop() {
        JSONObject cancelled = null;
        synchronized (captureLock) {
            if (pendingGrantedRecord != null) {
                cancelled = pendingGrantedRecord;
                pendingGrantedRecord = null;
                clearPending();
            }
        }
        if (cancelled != null) {
            terminal(cancelled, "cancelled", "Activity left foreground after permission grant before microphone opened", "", 0);
        }
        super.onStop();
    }
    @Override public void onDestroy() {
        InkInput.configure("", 0, 0, 0, 0, 1);
        stopRecording(true);
        stopPlayback();
        io.shutdown();
        super.onDestroy();
    }

    @Override public boolean dispatchTouchEvent(android.view.MotionEvent event) {
        return InkInput.route(this, event) || super.dispatchTouchEvent(event);
    }

    /** JNI calls from the native event thread; effects always enter the UI thread. */
    public void mediaRequest(String json) {
        main.post(() -> {
            String id = "";
            try {
                JSONObject request = new JSONObject(json);
                id = request.optString("id");
                switch (request.getString("op")) {
                    case "record": beginRecording(request); break;
                    case "stop-recording":
                        if (pending != null && pending.optString("id").equals(id)) stopRecording(false);
                        break;
                    case "pick": launch(request, PICK); break;
                    case "camera": launch(request, CAMERA); break;
                    case "abandon":
                        JSONObject abandoned = null;
                        synchronized (captureLock) {
                            if (pending != null && pending.optString("id").equals(id) && recording == null) {
                                abandoned = pending;
                                pendingGrantedRecord = null;
                                permissionCapture = null;
                                clearPending();
                            }
                        }
                        if (abandoned != null) {
                            terminal(abandoned, "cancelled", "Capture cancelled explicitly; late platform callbacks are ignored", "", 0);
                        }
                        break;
                    case "play": play(request); break;
                    case "stop-playback": stopPlayback(); break;
                    case "page": io.execute(() -> renderPage(request)); break;
                    default: throw new IllegalArgumentException("unknown native media operation");
                }
            } catch (Exception error) {
                if (pending != null && pending.optString("id").equals(id) && recording == null) {
                    JSONObject failed = pending;
                    clearPending();
                    terminal(failed, "failed", error.toString(), "", 0);
                } else event(id, "failed", error.toString());
            }
        });
    }

    /** Bounded drain. Terminal capture results also live beside the staged original. */
    public synchronized String mediaPoll() {
        JSONArray result = new JSONArray();
        while (!events.isEmpty() && result.length() < 32) result.put(events.removeFirst());
        return result.toString();
    }

    /** JNI boundary for canvas geometry and actual stylus observations. */
    public void inkConfigure(String key, float x, float y, float width, float height, float scale) {
        InkInput.configure(key, x, y, width, height, scale);
    }

    public String inkPoll() { return InkInput.poll(); }

    private synchronized void emit(JSONObject event) {
        if (events.size() == 128) events.removeFirst();
        events.addLast(event);
    }
    private void event(String id, String state, String detail) {
        try { emit(new JSONObject().put("id", id).put("state", state).put("detail", detail)); }
        catch (Exception ignored) { android.util.Log.e("Mneme", "Cannot encode platform event", ignored); }
    }
    private void remember(JSONObject request) {
        synchronized (captureLock) {
            pending = request;
            if (!getPreferences(0).edit().putString("pending", request.toString()).commit())
                throw new IllegalStateException("cannot persist pending native capture");
        }
    }
    private void clearPending() {
        synchronized (captureLock) {
            pending = null;
            if (!getPreferences(0).edit().remove("pending").commit())
                android.util.Log.e("Mneme", "Cannot clear pending capture preference");
        }
    }
    private int nextRequest() {
        int token = getPreferences(0).getInt("nextCaptureRequest", 8000);
        if (token >= 65000) throw new IllegalStateException("capture request identity space exhausted");
        if (!getPreferences(0).edit().putInt("nextCaptureRequest", token + 1).commit())
            throw new IllegalStateException("cannot persist capture request identity");
        return token;
    }
    private void revokeCamera(JSONObject request) {
        if (request.optString("op").equals("camera")) {
            Uri uri = Uri.parse("content://" + getPackageName() + ".capture/" + request.optString("id"));
            revokeUriPermission(uri, Intent.FLAG_GRANT_WRITE_URI_PERMISSION | Intent.FLAG_GRANT_READ_URI_PERMISSION);
        }
    }
    private File owned(JSONObject request, String field) throws Exception {
        File path = new File(request.getString(field));
        String root = new File(getFilesDir(), "workspaces/phone-media").getCanonicalPath() + File.separator;
        if (!path.getCanonicalPath().startsWith(root))
            throw new SecurityException("media path is not app-owned");
        return path;
    }

    private void launch(JSONObject request, int code) throws Exception {
        if (pending != null || recording != null) throw new IllegalStateException("another capture is active");
        Intent intent;
        if (code == PICK) {
            intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*")
                .addCategory(Intent.CATEGORY_OPENABLE)
                .putExtra(Intent.EXTRA_MIME_TYPES, new String[]{"image/png", "image/jpeg", "application/pdf", "audio/wav", "audio/flac", "audio/mpeg", "audio/ogg"});
        } else {
            File output = owned(request, "path");
            Uri uri = Uri.parse("content://" + getPackageName() + ".capture/" + request.getString("id"));
            intent = new Intent(MediaStore.ACTION_IMAGE_CAPTURE).putExtra(MediaStore.EXTRA_OUTPUT, uri)
                .addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION | Intent.FLAG_GRANT_READ_URI_PERMISSION);
            intent.setClipData(android.content.ClipData.newRawUri("Captured page", uri));
        }
        if (intent.resolveActivity(getPackageManager()) == null)
            throw new IllegalStateException(code == CAMERA ? "No system camera application is installed" : "No system document picker is installed");
        int token = nextRequest();
        request.put("requestCode", token);
        remember(request);
        try { startActivityForResult(intent, token); }
        catch (Exception error) { clearPending(); revokeCamera(request); terminal(request, "failed", error.toString(), "", 0); }
    }

    @Override protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (pending == null || requestCode != pending.optInt("requestCode", -1)) return;
        JSONObject request = pending;
        boolean picked = request.optString("op").equals("pick");
        clearPending();
        revokeCamera(request);
        if (resultCode != RESULT_OK) {
            terminal(request, "cancelled", "System picker/camera cancelled or access was denied; no original admitted", "", 0);
            return;
        }
        io.execute(() -> {
            try {
                File output = owned(request, "path");
                String type;
                if (picked) {
                    Uri uri = data == null ? null : data.getData();
                    if (uri == null) throw new IllegalArgumentException("picker returned no readable document URI");
                    type = getContentResolver().getType(uri);
                    File temporary = new File(output.getPath() + ".part");
                    try (InputStream input = getContentResolver().openInputStream(uri);
                         FileOutputStream out = new FileOutputStream(temporary)) {
                        if (input == null) throw new IllegalStateException("provider returned no document bytes");
                        byte[] buffer = new byte[64 * 1024];
                        long total = 0;
                        int count;
                        while ((count = input.read(buffer)) != -1) {
                            total += count;
                            if (total > MAX_BYTES) throw new IllegalArgumentException("original exceeds 256 MiB");
                            out.write(buffer, 0, count);
                        }
                        out.getFD().sync();
                    } catch (Exception copyError) {
                        if (temporary.exists() && !temporary.delete()) {
                            android.util.Log.w("Mneme", "Could not remove partial picked file");
                        }
                        throw copyError;
                    }
                    if (!temporary.renameTo(output)) {
                        if (temporary.exists() && !temporary.delete()) {
                            android.util.Log.w("Mneme", "Could not remove unrenamed partial file");
                        }
                        throw new IllegalStateException("cannot finalize picked original");
                    }
                } else type = "image/jpeg";
                if (output.length() == 0 || output.length() > MAX_BYTES)
                    throw new IllegalArgumentException("camera/provider produced no original within 256 MiB");
                int pages = 0;
                try (FileInputStream in = new FileInputStream(output)) {
                    byte[] prefix = new byte[5];
                    if (in.read(prefix) == 5 && new String(prefix, java.nio.charset.StandardCharsets.US_ASCII).equals("%PDF-")) {
                        try (ParcelFileDescriptor fd = ParcelFileDescriptor.open(output, ParcelFileDescriptor.MODE_READ_ONLY);
                             PdfRenderer pdf = new PdfRenderer(fd)) {
                            pages = pdf.getPageCount();
                            if (pages < 1 || pages > 32) throw new IllegalArgumentException("PDF must contain 1–32 pages");
                        }
                        type = "application/pdf";
                    }
                }
                terminal(request, "finalized", "Original staged; awaiting core admission", type == null ? "" : type, pages);
            } catch (Exception error) { terminal(request, "failed", error.toString(), "", 0); }
        });
    }

    private void beginRecording(JSONObject request) throws Exception {
        if (!foreground) throw new IllegalStateException("recording requires a foreground activity");
        synchronized (captureLock) {
            if (pending != null || recording != null) throw new IllegalStateException("another capture owns the microphone/picker");
        }
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            permissionCapture = request.getString("id");
            int token = nextRequest();
            request.put("requestCode", token);
            request.put("awaitingPermission", true);
            remember(request);
            requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO}, token);
            return;
        }
        remember(request);
        try { startMicrophone(request); }
        catch (Exception error) { clearPending(); terminal(request, "failed", error.toString(), "", 0); }
    }
    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] grants) {
        super.onRequestPermissionsResult(code, permissions, grants);
        JSONObject request;
        synchronized (captureLock) {
            if (pending == null || code != pending.optInt("requestCode", -1)) return;
            String expected = permissionCapture;
            permissionCapture = null;
            if (expected == null || !expected.equals(pending.optString("id")) || !pending.optString("op").equals("record")) return;
            request = pending;
        }
        if (grants.length != 1 || grants[0] != PackageManager.PERMISSION_GRANTED) {
            clearPending();
            terminal(request, "denied", "Microphone permission denied; nothing recorded", "", 0);
            return;
        }
        request.remove("awaitingPermission");
        if (!foreground) {
            // Android delivers onRequestPermissionsResult before onResume.
            try {
                request.put("permissionGranted", true);
                remember(request);
                synchronized (captureLock) { pendingGrantedRecord = request; }
            } catch (Exception error) {
                clearPending();
                terminal(request, "failed", error.toString(), "", 0);
            }
            return;
        }
        remember(request);
        try { startMicrophone(request); }
        catch (Exception error) { clearPending(); terminal(request, "failed", error.toString(), "", 0); }
    }
    private void startMicrophone(JSONObject request) throws Exception {
        if (!foreground) { clearPending(); throw new IllegalStateException("activity left foreground before microphone opened"); }
        File path = owned(request, "path");
        int size = AudioRecord.getMinBufferSize(16000, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT);
        if (size <= 0) { clearPending(); throw new IllegalStateException("16 kHz PCM microphone configuration unavailable"); }
        AudioRecord mic = new AudioRecord(MediaRecorder.AudioSource.MIC, 16000,
            AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, Math.max(8192, size * 2));
        if (mic.getState() != AudioRecord.STATE_INITIALIZED) { mic.release(); clearPending(); throw new IllegalStateException("microphone initialization failed"); }
        stopping = false;
        recordingInterrupted = false;
        recording = new Thread(() -> {
            long bytes = 0;
            boolean interrupted = false;
            String detail = "";
            try (RandomAccessFile output = new RandomAccessFile(path, "rw")) {
                output.setLength(0);
                output.write(wavHeader(0));
                mic.startRecording();
                if (mic.getRecordingState() != AudioRecord.RECORDSTATE_RECORDING)
                    throw new IllegalStateException("microphone did not start");
                event(request.optString("id"), "recording", "Foreground microphone active");
                long lastFrame = android.os.SystemClock.elapsedRealtime();
                byte[] buffer = new byte[8192];
                while (!stopping && bytes < MAX_BYTES - 44) {
                    if (android.os.Build.VERSION.SDK_INT >= 29) {
                        android.media.AudioRecordingConfiguration active = mic.getActiveRecordingConfiguration();
                        if (active != null && active.isClientSilenced())
                            throw new IllegalStateException("Android silenced the microphone; retained audio is partial");
                    }
                    int available = (int)Math.min(buffer.length, MAX_BYTES - 44 - bytes);
                    int count = mic.read(buffer, 0, available, AudioRecord.READ_NON_BLOCKING);
                    if (count < 0) throw new IllegalStateException("microphone interrupted: " + count);
                    if (count == 0) {
                        if (android.os.SystemClock.elapsedRealtime() - lastFrame > 3000)
                            throw new IllegalStateException("microphone stopped delivering frames for three seconds");
                        Thread.sleep(10);
                        continue;
                    }
                    lastFrame = android.os.SystemClock.elapsedRealtime();
                    if ((count & 1) != 0) throw new IllegalStateException("microphone returned a partial PCM frame");
                    output.write(buffer, 0, count);
                    bytes += count;
                    output.getFD().sync();
                    if (!foreground) { interrupted = true; break; }
                }
                interrupted |= recordingInterrupted || !foreground || bytes >= MAX_BYTES - 44;
            } catch (Exception error) { detail = error.toString(); interrupted = true; }
            finally {
                try { mic.stop(); } catch (Exception ignored) { /* an interrupted input may already be stopped */ }
                mic.release();
                try (RandomAccessFile output = new RandomAccessFile(path, "rw")) {
                    long whole = Math.max(0, output.length() - 44) / 2 * 2;
                    output.setLength(44 + whole);
                    output.seek(0); output.write(wavHeader(whole)); output.getFD().sync();
                    synchronized (captureLock) { recording = null; clearPending(); }
                    if (whole == 0) terminal(request, "failed", "No complete audio frame captured. " + detail, "", 0);
                    else terminal(request, interrupted ? "interrupted" : "finalized",
                        interrupted ? "Input/activity interrupted; retained audio may end early. " + detail : "Recording finalized", "audio/wav", 0);
                } catch (Exception error) {
                    synchronized (captureLock) { recording = null; clearPending(); }
                    terminal(request, "failed", "Recording remains recoverable: " + error, "audio/wav", 0);
                }
            }
        }, "mneme-microphone");
        recording.start();
    }
    private void stopRecording(boolean interrupted) {
        // Nonblocking input observes this fence without a UI-thread join.
        recordingInterrupted |= interrupted;
        stopping = true;
        JSONObject cancelled = null;
        synchronized (captureLock) {
            if (!interrupted && recording == null && pending != null && pending.optString("op").equals("record")) {
                cancelled = pending;
                pendingGrantedRecord = null;
                permissionCapture = null;
                clearPending();
            }
        }
        if (cancelled != null) {
            terminal(cancelled, "cancelled", "Recording stopped before microphone opened", "", 0);
        }
    }
    private static byte[] wavHeader(long data) {
        return ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN)
            .put(new byte[]{'R','I','F','F'}).putInt((int)data + 36).put(new byte[]{'W','A','V','E','f','m','t',' '})
            .putInt(16).putShort((short)1).putShort((short)1).putInt(16000).putInt(32000)
            .putShort((short)2).putShort((short)16).put(new byte[]{'d','a','t','a'}).putInt((int)data).array();
    }
    private void terminal(JSONObject request, String state, String detail, String type, int pages) {
        try {
            revokeCamera(request);
            JSONObject result = new JSONObject().put("id", request.getString("id"))
                .put("state", state).put("detail", detail).put("mediaType", type).put("pages", pages);
            File original = owned(request, "path");
            if ((state.equals("finalized") || state.equals("interrupted")) && original.isFile()) {
                java.security.MessageDigest hash = java.security.MessageDigest.getInstance("SHA-256");
                try (FileInputStream in = new FileInputStream(original)) {
                    byte[] buffer = new byte[65536]; int count;
                    while ((count = in.read(buffer)) != -1) hash.update(buffer, 0, count);
                }
                StringBuilder digest = new StringBuilder(64);
                for (byte value : hash.digest()) digest.append(String.format(java.util.Locale.ROOT, "%02x", value & 255));
                result.put("sha256", digest.toString());
            }
            File directory = original.getParentFile();
            File temp = new File(directory, "result.tmp");
            try (FileOutputStream out = new FileOutputStream(temp)) {
                out.write(result.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8)); out.getFD().sync();
            }
            if (!temp.renameTo(new File(directory, "result.json"))) throw new IllegalStateException("result publication failed");
            // O_DIRECTORY is not public API; a read-only open of the directory
            // the rename just wrote into gives the descriptor fsync needs.
            java.io.FileDescriptor parent = android.system.Os.open(directory.getPath(), android.system.OsConstants.O_RDONLY, 0);
            try { android.system.Os.fsync(parent); } finally { android.system.Os.close(parent); }
            emit(result);
        } catch (Exception error) { event(request.optString("id"), "failed", "Capture result is uncertain; recover staging: " + error); }
    }

    private void play(JSONObject request) throws Exception {
        stopPlayback();
        if (!foreground) throw new IllegalStateException("playback requires a foreground activity");
        File file = owned(request, "path");
        playback = new PcmPlayback(file, request.getLong("startUs"), request.getLong("endUs"),
            detail -> event(request.optString("id"), "playback", detail));
        playback.start();
    }
    private void stopPlayback() {
        if (playback != null) { playback.close(); playback = null; }
    }
    private void renderPage(JSONObject request) {
        try {
            File original = owned(request, "path"), output = owned(request, "output");
            int number = request.getInt("page");
            try (ParcelFileDescriptor fd = ParcelFileDescriptor.open(original, ParcelFileDescriptor.MODE_READ_ONLY);
                 PdfRenderer pdf = new PdfRenderer(fd)) {
                if (pdf.getPageCount() > 32 || number < 0 || number >= pdf.getPageCount())
                    throw new IllegalArgumentException("PDF page outside admitted extent");
                try (PdfRenderer.Page page = pdf.openPage(number)) {
                    int pageWidth = page.getWidth(), pageHeight = page.getHeight();
                    if (pageWidth <= 0 || pageHeight <= 0)
                        throw new IllegalArgumentException("PDF page has non-positive dimensions");
                    double scale = 2048.0 / Math.max(pageWidth, pageHeight);
                    int width = Math.max(1, (int)Math.round(pageWidth * scale));
                    int height = Math.max(1, (int)Math.round(pageHeight * scale));
                    Bitmap image = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
                    try {
                        image.eraseColor(Color.WHITE);
                        page.render(image, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
                        try (FileOutputStream out = new FileOutputStream(output)) {
                            if (!image.compress(Bitmap.CompressFormat.PNG, 100, out)) throw new IllegalStateException("PDF preview encoding failed");
                            out.getFD().sync();
                        }
                    } finally { image.recycle(); }
                    emit(new JSONObject().put("id", request.getString("id")).put("state", "page")
                        .put("detail", "Noncanonical Android PdfRenderer page preview")
                        .put("page", number).put("width", width).put("height", height)
                        .put("pageWidthPt", pageWidth).put("pageHeightPt", pageHeight));
                }
            }
        } catch (Exception error) { event(request.optString("id"), "failed", "Page display failed: " + error); }
    }
}
