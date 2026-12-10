package ch.onixresearch.mneme;

import android.app.Activity;
import android.view.InputDevice;
import android.view.MotionEvent;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.ArrayDeque;

/** Timed MotionEvent stylus samples only; no permissions or language models. */
public final class InkInput {
    private static final ArrayDeque<JSONObject> packets = new ArrayDeque<>();
    private static String session = "";
    private static float left, top, width, height, scale = 1;
    private static int owner = -1;
    private static final int QUEUE_BOUND = 4096;
    private InkInput() {}

    public static synchronized void configure(String key, float x, float y, float w, float h, float density) {
        String normalized = key == null ? "" : key;
        boolean valid = !normalized.isEmpty()
            && Float.isFinite(x) && Float.isFinite(y)
            && Float.isFinite(w) && Float.isFinite(h)
            && Float.isFinite(density)
            && w > 0 && h > 0 && density > 0;
        if (!valid) {
            normalized = "";
            x = 0; y = 0; w = 0; h = 0; density = 1;
        }
        if (!session.equals(normalized) || density != scale || x != left || y != top || w != width || h != height) {
            packets.clear(); owner = -1;
        }
        session = normalized; left = x; top = y; width = w; height = h; scale = density;
    }

    public static synchronized String poll() {
        JSONArray result = new JSONArray();
        while (!packets.isEmpty() && result.length() < 128) result.put(packets.removeFirst());
        return result.toString();
    }

    /** Invoked before super.dispatchTouchEvent. Outside-canvas events and
     * ordinary fingers keep the NativeActivity/winit touch route. */
    public static synchronized boolean route(Activity activity, MotionEvent event) {
        if (session.isEmpty() || !Float.isFinite(scale) || scale <= 0 || width <= 0 || height <= 0) return false;
        int action = event.getActionMasked(), at = event.getActionIndex();
        int tool = event.getToolType(at);
        boolean pen = tool == MotionEvent.TOOL_TYPE_STYLUS || tool == MotionEvent.TOOL_TYPE_ERASER;
        View decor = activity.getWindow() == null ? null : activity.getWindow().getDecorView();
        if (decor == null) return false;
        View surface = surface(decor);
        // NativeActivity takes the activity window surface directly (no SurfaceView child).
        if (surface == null) surface = decor;
        int[] origin = new int[2]; surface.getLocationOnScreen(origin);
        float x = (event.getRawX() + event.getX(at) - event.getX(0) - origin[0]) / scale - left;
        float y = (event.getRawY() + event.getY(at) - event.getY(0) - origin[1]) / scale - top;
        if (action == MotionEvent.ACTION_DOWN || action == MotionEvent.ACTION_POINTER_DOWN) {
            if (owner >= 0) return true;
            if (!pen || x < 0 || y < 0 || x > width || y > height) return false;
            owner = event.getPointerId(at);
            add(event, at, -1, "down", origin, null);
            return true;
        }
        if (owner < 0) return false;
        int index = event.findPointerIndex(owner);
        if (action == MotionEvent.ACTION_CANCEL || index < 0) {
            add(event, Math.max(0, index), -1, "cancel", origin, "Native pointer cancelled; only unfinished samples were discarded.");
            owner = -1;
            return true;
        }
        if (action == MotionEvent.ACTION_MOVE) {
            for (int history = 0; history < event.getHistorySize(); history++) add(event, index, history, "move", origin, null);
            add(event, index, -1, "move", origin, null);
        } else if ((action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_POINTER_UP) && event.getPointerId(at) == owner) {
            add(event, index, -1, "up", origin, null); owner = -1;
        }
        return true; // a palm cannot also enter touch-to-scroll
    }

    private static void add(MotionEvent event, int index, int history, String phase, int[] origin, String detail) {
        try {
            boolean overflowed = false;
            if (packets.size() >= QUEUE_BOUND) {
                packets.clear(); phase = "cancel";
                detail = "Native pen queue overflow; unfinished input refused, never silently truncated.";
                overflowed = true;
            }
            boolean current = history < 0;
            float rawOffsetX = event.getRawX() - event.getX(0) - origin[0];
            float rawOffsetY = event.getRawY() - event.getY(0) - origin[1];
            float x = current ? event.getX(index) : event.getHistoricalX(index, history);
            float y = current ? event.getY(index) : event.getHistoricalY(index, history);
            InputDevice device = event.getDevice();
            InputDevice.MotionRange pressureRange = device == null ? null : device.getMotionRange(MotionEvent.AXIS_PRESSURE, event.getSource());
            InputDevice.MotionRange tiltRange = device == null ? null : device.getMotionRange(MotionEvent.AXIS_TILT, event.getSource());
            InputDevice.MotionRange orientationRange = device == null ? null : device.getMotionRange(MotionEvent.AXIS_ORIENTATION, event.getSource());
            Object pressure = JSONObject.NULL, tiltX = JSONObject.NULL, tiltY = JSONObject.NULL;
            if (pressureRange != null) {
                float value = current ? event.getPressure(index) : event.getHistoricalPressure(index, history);
                if (Float.isFinite(value) && value >= 0 && value <= 1) pressure = value;
            }
            if (tiltRange != null && orientationRange != null) {
                float tilt = current ? event.getAxisValue(MotionEvent.AXIS_TILT, index) : event.getHistoricalAxisValue(MotionEvent.AXIS_TILT, index, history);
                float orientation = current ? event.getOrientation(index) : event.getHistoricalOrientation(index, history);
                if (Float.isFinite(tilt) && Float.isFinite(orientation) && tilt >= 0 && tilt <= Math.PI / 2) {
                    // Documented Android angle-from-normal and orientation,
                    // projected into the document's two tilt axes in degrees.
                    tiltX = Math.toDegrees(Math.atan2(Math.sin(orientation) * Math.sin(tilt), Math.cos(tilt)));
                    tiltY = Math.toDegrees(Math.atan2(-Math.cos(orientation) * Math.sin(tilt), Math.cos(tilt)));
                }
            }
            JSONObject sample = new JSONObject().put("pointer", owner).put("input", "stylus")
                .put("point", new JSONObject().put("x", (x + rawOffsetX) / scale - left).put("y", (y + rawOffsetY) / scale - top))
                .put("time_ms", current ? event.getEventTime() : event.getHistoricalEventTime(history))
                .put("pressure", pressure).put("tilt_x", tiltX).put("tilt_y", tiltY)
                // The eraser end erases while the writing tool stays chosen.
                .put("is_eraser", event.getToolType(index) == MotionEvent.TOOL_TYPE_ERASER);
            packets.addLast(new JSONObject().put("session", session).put("phase", phase).put("sample", sample).put("detail", detail == null ? JSONObject.NULL : detail));
            if (overflowed) owner = -1;
        } catch (Exception error) { packets.clear(); owner = -1; android.util.Log.e("Mneme", "Native ink sample refused", error); }
    }

    private static View surface(View view) {
        if (view instanceof SurfaceView) return view;
        if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) view;
            for (int i = 0; i < group.getChildCount(); i++) {
                View found = surface(group.getChildAt(i)); if (found != null) return found;
            }
        }
        return null;
    }
}
