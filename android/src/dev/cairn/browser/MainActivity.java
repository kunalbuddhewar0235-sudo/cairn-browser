package dev.cairn.browser;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Rect;
import android.net.Uri;
import android.net.http.SslError;
import android.os.Build;
import android.os.Bundle;
import android.os.Message;
import android.os.SystemClock;
import android.util.DisplayMetrics;
import android.view.Display;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.SslErrorHandler;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.Toast;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;
import java.io.ByteArrayInputStream;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicLong;
import org.json.JSONArray;
import org.json.JSONObject;

public class MainActivity extends Activity {
    static {
        System.loadLibrary("cairn_core");
    }

    private static native String nativeInit(String dataDir);
    private static native String nativeHandleIpc(String msgJson);
    private static native String nativeStateJson();
    private static native boolean nativeShouldBlockUrl(String url, String pageHost);
    private static native boolean nativeShouldBlockMainFrame(String url);
    private static native long nativeBlockedCount();
    private static native String nativeCheckUrlSafety(String url);
    private static native String nativeCosmeticCssForHost(String host);
    private static native void nativeOnNavigated(long tabId, String url);
    private static native void nativeOnTitle(long tabId, String title);
    private static native String nativeSyncAdblock();
    private static native String nativeAddGame(String url, String title, String category);
    private static native String nativeCrawl(String url);
    private static native String nativeSeedDemo();
    private static native String nativeLiveSearch(String query, long seq);
    private static native void nativeSaveAll();

    private final ExecutorService ioExecutor = Executors.newSingleThreadExecutor();
    private final ConcurrentHashMap<Long, String> tabHosts = new ConcurrentHashMap<>();
    private final AtomicLong lastBadgePushMs = new AtomicLong(0);
    private final AtomicLong latestSearchSeq = new AtomicLong(0);

    private FrameLayout root;
    private FrameLayout contentContainer;
    private FrameLayout fullscreenContainer;
    private View progressBar;
    private WebView shellView;
    private final Map<Long, WebView> tabViews = new HashMap<>();
    private final Map<Long, Boolean> tabPrivate = new HashMap<>();

    private View customFullscreenView = null;
    private WebChromeClient.CustomViewCallback customViewCallback = null;
    private OnBackInvokedCallback backInvokedCallback = null;

    private boolean showWeb = false;
    private boolean isFullscreen = false;
    private boolean wasFullscreenActive = false;
    private boolean tabDrawerOpen = false;
    private boolean suggestOpen = false;
    private boolean sheetOpen = false;
    private boolean gameModeOpen = false;
    private volatile boolean hasSearchResults = false;
    private boolean antiFingerprint = true;
    private long activeTabId = 1;
    private String currentTheme = "dark";
    private float density = 1.0f;
    private int imeBottomPx = 0;
    private int navBottomPx = 0;
    private int statusTopPx = 0;

    @SuppressLint({"SetJavaScriptEnabled", "AddJavascriptInterface"})
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        requestHighRefreshRate();
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams lp = getWindow().getAttributes();
            lp.layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            getWindow().setAttributes(lp);
        }

        DisplayMetrics dm = getResources().getDisplayMetrics();
        density = dm.density;

        root = new FrameLayout(this);
        root.setBackgroundColor(Color.BLACK);

        contentContainer = new FrameLayout(this);
        contentContainer.setBackgroundColor(Color.BLACK);
        root.addView(contentContainer, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
        ));

        progressBar = new View(this);
        progressBar.setBackgroundColor(Color.parseColor("#34d399"));
        progressBar.setPivotX(0f);
        progressBar.setScaleX(0f);
        progressBar.setVisibility(View.GONE);
        FrameLayout.LayoutParams pbLp = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                Math.max(2, dp(2))
        );
        pbLp.gravity = Gravity.TOP;
        root.addView(progressBar, pbLp);

        shellView = new WebView(this);
        shellView.setBackgroundColor(Color.BLACK);
        configureShellWebView(shellView);
        root.addView(shellView, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
        ));

        fullscreenContainer = new FrameLayout(this);
        fullscreenContainer.setBackgroundColor(Color.BLACK);
        fullscreenContainer.setVisibility(View.GONE);
        attachFullscreenSwipeExit(fullscreenContainer);
        root.addView(fullscreenContainer, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
        ));

        setContentView(root);
        applyThemeBars("dark");
        installImeInsetsListener();
        registerPredictiveBack();

        String shellHtml = nativeInit(getFilesDir().getAbsolutePath());
        String bridgeShim = "<script>"
                + "document.documentElement.classList.add('android-host');"
                + "window.addEventListener('DOMContentLoaded',function(){document.body&&document.body.classList.add('android-host');});"
                + "window.ipc={postMessage:function(s){if(window.CairnBridge){window.CairnBridge.postMessage(String(s));}}};"
                + "</script>";
        String patched = shellHtml.replace("<script>", bridgeShim + "<script>");
        shellView.loadDataWithBaseURL("https://cairn.local/", patched, "text/html", "utf-8", null);
    }

    private void registerPredictiveBack() {
        if (Build.VERSION.SDK_INT >= 33) {
            backInvokedCallback = this::handleBackAction;
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                    backInvokedCallback
            );
        }
    }

    private void installImeInsetsListener() {
        if (Build.VERSION.SDK_INT >= 30) {
            root.setOnApplyWindowInsetsListener((v, insets) -> {
                Insets ime = insets.getInsets(WindowInsets.Type.ime());
                Insets bars = insets.getInsets(
                        WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout()
                );
                imeBottomPx = ime.bottom;
                navBottomPx = bars.bottom;
                statusTopPx = bars.top;
                updateRootPadding();
                return insets;
            });
        } else {
            root.getViewTreeObserver().addOnGlobalLayoutListener(() -> {
                Rect r = new Rect();
                root.getWindowVisibleDisplayFrame(r);
                int screenH = root.getRootView().getHeight();
                int keypadH = screenH - r.bottom;
                int next = keypadH > screenH * 0.15 ? keypadH : 0;
                if (next != imeBottomPx) {
                    imeBottomPx = next;
                    updateRootPadding();
                }
            });
        }
    }

    private void updateRootPadding() {
        boolean fsActive = (isFullscreen && showWeb) || customFullscreenView != null;
        int top = fsActive ? 0 : statusTopPx;
        int bottom = fsActive ? 0 : Math.max(imeBottomPx, navBottomPx);
        root.setPadding(0, top, 0, bottom);
        root.requestLayout();
    }

    private void requestHighRefreshRate() {
        try {
            Window w = getWindow();
            WindowManager.LayoutParams lp = w.getAttributes();
            Display display = (Build.VERSION.SDK_INT >= 30)
                    ? getDisplay()
                    : getWindowManager().getDefaultDisplay();
            if (display == null) {
                return;
            }
            Display.Mode current = display.getMode();
            Display.Mode best = current;
            for (Display.Mode m : display.getSupportedModes()) {
                if (m.getPhysicalWidth() == current.getPhysicalWidth()
                        && m.getPhysicalHeight() == current.getPhysicalHeight()
                        && m.getRefreshRate() > best.getRefreshRate()) {
                    best = m;
                }
            }
            if (best != current) {
                lp.preferredDisplayModeId = best.getModeId();
                w.setAttributes(lp);
            }
        } catch (Throwable ignored) {
        }
    }

    @SuppressLint({"SetJavaScriptEnabled", "AddJavascriptInterface"})
    private void configureShellWebView(WebView wv) {
        WebSettings s = wv.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setDatabaseEnabled(true);
        s.setUseWideViewPort(true);
        s.setLoadWithOverviewMode(true);
        s.setSupportZoom(false);
        s.setTextZoom(100);
        wv.setLayerType(View.LAYER_TYPE_HARDWARE, null);
        wv.addJavascriptInterface(new CairnJsBridge(), "CairnBridge");
        wv.setWebViewClient(new WebViewClient() {
            @Override
            public void onPageFinished(WebView view, String url) {
                evalShell("document.documentElement.classList.add('android-host');"
                        + "document.body&&document.body.classList.add('android-host');"
                        + "window.ipc={postMessage:function(s){window.CairnBridge&&window.CairnBridge.postMessage(String(s));}};");
            }
        });
    }

    private class CairnJsBridge {
        @JavascriptInterface
        public void postMessage(final String rawJson) {
            runOnUiThread(() -> handleRustOps(nativeHandleIpc(rawJson)));
        }

        @JavascriptInterface
        public void setHasResults(final boolean value) {
            hasSearchResults = value;
        }
    }

    private void handleRustOps(String opsJson) {
        try {
            JSONArray ops = new JSONArray(opsJson);
            for (int i = 0; i < ops.length(); i++) {
                JSONObject op = ops.getJSONObject(i);
                String kind = op.optString("op", "");
                switch (kind) {
                    case "state":
                        evalShell("window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__(" + op.getJSONObject("data").toString() + ");");
                        break;
                    case "search_results":
                        evalShell("window.__CAIRN_SEARCH_RESULTS__ && window.__CAIRN_SEARCH_RESULTS__(" + op.getJSONObject("data").toString() + ");");
                        break;
                    case "suggest":
                        evalShell("window.__CAIRN_SUGGEST__ && window.__CAIRN_SUGGEST__(" + op.getJSONObject("data").toString() + ");");
                        break;
                    case "status":
                        evalShell("window.__CAIRN_STATUS__ && window.__CAIRN_STATUS__(" + JSONObject.quote(op.optString("message", "")) + ");");
                        break;
                    case "warn":
                        evalShell("window.__CAIRN_SAFETY_WARN__ && window.__CAIRN_SAFETY_WARN__(" + JSONObject.quote(op.optString("message", "")) + ");");
                        break;
                    case "open_url":
                        latestSearchSeq.incrementAndGet();
                        openInTab(op.getLong("tab_id"), op.getString("url"), op.optBoolean("is_private", false));
                        break;
                    case "reload": {
                        WebView wv = tabViews.get(op.getLong("tab_id"));
                        if (wv != null) {
                            wv.reload();
                        }
                        break;
                    }
                    case "close_tab":
                        destroyTabView(op.getLong("tab_id"));
                        break;
                    case "clear_private_data": {
                        JSONArray ids = op.optJSONArray("tab_ids");
                        if (ids != null) {
                            for (int j = 0; j < ids.length(); j++) {
                                destroyTabView(ids.getLong(j));
                            }
                        }
                        try {
                            CookieManager.getInstance().removeSessionCookies(null);
                        } catch (Throwable ignored) {
                        }
                        break;
                    }
                    case "layout":
                        showWeb = op.optBoolean("show_web", false);
                        activeTabId = op.optLong("active_tab_id", 1);
                        isFullscreen = op.optBoolean("fullscreen", false);
                        tabDrawerOpen = op.optBoolean("tab_drawer_open", false);
                        suggestOpen = op.optBoolean("suggest_open", false);
                        sheetOpen = op.optBoolean("sheet_open", false);
                        gameModeOpen = op.optBoolean("game_mode", false);
                        antiFingerprint = op.optBoolean("anti_fingerprint", true);
                        if (showWeb || gameModeOpen) {
                            latestSearchSeq.incrementAndGet();
                        }
                        String theme = op.optString("theme", "dark");
                        if (!theme.equals(currentTheme)) {
                            currentTheme = theme;
                            applyThemeBars(theme);
                        }
                        applyLayout();
                        break;
                    case "bg_sync_adblock":
                        runBg(MainActivity::nativeSyncAdblock);
                        break;
                    case "bg_seed_demo":
                        runBg(MainActivity::nativeSeedDemo);
                        break;
                    case "bg_crawl": {
                        final String url = op.optString("url", "");
                        runBg(() -> nativeCrawl(url));
                        break;
                    }
                    case "bg_live_search": {
                        final String q = op.optString("query", "");
                        final long seq = op.optLong("seq", 0);
                        latestSearchSeq.set(seq);
                        new Thread(() -> {
                            if (seq > 0 && latestSearchSeq.get() != seq) {
                                return;
                            }
                            final String resJson = nativeLiveSearch(q, seq);
                            runOnUiThread(() -> {
                                if (seq > 0 && latestSearchSeq.get() != seq) {
                                    return;
                                }
                                evalShell("window.__CAIRN_SEARCH_RESULTS__ && window.__CAIRN_SEARCH_RESULTS__(" + resJson + ");");
                                evalShell("window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__(" + nativeStateJson() + ");");
                            });
                        }).start();
                        break;
                    }
                    case "bg_add_game": {
                        final String url = op.optString("url", "");
                        final String title = op.optString("title", "");
                        final String cat = op.optString("category", "Custom");
                        runBg(() -> nativeAddGame(url, title, cat));
                        break;
                    }
                    case "bg_save_all":
                        scheduleSaveAll();
                        break;
                    default:
                        break;
                }
            }
        } catch (Throwable ignored) {
        }
    }

    private interface BgTask {
        String run();
    }

    private void runBg(BgTask task) {
        new Thread(() -> {
            final String msg = task.run();
            runOnUiThread(() -> {
                evalShell("window.__CAIRN_STATUS__ && window.__CAIRN_STATUS__(" + JSONObject.quote(msg) + ");");
                evalShell("window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__(" + nativeStateJson() + ");");
            });
        }).start();
    }

    private int dp(float v) {
        return Math.round(v * density);
    }

    private void applyLayout() {
        boolean fsActive = (isFullscreen && showWeb) || customFullscreenView != null;
        if (fsActive) {
            enterImmersiveBars();
            if (!wasFullscreenActive) {
                Toast.makeText(this, "Swipe back to exit fullscreen", Toast.LENGTH_SHORT).show();
            }
        } else {
            exitImmersiveBars();
        }
        wasFullscreenActive = fsActive;
        updateRootPadding();

        if (customFullscreenView != null) {
            contentContainer.setVisibility(View.GONE);
            progressBar.setVisibility(View.GONE);
            shellView.setVisibility(View.GONE);
            fullscreenContainer.setVisibility(View.VISIBLE);
            return;
        }
        fullscreenContainer.setVisibility(View.GONE);

        if (fsActive) {
            // Completely hide shell WebView in fullscreen so zero black rectangle ever covers games/video.
            shellView.setVisibility(View.GONE);
            progressBar.setVisibility(View.GONE);
            contentContainer.setVisibility(View.VISIBLE);
            setContentLayout(ViewGroup.LayoutParams.MATCH_PARENT, 0);
            showOnlyActiveTab();
        } else if (showWeb) {
            shellView.setVisibility(View.VISIBLE);
            float dockDp = 112f + (tabDrawerOpen ? 48f : 0f) + (suggestOpen ? 190f : 0f);
            int maxDockPx = Math.round(root.getHeight() * 0.65f);
            int dockPx = dp(dockDp);
            if (maxDockPx > dp(116) && dockPx > maxDockPx) {
                dockPx = maxDockPx;
            }
            contentContainer.setVisibility(View.VISIBLE);
            setContentLayout(ViewGroup.LayoutParams.MATCH_PARENT, dockPx);

            FrameLayout.LayoutParams shellLp = new FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, dockPx);
            shellLp.gravity = Gravity.BOTTOM;
            shellView.setLayoutParams(shellLp);
            shellView.setBackgroundColor(currentTheme.equals("light") ? Color.WHITE : Color.BLACK);
            showOnlyActiveTab();
        } else {
            shellView.setVisibility(View.VISIBLE);
            progressBar.setVisibility(View.GONE);
            contentContainer.setVisibility(View.GONE);
            FrameLayout.LayoutParams shellLp = new FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
            );
            shellLp.gravity = Gravity.FILL;
            shellView.setLayoutParams(shellLp);
            shellView.setBackgroundColor(currentTheme.equals("light") ? Color.WHITE : Color.BLACK);
        }
    }

    private void setContentLayout(int w, int bottomMargin) {
        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(w, ViewGroup.LayoutParams.MATCH_PARENT);
        lp.bottomMargin = bottomMargin;
        contentContainer.setLayoutParams(lp);
    }

    private void showOnlyActiveTab() {
        for (Map.Entry<Long, WebView> e : tabViews.entrySet()) {
            e.getValue().setVisibility(e.getKey() == activeTabId ? View.VISIBLE : View.GONE);
        }
    }

    private void attachFullscreenSwipeExit(View target) {
        target.setOnTouchListener(new View.OnTouchListener() {
            float startX = 0f, startY = 0f;
            boolean active = false;

            @Override
            public boolean onTouch(View v, MotionEvent ev) {
                if (ev.getPointerCount() > 1) {
                    active = false;
                    return false;
                }
                switch (ev.getActionMasked()) {
                    case MotionEvent.ACTION_DOWN:
                        startX = ev.getX();
                        startY = ev.getY();
                        active = startX <= dp(28);
                        break;
                    case MotionEvent.ACTION_MOVE:
                        if (active) {
                            float dx = ev.getX() - startX;
                            float dy = ev.getY() - startY;
                            if (dx > dp(64) && Math.abs(dx) > Math.abs(dy) * 2.0f) {
                                active = false;
                                handleBackAction();
                                return true;
                            }
                        }
                        break;
                    case MotionEvent.ACTION_UP:
                    case MotionEvent.ACTION_CANCEL:
                        active = false;
                        break;
                    default:
                        break;
                }
                return false;
            }
        });
    }

    private void attachWebViewSwipeGestures(final WebView wv) {
        wv.setOnTouchListener(new View.OnTouchListener() {
            float startX = 0f, startY = 0f;
            boolean triggered = false;
            boolean tracking = false;

            @Override
            public boolean onTouch(View v, MotionEvent ev) {
                if (ev.getPointerCount() > 1) {
                    tracking = false;
                    return false;
                }
                switch (ev.getActionMasked()) {
                    case MotionEvent.ACTION_DOWN:
                        startX = ev.getX();
                        startY = ev.getY();
                        triggered = false;
                        tracking = true;
                        break;
                    case MotionEvent.ACTION_MOVE:
                        if (!tracking || triggered) {
                            return triggered;
                        }
                        float dx = ev.getX() - startX;
                        float dy = ev.getY() - startY;
                        boolean fsActive = (isFullscreen && showWeb) || customFullscreenView != null;
                        int width = v.getWidth();

                        // Left-edge swipe-right: exit fullscreen or navigate back.
                        if (startX <= dp(28) && dx > dp(64) && Math.abs(dx) > Math.abs(dy) * 2.0f) {
                            triggered = true;
                            if (fsActive) {
                                handleBackAction();
                            } else if (wv.canGoBack()) {
                                wv.goBack();
                            } else {
                                handleRustOps(nativeHandleIpc("{\"type\":\"go_back\"}"));
                            }
                            return true;
                        }
                        // Right-edge swipe-left: navigate forward (non-fullscreen).
                        if (!fsActive && width > 0 && startX >= width - dp(28)
                                && dx < -dp(64) && Math.abs(dx) > Math.abs(dy) * 2.0f) {
                            triggered = true;
                            if (wv.canGoForward()) {
                                wv.goForward();
                            } else {
                                handleRustOps(nativeHandleIpc("{\"type\":\"go_forward\"}"));
                            }
                            return true;
                        }
                        // Pull-to-refresh at top of page (non-fullscreen).
                        if (!fsActive && wv.getScrollY() == 0 && startY <= dp(140)
                                && dy > dp(110) && Math.abs(dy) > Math.abs(dx) * 2.2f) {
                            triggered = true;
                            wv.reload();
                            Toast.makeText(MainActivity.this, "Reloading…", Toast.LENGTH_SHORT).show();
                            return true;
                        }
                        break;
                    case MotionEvent.ACTION_UP:
                    case MotionEvent.ACTION_CANCEL:
                        boolean wasTriggered = triggered;
                        tracking = false;
                        triggered = false;
                        if (wasTriggered) {
                            return true;
                        }
                        break;
                    default:
                        break;
                }
                return false;
            }
        });
    }

    private static String extractHost(String url) {
        if (url == null || (!url.startsWith("http://") && !url.startsWith("https://"))) {
            return "";
        }
        try {
            Uri u = Uri.parse(url);
            return u.getHost() != null ? u.getHost() : "";
        } catch (Throwable ignored) {
            return "";
        }
    }

    private static String escapeHtml(String s) {
        if (s == null) {
            return "";
        }
        return s.replace("&", "&amp;")
                .replace("<", "&lt;")
                .replace(">", "&gt;")
                .replace("\"", "&quot;")
                .replace("'", "&#39;");
    }

    private void showMainFrameErrorPage(WebView view, String failingUrl, String description) {
        boolean light = "light".equals(currentTheme);
        String bg = light ? "#ffffff" : "#000000";
        String fg = light ? "#0a0a0b" : "#f5f5f7";
        String muted = light ? "#6c6c75" : "#8b8b93";
        String card = light ? "#f5f5f7" : "#0d0d0f";
        String border = light ? "rgba(0,0,0,0.12)" : "rgba(255,255,255,0.12)";
        String btnBg = light ? "#0a0a0b" : "#ffffff";
        String btnFg = light ? "#ffffff" : "#000000";
        String safeUrl = escapeHtml(failingUrl);
        String safeDesc = escapeHtml(description);
        String html = "<!doctype html><html><head><meta name='viewport' content='width=device-width,initial-scale=1'>"
                + "<style>body{margin:0;padding:24px;background:" + bg + ";color:" + fg
                + ";font-family:system-ui,-apple-system,sans-serif;display:flex;min-height:85vh;align-items:center;justify-content:center;}"
                + ".card{max-width:420px;width:100%;background:" + card + ";border:1px solid " + border
                + ";border-radius:20px;padding:22px;}"
                + "h2{margin:0 0 8px;font-size:20px;letter-spacing:-0.02em;}"
                + "p{margin:0 0 10px;font-size:13px;color:" + muted + ";word-break:break-word;line-height:1.45;}"
                + "a{display:inline-block;margin-top:8px;padding:10px 18px;border-radius:999px;background:" + btnBg
                + ";color:" + btnFg + ";text-decoration:none;font-size:13px;font-weight:700;}</style></head>"
                + "<body><div class='card'><h2>Can't load page</h2><p>" + safeDesc + "</p><p>" + safeUrl
                + "</p><a href='" + safeUrl + "'>Retry</a></div></body></html>";
        view.loadDataWithBaseURL(failingUrl, html, "text/html", "utf-8", failingUrl);
    }

    private void tryLaunchExternalScheme(String target) {
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(target));
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(intent);
        } catch (Throwable ignored) {
        }
    }

    private void updateProgressBar(long tabId, int progress) {
        boolean fsActive = (isFullscreen && showWeb) || customFullscreenView != null;
        if (tabId != activeTabId || !showWeb || fsActive) {
            progressBar.setVisibility(View.GONE);
            return;
        }
        if (progress >= 100) {
            progressBar.setScaleX(1f);
            progressBar.postDelayed(() -> {
                if (progressBar.getScaleX() >= 0.99f) {
                    progressBar.setVisibility(View.GONE);
                    progressBar.setScaleX(0f);
                }
            }, 180);
        } else {
            progressBar.setVisibility(View.VISIBLE);
            progressBar.setScaleX(Math.max(0.08f, progress / 100f));
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private void openInTab(final long tabId, final String url, final boolean isPrivate) {
        Boolean prevPriv = tabPrivate.get(tabId);
        if (prevPriv != null && prevPriv != isPrivate) {
            destroyTabView(tabId);
        }
        WebView wv = tabViews.get(tabId);
        if (wv == null) {
            wv = new WebView(this);
            wv.setBackgroundColor(currentTheme.equals("light") ? Color.WHITE : Color.BLACK);
            wv.setLayerType(View.LAYER_TYPE_HARDWARE, null);
            WebSettings s = wv.getSettings();
            s.setJavaScriptEnabled(true);
            s.setDomStorageEnabled(!isPrivate);
            s.setDatabaseEnabled(!isPrivate);
            s.setMediaPlaybackRequiresUserGesture(false);
            s.setAllowFileAccess(false);
            s.setAllowContentAccess(false);
            s.setMixedContentMode(WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE);
            s.setUseWideViewPort(true);
            s.setLoadWithOverviewMode(true);
            s.setBuiltInZoomControls(true);
            s.setDisplayZoomControls(false);
            s.setSupportMultipleWindows(true);
            s.setJavaScriptCanOpenWindowsAutomatically(false);
            if (isPrivate) {
                s.setCacheMode(WebSettings.LOAD_NO_CACHE);
                s.setSaveFormData(false);
                s.setGeolocationEnabled(false);
                try {
                    CookieManager.getInstance().setAcceptThirdPartyCookies(wv, false);
                } catch (Throwable ignored) {
                }
            }

            attachWebViewSwipeGestures(wv);
            wv.setDownloadListener((dlUrl, ua, cd, mime, len) -> {
                if (dlUrl != null && (dlUrl.startsWith("http://") || dlUrl.startsWith("https://"))) {
                    Toast.makeText(MainActivity.this, "Opening download…", Toast.LENGTH_SHORT).show();
                    tryLaunchExternalScheme(dlUrl);
                }
            });

            final WebView ref = wv;
            wv.setWebViewClient(new WebViewClient() {
                @Override
                public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                    // Never return 204 for main-frame navigations (prevents stuck previous page).
                    if (request.isForMainFrame()) {
                        return null;
                    }
                    Uri uri = request.getUrl();
                    if (uri == null) {
                        return null;
                    }
                    String reqUrl = uri.toString();
                    if (!reqUrl.startsWith("http://") && !reqUrl.startsWith("https://")) {
                        return null;
                    }
                    String pageHost = "";
                    try {
                        Map<String, String> headers = request.getRequestHeaders();
                        if (headers != null && headers.containsKey("Referer")) {
                            Uri refUri = Uri.parse(headers.get("Referer"));
                            if (refUri.getHost() != null) {
                                pageHost = refUri.getHost();
                            }
                        }
                    } catch (Throwable ignored) {
                    }
                    if (pageHost.isEmpty()) {
                        String known = tabHosts.get(tabId);
                        if (known != null) {
                            pageHost = known;
                        }
                    }
                    if (nativeShouldBlockUrl(reqUrl, pageHost)) {
                        long now = SystemClock.uptimeMillis();
                        long prev = lastBadgePushMs.get();
                        if (now - prev > 200 && lastBadgePushMs.compareAndSet(prev, now)) {
                            final long count = nativeBlockedCount();
                            runOnUiThread(() -> evalShell(
                                    "window.__CAIRN_BADGE__ && window.__CAIRN_BADGE__(" + count + ");"
                            ));
                        }
                        return new WebResourceResponse("text/plain", "utf-8", 204, "No Content",
                                null, new ByteArrayInputStream(new byte[0]));
                    }
                    return null;
                }

                @Override
                public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                    String target = request.getUrl() != null ? request.getUrl().toString() : "";
                    String low = target.toLowerCase();
                    if (low.startsWith("javascript:") || low.startsWith("vbscript:")
                            || low.startsWith("file:") || low.startsWith("data:")
                            || low.startsWith("blob:")) {
                        evalShell("window.__CAIRN_SAFETY_WARN__ && window.__CAIRN_SAFETY_WARN__(\"Blocked unsafe navigation.\");");
                        return true;
                    }
                    if (low.startsWith("http://") || low.startsWith("https://")) {
                        if (request.isForMainFrame()) {
                            try {
                                JSONObject rep = new JSONObject(nativeCheckUrlSafety(target));
                                if (!rep.optBoolean("safe", true)) {
                                    evalShell("window.__CAIRN_SAFETY_WARN__ && window.__CAIRN_SAFETY_WARN__("
                                            + JSONObject.quote(rep.optString("warning", "Blocked unsafe URL")) + ");");
                                    return true;
                                }
                                if (rep.has("warning")) {
                                    evalShell("window.__CAIRN_SAFETY_WARN__ && window.__CAIRN_SAFETY_WARN__("
                                            + JSONObject.quote(rep.optString("warning")) + ");");
                                }
                            } catch (Throwable ignored) {
                            }
                            if (nativeShouldBlockMainFrame(target)) {
                                evalShell("window.__CAIRN_SAFETY_WARN__ && window.__CAIRN_SAFETY_WARN__(\"Blocked ad or tracker domain.\");");
                                return true;
                            }
                        }
                        return false;
                    }
                    if (low.startsWith("mailto:") || low.startsWith("tel:") || low.startsWith("sms:")) {
                        tryLaunchExternalScheme(target);
                        return true;
                    }
                    return true;
                }

                @Override
                public void onPageStarted(WebView view, String startedUrl, Bitmap favicon) {
                    if (startedUrl == null || startedUrl.startsWith("data:") || startedUrl.startsWith("about:")) {
                        return;
                    }
                    String host = extractHost(startedUrl);
                    if (!host.isEmpty()) {
                        tabHosts.put(tabId, host);
                    }
                    nativeOnNavigated(tabId, startedUrl);
                    updateProgressBar(tabId, 12);
                    evalShell("window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__(" + nativeStateJson() + ");");
                }

                @Override
                public void doUpdateVisitedHistory(WebView view, String histUrl, boolean isReload) {
                    if (histUrl == null || histUrl.startsWith("data:") || histUrl.startsWith("about:")) {
                        return;
                    }
                    String host = extractHost(histUrl);
                    if (!host.isEmpty()) {
                        tabHosts.put(tabId, host);
                    }
                    nativeOnNavigated(tabId, histUrl);
                    evalShell("window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__(" + nativeStateJson() + ");");
                }

                @Override
                public void onPageFinished(WebView view, String loadedUrl) {
                    if (loadedUrl == null || loadedUrl.startsWith("data:") || loadedUrl.startsWith("about:")) {
                        updateProgressBar(tabId, 100);
                        return;
                    }
                    String host = extractHost(loadedUrl);
                    if (!host.isEmpty()) {
                        tabHosts.put(tabId, host);
                    }
                    nativeOnNavigated(tabId, loadedUrl);
                    String title = view.getTitle();
                    if (title != null && !title.isEmpty()) {
                        nativeOnTitle(tabId, title);
                    }
                    String css = nativeCosmeticCssForHost(host);
                    String js = buildPageInjectionJs(css, antiFingerprint);
                    ref.evaluateJavascript(js, null);
                    updateProgressBar(tabId, 100);
                    evalShell("window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__(" + nativeStateJson() + ");");
                }

                @Override
                public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
                    if (!request.isForMainFrame()) {
                        return;
                    }
                    String failing = request.getUrl() != null ? request.getUrl().toString() : "";
                    if (failing.startsWith("data:") || failing.startsWith("about:")) {
                        return;
                    }
                    CharSequence desc = error != null && error.getDescription() != null
                            ? error.getDescription() : "Network error";
                    updateProgressBar(tabId, 100);
                    showMainFrameErrorPage(view, failing, desc.toString());
                }

                @Override
                public void onReceivedSslError(WebView view, SslErrorHandler handler, SslError error) {
                    handler.cancel();
                    evalShell("window.__CAIRN_SAFETY_WARN__ && window.__CAIRN_SAFETY_WARN__(\"TLS certificate error — connection blocked.\");");
                    updateProgressBar(tabId, 100);
                }
            });

            wv.setWebChromeClient(new WebChromeClient() {
                @Override
                public void onProgressChanged(WebView view, int newProgress) {
                    updateProgressBar(tabId, newProgress);
                }

                @Override
                public boolean onCreateWindow(WebView view, boolean isDialog, boolean isUserGesture, Message resultMsg) {
                    WebView.HitTestResult hit = view.getHitTestResult();
                    if (hit != null && hit.getExtra() != null) {
                        String extra = hit.getExtra();
                        if (extra.startsWith("http://") || extra.startsWith("https://")) {
                            if (!nativeShouldBlockMainFrame(extra)) {
                                openInTab(tabId, extra, isPrivate);
                            } else {
                                evalShell("window.__CAIRN_SAFETY_WARN__ && window.__CAIRN_SAFETY_WARN__(\"Blocked popup domain.\");");
                            }
                            return false;
                        }
                    }
                    WebView transport = new WebView(MainActivity.this);
                    transport.setWebViewClient(new WebViewClient() {
                        @Override
                        public boolean shouldOverrideUrlLoading(WebView tv, WebResourceRequest req) {
                            String next = req.getUrl() != null ? req.getUrl().toString() : "";
                            if ((next.startsWith("http://") || next.startsWith("https://"))
                                    && !nativeShouldBlockMainFrame(next)) {
                                openInTab(tabId, next, isPrivate);
                            }
                            tv.post(tv::destroy);
                            return true;
                        }
                    });
                    WebView.WebViewTransport wt = (WebView.WebViewTransport) resultMsg.obj;
                    wt.setWebView(transport);
                    resultMsg.sendToTarget();
                    return true;
                }

                @Override
                public void onReceivedTitle(WebView view, String title) {
                    if (title != null && !title.isEmpty()) {
                        nativeOnTitle(tabId, title);
                        evalShell("window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__(" + nativeStateJson() + ");");
                    }
                }

                @Override
                public void onShowCustomView(View view, CustomViewCallback callback) {
                    if (customFullscreenView != null) {
                        callback.onCustomViewHidden();
                        return;
                    }
                    customFullscreenView = view;
                    customViewCallback = callback;
                    fullscreenContainer.addView(view, new FrameLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.MATCH_PARENT
                    ));
                    applyLayout();
                }

                @Override
                public void onHideCustomView() {
                    if (customFullscreenView != null) {
                        fullscreenContainer.removeView(customFullscreenView);
                        customFullscreenView = null;
                    }
                    if (customViewCallback != null) {
                        customViewCallback.onCustomViewHidden();
                        customViewCallback = null;
                    }
                    applyLayout();
                }
            });

            contentContainer.addView(wv, new FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
            ));
            tabViews.put(tabId, wv);
            tabPrivate.put(tabId, isPrivate);
        }

        String host = extractHost(url);
        if (!host.isEmpty()) {
            tabHosts.put(tabId, host);
        }
        if (antiFingerprint) {
            Map<String, String> headers = new HashMap<>();
            headers.put("DNT", "1");
            headers.put("Sec-GPC", "1");
            wv.loadUrl(url, headers);
        } else {
            wv.loadUrl(url);
        }
    }

    private String buildPageInjectionJs(String cosmeticCss, boolean antiFp) {
        StringBuilder sb = new StringBuilder("(function(){");
        if (antiFp) {
            sb.append("try{Object.defineProperty(navigator,'globalPrivacyControl',{get:()=>true,configurable:true});}catch(_){}");
            sb.append("try{Object.defineProperty(navigator,'doNotTrack',{get:()=>'1',configurable:true});}catch(_){}");
        }
        if (cosmeticCss != null && !cosmeticCss.isEmpty()) {
            sb.append("if(!document.getElementById('__cairn_ab_style__')){");
            sb.append("const st=document.createElement('style');st.id='__cairn_ab_style__';");
            sb.append("st.textContent=").append(JSONObject.quote(cosmeticCss)).append(";");
            sb.append("(document.head||document.documentElement).appendChild(st);}");
        }
        sb.append("})();");
        return sb.toString();
    }

    private void destroyTabView(long tabId) {
        tabHosts.remove(tabId);
        WebView wv = tabViews.remove(tabId);
        Boolean wasPriv = tabPrivate.remove(tabId);
        if (wv != null) {
            wv.stopLoading();
            if (Boolean.TRUE.equals(wasPriv)) {
                try {
                    wv.clearFormData();
                    wv.clearHistory();
                    wv.clearCache(false);
                    wv.clearSslPreferences();
                } catch (Throwable ignored) {
                }
            }
            contentContainer.removeView(wv);
            wv.destroy();
        }
    }

    private void applyThemeBars(String theme) {
        boolean light = "light".equals(theme);
        int bg = light ? Color.WHITE : Color.BLACK;
        Window w = getWindow();
        root.setBackgroundColor(bg);
        contentContainer.setBackgroundColor(bg);
        shellView.setBackgroundColor(bg);
        w.setStatusBarColor(bg);
        w.setNavigationBarColor(bg);
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController ic = w.getInsetsController();
            if (ic != null) {
                int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                        | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                ic.setSystemBarsAppearance(light ? mask : 0, mask);
            }
        } else {
            int flags = w.getDecorView().getSystemUiVisibility();
            if (light) {
                flags |= View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
            } else {
                flags &= ~View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
            }
            w.getDecorView().setSystemUiVisibility(flags);
        }
    }

    private void enterImmersiveBars() {
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController ic = getWindow().getInsetsController();
            if (ic != null) {
                ic.hide(WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars());
                ic.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            }
        } else {
            getWindow().getDecorView().setSystemUiVisibility(
                    View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                            | View.SYSTEM_UI_FLAG_FULLSCREEN
                            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                            | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                            | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                            | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
            );
        }
    }

    private void exitImmersiveBars() {
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController ic = getWindow().getInsetsController();
            if (ic != null) {
                ic.show(WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars());
            }
        } else {
            applyThemeBars(currentTheme);
        }
    }

    private void evalShell(final String script) {
        if (shellView != null) {
            shellView.evaluateJavascript(script, null);
        }
    }

    private void handleBackAction() {
        if (customFullscreenView != null) {
            fullscreenContainer.removeView(customFullscreenView);
            customFullscreenView = null;
            if (customViewCallback != null) {
                customViewCallback.onCustomViewHidden();
                customViewCallback = null;
            }
            applyLayout();
            return;
        }
        if (isFullscreen) {
            handleRustOps(nativeHandleIpc("{\"type\":\"set_fullscreen\",\"value\":false}"));
            return;
        }
        if (sheetOpen || suggestOpen || tabDrawerOpen || gameModeOpen) {
            evalShell("window.__CAIRN_CLOSE_TOP__ && window.__CAIRN_CLOSE_TOP__();");
            return;
        }
        if (showWeb) {
            WebView active = tabViews.get(activeTabId);
            if (active != null && active.canGoBack()) {
                active.goBack();
                return;
            }
            handleRustOps(nativeHandleIpc("{\"type\":\"go_back\"}"));
            return;
        }
        if (hasSearchResults) {
            evalShell("window.__CAIRN_CLOSE_TOP__ && window.__CAIRN_CLOSE_TOP__();");
            return;
        }
        finish();
    }

    @Override
    public void onBackPressed() {
        handleBackAction();
    }

    private void scheduleSaveAll() {
        if (!ioExecutor.isShutdown()) {
            ioExecutor.execute(MainActivity::nativeSaveAll);
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        WebView active = tabViews.get(activeTabId);
        if (active != null) {
            active.onResume();
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        for (WebView wv : tabViews.values()) {
            wv.onPause();
        }
        scheduleSaveAll();
    }

    @Override
    protected void onDestroy() {
        if (Build.VERSION.SDK_INT >= 33 && backInvokedCallback != null) {
            try {
                getOnBackInvokedDispatcher().unregisterOnBackInvokedCallback(backInvokedCallback);
            } catch (Throwable ignored) {
            }
        }
        if (!ioExecutor.isShutdown()) {
            ioExecutor.execute(MainActivity::nativeSaveAll);
            ioExecutor.shutdown();
        }
        for (WebView wv : tabViews.values()) {
            wv.destroy();
        }
        tabViews.clear();
        tabHosts.clear();
        if (shellView != null) {
            shellView.destroy();
        }
        super.onDestroy();
    }
}
