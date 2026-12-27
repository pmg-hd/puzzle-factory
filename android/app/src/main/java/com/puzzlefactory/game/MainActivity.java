package com.puzzlefactory.game;

import android.app.GameManager;
import android.content.Context;
import android.hardware.display.DisplayManager;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.view.Choreographer;
import android.view.WindowManager;
import org.libsdl.app.SDLActivity;

/** SDL loads libSDL3.so and libmain.so, then calls the Rust SDL_main. */
public class MainActivity extends SDLActivity implements DisplayManager.DisplayListener {
    /** Messages of the game, see src/app.rs: the wanted refresh rate, 0 for the best one. */
    private static final int DISPLAY_RATE = COMMAND_USER;

    /** The game wants to know when the display takes over a picture. */
    private static final int BEAT = COMMAND_USER + 1;

    private DisplayManager displays;
    private float refresh;
    private int mode;
    private int heat;

    @Override
    protected String[] getLibraries() {
        return new String[] {"SDL3", "main"};
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (mBrokenLibraries) {
            return;
        }
        displays = (DisplayManager) getSystemService(Context.DISPLAY_SERVICE);
        displays.registerDisplayListener(this, null);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            PowerManager power = (PowerManager) getSystemService(Context.POWER_SERVICE);
            heat = power.getCurrentThermalStatus();
            power.addThermalStatusListener(status -> {
                heat = status;
                tell();
            });
        }
        tell();
    }

    /** The player may have chosen another mode for the game meanwhile. */
    @Override
    protected void onResume() {
        super.onResume();
        if (mBrokenLibraries) {
            return;
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            GameManager games = getSystemService(GameManager.class);
            mode = games == null ? 0 : games.getGameMode();
        }
        tell();
    }

    /**
     * SDL passes on every one of these, also when the player only looks at another app for a moment. The game would then render its music
     * again each time it comes back.
     */
    @Override
    public void onTrimMemory(int level) {
        if (level != TRIM_MEMORY_UI_HIDDEN && level != TRIM_MEMORY_BACKGROUND) {
            super.onTrimMemory(level);
        }
    }

    /** New versions of Android tell only this when memory is really short. */
    @Override
    public void onLowMemory() {
        super.onLowMemory();
        if (!mBrokenLibraries) {
            nativeLowMemory();
        }
    }

    private void tell() {
        refresh = getWindowManager().getDefaultDisplay().getRefreshRate();
        phoneChanged(refresh, mode, heat);
    }

    @Override
    public void onDisplayChanged(int display) {
        tell();
    }

    @Override
    public void onDisplayAdded(int display) {}

    @Override
    public void onDisplayRemoved(int display) {}

    @Override
    protected boolean onUnhandledMessage(int command, Object param) {
        if (command == DISPLAY_RATE) {
            WindowManager.LayoutParams window = getWindow().getAttributes();
            window.preferredRefreshRate = (Integer) param;
            getWindow().setAttributes(window);
            return true;
        }
        if (command == BEAT) {
            Choreographer.getInstance().postFrameCallback(time -> beat(System.nanoTime() - time, refresh));
            return true;
        }
        return super.onUnhandledMessage(command, param);
    }

    /** What the phone is like: pictures per second, game mode and thermal status in the numbers of Android. */
    private static native void phoneChanged(float refresh, int mode, int heat);

    /** The display took over a picture `age` nanoseconds ago. */
    private static native void beat(long age, float refresh);

    /**
     * SDL waits one second for the game and then frees things that the game may still be using: a crash while closing. It also refuses to
     * start twice in one process. The game saves when it leaves the screen, so the process can simply end here and the next start is clean.
     */
    @Override
    protected void onDestroy() {
        Runtime.getRuntime().halt(0);
        super.onDestroy();
    }
}
