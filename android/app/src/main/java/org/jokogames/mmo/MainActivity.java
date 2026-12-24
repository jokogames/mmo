package org.jokogames.mmo;

import android.app.AlertDialog;
import android.os.Bundle;
import android.text.InputFilter;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;

import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;

import com.google.androidgamesdk.GameActivity;

import java.util.Locale;

/**
 * The game, full screen: GameActivity hands its surface and its input to the native library
 * (android_main in android/src/lib.rs), which runs the same game as the desktop program.
 */
public class MainActivity extends GameActivity {
    static {
        System.loadLibrary("mmo_android");
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        // Contemplation is not a reason for the screen to go dark.
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        hideSystemBars();
    }

    /** The phone's language, read by the game (crates/client/src/phone.rs). */
    public String language() {
        return Locale.getDefault().toLanguageTag();
    }

    /** What was written, until the game takes it. */
    private volatile String written;

    /** Read by the game: what was written since it last asked, or null. */
    public String takeText() {
        String text = written;
        written = null;
        return text;
    }

    /** Asked for by the game: a line to write, with the phone's own keyboard. */
    public void askText(String title, String text, int longest) {
        runOnUiThread(() -> {
            EditText field = new EditText(this);
            field.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
            field.setImeOptions(EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_EXTRACT_UI);
            field.setFilters(new InputFilter[] {new InputFilter.LengthFilter(longest)});
            field.setText(text);
            field.selectAll();
            AlertDialog dialog = new AlertDialog.Builder(this)
                    .setTitle(title)
                    .setView(field)
                    .setPositiveButton(android.R.string.ok,
                            (d, which) -> written = field.getText().toString())
                    .setNegativeButton(android.R.string.cancel, null)
                    .setOnDismissListener(d -> hideSystemBars())
                    .create();
            field.setOnEditorActionListener((view, action, event) -> {
                written = field.getText().toString();
                dialog.dismiss();
                return true;
            });
            dialog.getWindow().setSoftInputMode(
                    WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
            dialog.show();
            field.requestFocus();
        });
    }

    /**
     * Back is Escape to the game: it opens the menu, or closes what is open, where Android would
     * have closed the app on a thumb brushing the edge of the screen.
     */
    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (event.getKeyCode() != KeyEvent.KEYCODE_BACK) {
            return super.dispatchKeyEvent(event);
        }
        super.dispatchKeyEvent(new KeyEvent(
                event.getDownTime(), event.getEventTime(), event.getAction(),
                KeyEvent.KEYCODE_ESCAPE, event.getRepeatCount(), event.getMetaState(),
                event.getDeviceId(), event.getScanCode(), event.getFlags(), event.getSource()));
        return true;
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            hideSystemBars();
        }
    }

    /** The status and navigation bars out of the way, a swipe from the edge bringing them back. */
    private void hideSystemBars() {
        View decor = getWindow().getDecorView();
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        WindowInsetsControllerCompat controller = WindowCompat.getInsetsController(getWindow(), decor);
        controller.hide(WindowInsetsCompat.Type.systemBars());
        controller.setSystemBarsBehavior(
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
    }
}
