package dev.vinrul.reqkit;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentResolver;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Insets;
import android.graphics.Typeface;
import android.net.Uri;
import android.opengl.GLSurfaceView;
import android.os.Build;
import android.os.Bundle;
import android.os.PersistableBundle;
import android.provider.OpenableColumns;
import android.text.InputType;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.WindowInsets;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import javax.microedition.khronos.egl.EGLConfig;
import javax.microedition.khronos.opengles.GL10;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

public final class MainActivity extends Activity {
    static {
        System.loadLibrary("reqkit");
    }

    private static final int PICK_FILE = 902;
    private static final int MAX_BYTES = 10 * 1024 * 1024;

    static native String init(String path);
    static native int draw(int w, int h, float density);
    static native void input(int kind, float x, float y, String value);
    static native String clipboard();
    static native String editor();
    static native String formatJson(String raw);
    static native void picked(String name, String mime, byte[] bytes);
    static native void destroy();

    private native void writeDocument();
    private static native void readDocument(byte[] data, boolean folder);

    private final Documents documents = new Documents(this);
    private CanvasView canvas;
    private FrameLayout holder;
    private LinearLayout overlay;

    // Called on the graphics thread by the JNI export bridge.
    @SuppressWarnings("unused")
    private void chooseDestination(String name, byte[] bytes) {
        runOnUiThread(() -> documents.save(name, bytes));
    }

    void documentResult(int status, String text) {
        if (!isDestroyed()) {
            canvas.emit(status, text);
        }
    }

    void documentBytes(byte[] data, boolean folder) {
        if (isDestroyed()) {
            return;
        }
        canvas.queueEvent(() -> readDocument(data, folder));
        canvas.requestRender();
    }

    private void finishPick(String name, String mime, byte[] bytes) {
        if (isDestroyed()) {
            return;
        }
        canvas.queueEvent(() -> picked(name, mime, bytes));
        canvas.requestRender();
    }

    private void chooseFile() {
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("*/*");
        try {
            startActivityForResult(intent, PICK_FILE);
        } catch (ActivityNotFoundException e) {
            finishPick("Pemilih file tidak tersedia.", null, null);
        }
    }

    @Override
    protected void onActivityResult(int code, int result, Intent intent) {
        super.onActivityResult(code, result, intent);
        if (code != PICK_FILE) {
            documents.result(code, result, intent);
            return;
        }
        Uri uri = intent == null ? null : intent.getData();
        if (result != RESULT_OK || uri == null) {
            finishPick(null, null, null);
            return;
        }
        if (!"content".equals(uri.getScheme())) {
            finishPick("Sumber file tidak didukung.", null, null);
            return;
        }
        new Thread(() -> {
            ContentResolver resolver = getContentResolver();
            try {
                String name = "file";
                String key = OpenableColumns.DISPLAY_NAME;
                try (Cursor cursor = resolver.query(uri, new String[] { key }, null, null, null)) {
                    if (cursor != null && cursor.moveToFirst() && !cursor.isNull(0)) {
                        name = cursor.getString(0);
                    }
                }
                String type = resolver.getType(uri);
                try (InputStream stream = resolver.openInputStream(uri)) {
                    if (stream == null) {
                        throw new IOException();
                    }
                    ByteArrayOutputStream out = new ByteArrayOutputStream();
                    byte[] chunk = new byte[32768];
                    for (int n; (n = stream.read(chunk)) != -1; ) {
                        if (out.size() + n > MAX_BYTES) {
                            finishPick("Ukuran file melebihi 10 MiB.", null, null);
                            return;
                        }
                        out.write(chunk, 0, n);
                    }
                    finishPick(name, type == null ? "application/octet-stream" : type, out.toByteArray());
                }
            } catch (IOException | RuntimeException e) {
                finishPick("File tidak bisa dibaca. Silakan pilih ulang.", null, null);
            }
        }, "reqkit-document").start();
    }

    @Override
    public void onCreate(Bundle state) {
        super.onCreate(state);
        if (Build.VERSION.SDK_INT >= 30) {
            getWindow().setDecorFitsSystemWindows(false);
        }
        holder = new FrameLayout(this);
        holder.setOnApplyWindowInsetsListener((view, insets) -> {
            if (Build.VERSION.SDK_INT >= 30) {
                Insets bars = insets.getInsets(
                        WindowInsets.Type.systemBars()
                                | WindowInsets.Type.ime()
                                | WindowInsets.Type.displayCutout());
                view.setPadding(bars.left, bars.top, bars.right, bars.bottom);
                return WindowInsets.CONSUMED;
            }
            view.setPadding(
                    insets.getSystemWindowInsetLeft(),
                    insets.getSystemWindowInsetTop(),
                    insets.getSystemWindowInsetRight(),
                    insets.getSystemWindowInsetBottom());
            return insets.consumeSystemWindowInsets();
        });
        canvas = new CanvasView();
        holder.addView(canvas);
        setContentView(holder);
        canvas.requestFocus();
    }

    @Override
    public void onPause() {
        canvas.onPause();
        super.onPause();
    }

    @Override
    public void onResume() {
        super.onResume();
        canvas.onResume();
    }

    @Override
    public void onDestroy() {
        canvas.queueEvent(MainActivity::destroy);
        super.onDestroy();
    }

    private final class CanvasView extends GLSurfaceView implements GLSurfaceView.Renderer {
        final float scale = getResources().getDisplayMetrics().density;
        final ClipboardManager clip = getSystemService(ClipboardManager.class);
        final InputMethodManager keyboard = getSystemService(InputMethodManager.class);
        int width;
        int height;
        boolean ready = false;

        CanvasView() {
            super(MainActivity.this);
            setEGLContextClientVersion(3);
            setPreserveEGLContextOnPause(true);
            setFocusableInTouchMode(true);
            setRenderer(this);
            setRenderMode(RENDERMODE_WHEN_DIRTY);
        }

        @Override
        public void onSurfaceCreated(GL10 gl, EGLConfig cfg) {
            String error = init(getFilesDir().getAbsolutePath() + "/workspace");
            ready = error == null;
            if (!ready) {
                post(() -> Toast.makeText(getContext(), error, Toast.LENGTH_LONG).show());
            }
        }

        @Override
        public void onSurfaceChanged(GL10 gl, int w, int h) {
            width = w;
            height = h;
        }

        @Override
        public void onDrawFrame(GL10 gl) {
            if (!ready) {
                return;
            }
            int flags = MainActivity.draw(width, height, scale);
            if ((flags & 64) != 0) {
                post(() -> documents.open(false));
            }
            if ((flags & 128) != 0) {
                post(() -> documents.open(true));
            }
            if ((flags & 256) != 0) {
                writeDocument();
            }
            if ((flags & 32) != 0) {
                post(MainActivity.this::chooseFile);
            }
            if ((flags & 16) != 0) {
                String json = editor();
                if (json != null) {
                    post(() -> openEditor(json));
                }
            }
            if ((flags & 2) != 0) {
                String text = clipboard();
                if (text != null) {
                    post(() -> clip.setPrimaryClip(ClipData.newPlainText("ReqKit", text)));
                }
            }
            if ((flags & 4) != 0) {
                post(() -> paste(7));
            }
            if ((flags & 8) != 0) {
                postDelayed(this::requestRender, 25);
            }
        }

        void paste(int kind) {
            ClipData data = clip.getPrimaryClip();
            if (data != null && data.getItemCount() > 0 && data.getItemAt(0).getText() != null) {
                emit(kind, data.getItemAt(0).getText().toString());
            }
        }

        void emit(int kind, String text) {
            queueEvent(() -> input(kind, 0, 0, text));
            requestRender();
        }

        @Override
        public boolean onTouchEvent(MotionEvent event) {
            int action = event.getActionMasked();
            int kind = action == MotionEvent.ACTION_DOWN ? 0
                    : action == MotionEvent.ACTION_MOVE ? 1 : 2;
            if (action == MotionEvent.ACTION_POINTER_DOWN || action == MotionEvent.ACTION_POINTER_UP) {
                return true;
            }
            float x = event.getX() / scale;
            float y = event.getY() / scale;
            queueEvent(() -> input(kind, x, y, null));
            requestRender();
            return true;
        }
    }

    private void addActionButton(LinearLayout bar, String label, Runnable task) {
        Button button = new Button(this);
        button.setText(label);
        button.setAllCaps(false);
        button.setMinWidth(0);
        button.setMinimumWidth(0);
        button.setOnClickListener(v -> task.run());
        bar.addView(button);
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (overlay == null && event.isCtrlPressed()) {
            int kind = 0;
            switch (event.getKeyCode()) {
                case KeyEvent.KEYCODE_K:
                case KeyEvent.KEYCODE_P:
                    kind = 25;
                    break;
                case KeyEvent.KEYCODE_Z:
                    kind = event.isShiftPressed() ? 27 : 26;
                    break;
                case KeyEvent.KEYCODE_Y:
                    kind = 27;
                    break;
                default:
                    break;
            }
            if (kind != 0) {
                if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0) {
                    canvas.emit(kind, "");
                }
                return true;
            }
        }
        return super.dispatchKeyEvent(event);
    }

    @Override
    public void onBackPressed() {
        if (overlay != null) {
            closeEditor();
        } else {
            super.onBackPressed();
        }
    }

    private void closeEditor() {
        canvas.keyboard.hideSoftInputFromWindow(holder.getWindowToken(), 0);
        holder.removeView(overlay);
        overlay = null;
        canvas.requestFocus();
    }

    private void openEditor(String json) {
        if (overlay != null || isDestroyed()) {
            return;
        }
        JSONObject data;
        try {
            data = new JSONObject(json);
        } catch (JSONException e) {
            return;
        }

        boolean multi = data.optBoolean("multiline");
        boolean secret = data.optBoolean("password");
        overlay = new LinearLayout(this);
        overlay.setOrientation(LinearLayout.VERTICAL);
        JSONArray palette = data.optJSONArray("colors");
        int bg = palette.optInt(0);
        int fg = palette.optInt(1);
        overlay.setBackgroundColor(bg);
        overlay.setClickable(true);
        int pad = (int) (12 * canvas.scale);
        overlay.setPadding(pad, 0, pad, 0);

        LinearLayout bar = new LinearLayout(this);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        boolean isJson = multi && data.optString("hint").contains("JSON");
        EditText field = isJson ? new JsonEditor(this) : new EditText(this);
        field.setTextColor(fg);
        field.setHintTextColor(palette.optInt(2));
        if (isJson) {
            ((JsonEditor) field).setPalette(palette);
        }
        field.setSingleLine(!multi);
        field.setInputType(
                InputType.TYPE_CLASS_TEXT
                        | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                        | (multi ? InputType.TYPE_TEXT_FLAG_MULTI_LINE : 0)
                        | (secret ? InputType.TYPE_TEXT_VARIATION_PASSWORD : 0));
        field.setImeOptions(
                EditorInfo.IME_FLAG_NO_EXTRACT_UI
                        | EditorInfo.IME_FLAG_NO_FULLSCREEN
                        | (multi ? EditorInfo.IME_ACTION_NONE : EditorInfo.IME_ACTION_DONE));
        field.setGravity(Gravity.TOP | Gravity.START);
        field.setTextSize(17);
        field.setTypeface(Typeface.MONOSPACE);
        field.setHint(data.optString("hint"));
        field.setText(data.optString("value"));
        field.setSelection(field.length());
        field.setVerticalScrollBarEnabled(multi);
        if (isJson) {
            ((JsonEditor) field).updateGutter();
        } else {
            field.setPadding(pad, pad, pad, pad);
        }

        Runnable apply = () -> {
            canvas.emit(20, field.getText().toString());
            closeEditor();
        };

        addActionButton(bar, "Undo", () -> field.onTextContextMenuItem(android.R.id.undo));
        addActionButton(bar, "Redo", () -> field.onTextContextMenuItem(android.R.id.redo));
        addActionButton(bar, "Pilih semua", field::selectAll);
        addActionButton(bar, "Salin", () -> {
            int a = field.getSelectionStart();
            int b = field.getSelectionEnd();
            if (a == b) {
                a = 0;
                b = field.length();
            }
            if (a == b) {
                return;
            }
            if (Math.abs(b - a) > 300000) {
                Toast.makeText(this, "Pilih bagian lebih kecil untuk disalin.", Toast.LENGTH_SHORT).show();
                return;
            }
            String value = field.getText().subSequence(Math.min(a, b), Math.max(a, b)).toString();
            ClipData clipData = ClipData.newPlainText("ReqKit", value);
            if (secret) {
                PersistableBundle extras = new PersistableBundle();
                extras.putBoolean("android.content.extra.IS_SENSITIVE", true);
                clipData.getDescription().setExtras(extras);
            }
            canvas.clip.setPrimaryClip(clipData);
            if (Build.VERSION.SDK_INT < 33) {
                Toast.makeText(this, "Disalin", Toast.LENGTH_SHORT).show();
            }
        });
        addActionButton(bar, "Tempel", () -> field.onTextContextMenuItem(android.R.id.pasteAsPlainText));

        if (isJson) {
            addActionButton(bar, "Rapikan", () -> {
                String original = field.getText().toString();
                new Thread(() -> {
                    String formatted = formatJson(original);
                    runOnUiThread(() -> {
                        if (!field.isAttachedToWindow() || !original.contentEquals(field.getText())) {
                            return;
                        }
                        if (formatted == null || formatted.startsWith("!")) {
                            String msg = formatted == null ? "Format JSON gagal" : formatted.substring(1);
                            Toast.makeText(this, msg, Toast.LENGTH_LONG).show();
                            return;
                        }
                        if (!original.equals(formatted)) {
                            boolean atEnd = field.getSelectionEnd() == field.length();
                            field.getText().replace(0, field.length(), formatted);
                            field.setSelection(atEnd ? field.length() : 0);
                        }
                        field.requestFocus();
                        field.post(() -> field.bringPointIntoView(field.getSelectionEnd()));
                    });
                }, "reqkit-json").start();
            });
        }

        TextView title = new TextView(this);
        title.setTextColor(fg);
        title.setSingleLine();
        title.setEllipsize(TextUtils.TruncateAt.END);
        title.setGravity(Gravity.CENTER);
        title.setText(data.optString("hint").split("\n")[0]);
        bar.addView(title, new LinearLayout.LayoutParams(0, -2, 1));

        addActionButton(bar, "Batal", this::closeEditor);
        addActionButton(bar, "Selesai", apply);

        HorizontalScrollView actions = new HorizontalScrollView(this);
        actions.setFillViewport(true);
        actions.addView(bar, -2, -2);
        overlay.addView(actions, -1, -2);
        overlay.addView(field, new LinearLayout.LayoutParams(-1, multi ? 0 : -2, multi ? 1 : 0));

        field.setOnEditorActionListener((v, actionId, event) -> {
            if (!multi && actionId == EditorInfo.IME_ACTION_DONE) {
                apply.run();
                return true;
            }
            return false;
        });
        field.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> {
            if (b - t != ob - ot) {
                field.post(() -> field.bringPointIntoView(field.getSelectionEnd()));
            }
        });

        holder.addView(overlay, -1, -1);
        field.requestFocus();
        field.post(() -> canvas.keyboard.showSoftInput(field, 0));
    }
}
