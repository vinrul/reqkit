package dev.vinrul.reqkit;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Typeface;
import android.text.Editable;
import android.text.Layout;
import android.text.Spanned;
import android.text.TextWatcher;
import android.text.style.ForegroundColorSpan;
import android.widget.EditText;
import java.util.Arrays;
import org.json.JSONArray;

// Android owns selection, scrolling, composing text, and the cursor. Only the
// visible viewport receives colour spans. Wrapped lines share a line number.
final class JsonEditor extends EditText {
    private final Paint numbers = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final float density;
    private int[] starts = new int[64];
    private int count = 1;
    private final Runnable refresh = this::highlight;

    private int keyColor;
    private int stringColor;
    private int numberColor;
    private int literalColor;

    private static final class Token extends ForegroundColorSpan {
        Token(int color) {
            super(color);
        }
    }

    JsonEditor(Context context) {
        super(context);
        density = getResources().getDisplayMetrics().density;
        numbers.setTypeface(Typeface.MONOSPACE);
        numbers.setTextAlign(Paint.Align.RIGHT);
        numbers.setTextSize(13 * getResources().getDisplayMetrics().scaledDensity);
        numbers.setColor(0xff9297af);
        addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence s, int start, int n, int after) {}

            @Override
            public void onTextChanged(CharSequence s, int start, int before, int after) {}

            @Override
            public void afterTextChanged(Editable s) {
                count = 1;
                for (int i = 0; i < s.length(); i++) {
                    if (s.charAt(i) == '\n') {
                        if (count == starts.length) {
                            starts = Arrays.copyOf(starts, 2 * count);
                        }
                        starts[count++] = i + 1;
                    }
                }
                updateGutter();
                schedule();
            }
        });
    }

    void setPalette(JSONArray colors) {
        numbers.setColor(colors.optInt(2));
        keyColor = colors.optInt(3);
        stringColor = colors.optInt(4);
        numberColor = colors.optInt(5);
        literalColor = colors.optInt(6);
    }

    void updateGutter() {
        int digits = Math.max(2, String.valueOf(count).length());
        int margin = (int) (numbers.measureText("0") * digits + 26 * density);
        int pad = (int) (12 * density);
        if (getPaddingLeft() != margin) {
            setPadding(margin, pad, pad, pad);
        }
    }

    private void schedule() {
        if (refresh == null) {
            return;
        }
        removeCallbacks(refresh);
        postDelayed(refresh, 65);
    }

    @Override
    protected void onScrollChanged(int x, int y, int oldX, int oldY) {
        super.onScrollChanged(x, y, oldX, oldY);
        schedule();
    }

    @Override
    protected void onSizeChanged(int w, int h, int oldW, int oldH) {
        super.onSizeChanged(w, h, oldW, oldH);
        schedule();
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        Layout layout = getLayout();
        if (layout == null) {
            return;
        }
        int first = layout.getLineForVertical(Math.max(0, getScrollY() - getTotalPaddingTop()));
        int last = layout.getLineForVertical(getScrollY() + getHeight());
        int x = getScrollX() + getPaddingLeft();
        for (int i = first; i <= last; i++) {
            int line = Arrays.binarySearch(starts, 0, count, layout.getLineStart(i));
            if (line >= 0) {
                canvas.drawText(
                        String.valueOf(line + 1),
                        x - 15 * density,
                        getTotalPaddingTop() + layout.getLineBaseline(i),
                        numbers);
            }
        }
        canvas.drawLine(
                x - 7 * density,
                getScrollY(),
                x - 7 * density,
                getScrollY() + getHeight(),
                numbers);
    }

    private void highlight() {
        Layout layout = getLayout();
        if (layout == null || !isAttachedToWindow()) {
            return;
        }
        Editable s = getText();
        for (Token span : s.getSpans(0, s.length(), Token.class)) {
            s.removeSpan(span);
        }
        int first = Math.max(0, layout.getLineForVertical(getScrollY()) - 4);
        int last = Math.min(
                layout.getLineCount() - 1,
                layout.getLineForVertical(getScrollY() + getHeight()) + 4);
        int i = layout.getLineStart(first);
        int end = Math.min(s.length(), Math.min(layout.getLineEnd(last), i + 16384));
        int line = Arrays.binarySearch(starts, 0, count, i);
        int from = starts[line >= 0 ? line : -line - 2];

        boolean quoted = false;
        boolean escape = false;
        for (int j = from; j < i; j++) {
            char c = s.charAt(j);
            if (escape) {
                escape = false;
            } else if (c == '\\' && quoted) {
                escape = true;
            } else if (c == '"') {
                quoted = !quoted;
            }
        }

        int tokens = 0;
        while (i < end && tokens < 1200) {
            int begin = i;
            char c = s.charAt(i++);
            int color;
            if (quoted || c == '"') {
                if (!quoted) {
                    quoted = true;
                } else if (escape) {
                    escape = false;
                } else if (c == '\\') {
                    escape = true;
                } else if (c == '"') {
                    quoted = false;
                }
                while (quoted && i < end) {
                    char v = s.charAt(i++);
                    if (escape) {
                        escape = false;
                    } else if (v == '\\') {
                        escape = true;
                    } else if (v == '"' || v == '\n') {
                        quoted = false;
                    }
                }
                int next = i;
                while (next < end && Character.isWhitespace(s.charAt(next))) {
                    next++;
                }
                color = next < end && s.charAt(next) == ':' ? keyColor : stringColor;
            } else if (c == '-' || Character.isDigit(c)) {
                while (i < end && "0123456789.eE+-".indexOf(s.charAt(i)) >= 0) {
                    i++;
                }
                color = numberColor;
            } else if (Character.isLetter(c)) {
                while (i < end && Character.isLetter(s.charAt(i))) {
                    i++;
                }
                color = literalColor;
            } else {
                continue;
            }
            s.setSpan(new Token(color), begin, i, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            tokens++;
        }
    }
}
