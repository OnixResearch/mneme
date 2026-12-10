package ch.onixresearch.mneme;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.io.File;
import java.io.FileNotFoundException;

/** A single explicitly granted camera output, never a general file provider. */
public final class CaptureProvider extends ContentProvider {
    @Override public boolean onCreate() { return true; }
    @Override public String getType(Uri uri) { return "image/jpeg"; }
    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!mode.equals("w") && !mode.equals("wt") && !mode.equals("rw") && !mode.equals("rwt"))
            throw new FileNotFoundException("camera output is a write-only grant, not a media reader");
        String id = uri.getLastPathSegment();
        if (uri.getPathSegments().size() != 1 || id == null || !id.matches("[0-9a-f]{32}"))
            throw new FileNotFoundException("invalid capture identity");
        File directory = new File(new File(getContext().getFilesDir(), "workspaces/phone-media"), id);
        if (!new File(directory, "capture.json").isFile()) throw new FileNotFoundException("capture is not owned");
        File output = new File(directory, "original");
        try {
            File root = new File(getContext().getFilesDir(), "workspaces/phone-media").getCanonicalFile();
            File expectedDir = new File(root, id);
            if (!directory.getCanonicalFile().equals(expectedDir))
                throw new FileNotFoundException("capture directory is a link");
            File expectedOut = new File(expectedDir, "original");
            if (!output.getCanonicalFile().equals(expectedOut))
                throw new FileNotFoundException("camera output is a link");
            return ParcelFileDescriptor.open(output, ParcelFileDescriptor.parseMode(mode));
        } catch (java.io.IOException error) { throw new FileNotFoundException(error.toString()); }
    }
    @Override public Cursor query(Uri u, String[] p, String s, String[] a, String o) { return null; }
    @Override public Uri insert(Uri u, ContentValues v) { throw new UnsupportedOperationException(); }
    @Override public int update(Uri u, ContentValues v, String s, String[] a) { throw new UnsupportedOperationException(); }
    @Override public int delete(Uri u, String s, String[] a) { throw new UnsupportedOperationException(); }
}
