package gg.br1.player;

import android.app.NativeActivity;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * BR1 Player's activity: the NativeActivity that runs the Rust app, plus the
 * one thing a native app cannot do alone, the system file picker. Rust calls
 * {@link #pickMedia} to open it; the picked file is copied into the app's own
 * storage (so Rust gets a plain path it can read), and Rust collects the result
 * with {@link #takePicked}.
 */
public class BR1Activity extends NativeActivity {
    private static final int REQUEST_BASE = 4200;

    private final Object lock = new Object();
    /** "kind\npath\nerror" once a pick ends; null while none is waiting. */
    private String picked;

    /** Opens the system picker for files of {@code mime} (image/* or video/*). */
    public void pickMedia(final int kind, final String mime) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType(mime);
                try {
                    startActivityForResult(intent, REQUEST_BASE + kind);
                } catch (Exception error) {
                    finish(kind, "", "Could not open the file picker: " + error);
                }
            }
        });
    }

    /** The result of the last pick, once; null while there is none. */
    public String takePicked() {
        synchronized (lock) {
            String result = picked;
            picked = null;
            return result;
        }
    }

    private void finish(int kind, String path, String error) {
        synchronized (lock) {
            picked = kind + "\n" + (path == null ? "" : path) + "\n" + (error == null ? "" : error);
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode < REQUEST_BASE || requestCode > REQUEST_BASE + 99) {
            return;
        }
        final int kind = requestCode - REQUEST_BASE;
        if (resultCode != RESULT_OK || data == null || data.getData() == null) {
            finish(kind, "", "");
            return;
        }
        final Uri uri = data.getData();
        // Copying a video can take a while: off the UI thread.
        new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    finish(kind, copyIn(kind, uri), "");
                } catch (Exception error) {
                    finish(kind, "", "Could not read that file: " + error);
                }
            }
        }).start();
    }

    /** Copies the picked file to files/backgrounds/, replacing the previous one of its kind. */
    private String copyIn(int kind, Uri uri) throws Exception {
        String prefix = kind == 2 ? "video-" : "photo-";
        File dir = new File(getFilesDir(), "backgrounds");
        if (!dir.isDirectory() && !dir.mkdirs()) {
            throw new Exception("cannot create " + dir);
        }
        File[] old = dir.listFiles();
        if (old != null) {
            for (File file : old) {
                if (file.getName().startsWith(prefix)) {
                    file.delete();
                }
            }
        }
        File target = new File(dir, prefix + safeName(displayName(uri)));
        InputStream in = getContentResolver().openInputStream(uri);
        if (in == null) {
            throw new Exception("the file is not readable");
        }
        try {
            OutputStream out = new FileOutputStream(target);
            try {
                byte[] buffer = new byte[256 * 1024];
                int read;
                while ((read = in.read(buffer)) > 0) {
                    out.write(buffer, 0, read);
                }
            } finally {
                out.close();
            }
        } finally {
            in.close();
        }
        return target.getAbsolutePath();
    }

    private String displayName(Uri uri) {
        Cursor cursor = null;
        try {
            cursor = getContentResolver().query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null);
            if (cursor != null && cursor.moveToFirst()) {
                String name = cursor.getString(0);
                if (name != null && !name.isEmpty()) {
                    return name;
                }
            }
        } catch (Exception ignored) {
            // Fall back to a generic name below.
        } finally {
            if (cursor != null) {
                cursor.close();
            }
        }
        return "picked";
    }

    private static String safeName(String name) {
        return name.replaceAll("[^A-Za-z0-9._-]", "_");
    }
}
