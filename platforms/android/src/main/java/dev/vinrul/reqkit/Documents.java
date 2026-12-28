package dev.vinrul.reqkit;

import android.app.Activity;
import android.content.ContentResolver;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import org.json.JSONObject;

// Only uses the document or project tree selected in the Android picker.
// The temporary URI grant is sufficient for this import or export.
final class Documents {
    private static final int FILE = 903;
    private static final int TREE = 904;
    private static final int SAVE = 905;
    private static final int LIMIT = 10 * 1024 * 1024;

    private final MainActivity app;
    private byte[] output;

    Documents(MainActivity activity) {
        this.app = activity;
    }

    private void launch(Intent intent, int request) {
        try {
            app.startActivityForResult(intent, request);
        } catch (RuntimeException e) {
            output = null;
            app.documentResult(22, "Document picker is unavailable.");
        }
    }

    void open(boolean folder) {
        if (folder) {
            launch(new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), TREE);
        } else {
            launch(
                    new Intent(Intent.ACTION_OPEN_DOCUMENT)
                            .addCategory(Intent.CATEGORY_OPENABLE)
                            .setType("*/*"),
                    FILE);
        }
    }

    void save(String name, byte[] bytes) {
        output = bytes;
        String mime = name.endsWith(".json")
                ? "application/json"
                : name.endsWith(".csv") ? "text/csv" : "text/plain";
        launch(
                new Intent(Intent.ACTION_CREATE_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE)
                        .setType(mime)
                        .putExtra(Intent.EXTRA_TITLE, name),
                SAVE);
    }

    void result(int code, int result, Intent intent) {
        if (code != FILE && code != TREE && code != SAVE) {
            return;
        }
        byte[] bytes = output;
        output = null;
        Uri uri = intent == null ? null : intent.getData();
        if (result != Activity.RESULT_OK || uri == null) {
            app.documentResult(24, "");
            return;
        }
        if (!"content".equals(uri.getScheme())) {
            app.documentResult(22, "Unsupported location.");
            return;
        }
        new Thread(() -> {
            try {
                ContentResolver resolver = app.getContentResolver();
                if (code == SAVE) {
                    if (bytes == null) {
                        throw new IOException();
                    }
                    try (OutputStream stream = resolver.openOutputStream(uri, "wt")) {
                        if (stream == null) {
                            throw new IOException();
                        }
                        stream.write(bytes);
                    }
                    app.documentResult(23, "");
                } else if (code == TREE) {
                    Project project = new Project(resolver, uri);
                    project.walk(DocumentsContract.getTreeDocumentId(uri), "", 0);
                    app.documentBytes(
                            project.files.toString().getBytes(StandardCharsets.UTF_8),
                            true);
                } else {
                    app.documentBytes(read(resolver, uri, LIMIT), false);
                }
            } catch (TooLarge e) {
                app.documentResult(22, "Import limit is 10 MiB, 2,000 entries, and 40 folder levels.");
            } catch (Exception e) {
                String message = code == SAVE
                        ? "Failed to save export file."
                        : "Failed to read document. Ensure the file is valid UTF-8 and accessible.";
                app.documentResult(22, message);
            }
        }, "reqkit-storage").start();
    }

    private static final class TooLarge extends IOException {}

    private static byte[] read(ContentResolver resolver, Uri uri, int budget) throws IOException {
        try (InputStream in = resolver.openInputStream(uri)) {
            if (in == null) {
                throw new IOException();
            }
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] chunk = new byte[32768];
            for (int n; (n = in.read(chunk)) != -1; ) {
                if (n + out.size() > budget) {
                    throw new TooLarge();
                }
                out.write(chunk, 0, n);
            }
            return out.toByteArray();
        }
    }

    private static final class Project {
        final JSONObject files = new JSONObject();
        final ContentResolver resolver;
        final Uri tree;
        int remaining = LIMIT;
        int entries = 0;

        Project(ContentResolver resolver, Uri tree) {
            this.resolver = resolver;
            this.tree = tree;
        }

        void walk(String parent, String prefix, int depth) throws Exception {
            if (depth > 40) {
                throw new TooLarge();
            }
            Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parent);
            String[] cols = {
                Document.COLUMN_DOCUMENT_ID,
                Document.COLUMN_DISPLAY_NAME,
                Document.COLUMN_MIME_TYPE
            };
            try (Cursor cursor = resolver.query(children, cols, null, null, null)) {
                if (cursor == null) {
                    throw new IOException();
                }
                while (cursor.moveToNext()) {
                    if (++entries > 2000) {
                        throw new TooLarge();
                    }
                    String id = cursor.getString(0);
                    String name = cursor.getString(1);
                    if (name == null
                            || name.contains("/")
                            || name.contains("\\")
                            || name.startsWith(".")
                            || name.equals("node_modules")) {
                        continue;
                    }
                    String path = prefix + name;
                    if (Document.MIME_TYPE_DIR.equals(cursor.getString(2))) {
                        walk(id, path + "/", depth + 1);
                        continue;
                    }
                    String lower = name.toLowerCase(Locale.ROOT);
                    if (!lower.equals("bruno.json")
                            && !lower.endsWith(".bru")
                            && !lower.endsWith(".yaml")
                            && !lower.endsWith(".yml")) {
                        continue;
                    }
                    byte[] data = read(
                            resolver,
                            DocumentsContract.buildDocumentUriUsingTree(tree, id),
                            remaining);
                    remaining -= data.length;
                    String text = StandardCharsets.UTF_8.newDecoder()
                            .decode(ByteBuffer.wrap(data))
                            .toString();
                    files.put(path, text);
                }
            }
        }
    }
}
