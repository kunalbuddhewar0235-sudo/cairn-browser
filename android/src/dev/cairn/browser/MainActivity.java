package dev.cairn.browser;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.DownloadManager;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Rect;
import android.net.Uri;
import android.net.http.SslError;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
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
import android.webkit.URLUtil;
import android.webkit.WebBackForwardList;
import android.webkit.WebChromeClient;
import android.webkit.WebHistoryItem;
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
    private static native String nativeShieldJsForHost(String host, boolean rejectCookies);
    private static native boolean nativeAdblockNeedsSync();
    private static native void nativeOnNavigated(long tabId, String url);
    private static native void nativeOnTitle(long tabId, String title);
    private static native String nativeSyncAdblock();
    private static native String nativeAddGame(String url, String title, String category);
    private static native String nativeCrawl(String url);
    private static native String nativeSeedDemo();
    private static native String nativeLiveSearch(String query, long seq);
    private static native String nativeDownloadsJson();
    private static native String nativeEnqueueDownload(String url, String filename, String mimeType);
    private static native void nativeAttachDownloadDmId(long id, long dmId);
    private static native boolean nativeUpdateDownload(
            long id,
            long dmId,
            String status,
            long downloadedBytes,
            long totalBytes,
            String localPath,
            String contentUri,
            String error
    );
    private static native void nativeSaveAll();

    private final ExecutorService ioExecutor = Executors.newSingleThreadExecutor();
    private final ConcurrentHashMap<Long, String> tabHosts = new ConcurrentHashMap<>();
    private final ConcurrentHashMap<Long, String> tabThumbs = new ConcurrentHashMap<>();
    private final AtomicLong lastBadgePushMs = new AtomicLong(0);
    private final AtomicLong latestSearchSeq = new AtomicLong(0);
    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private DownloadManager downloadManager;
    private BroadcastReceiver downloadReceiver;
    private boolean downloadPollScheduled = false;
    private final Runnable downloadPollTask = new Runnable() {
        @Override
        public void run() {
            downloadPollScheduled = false;
            pollActiveDownloads();
        }
    };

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
    private boolean tabsOpen = false;
    private boolean omniFocus = false;
    private boolean suggestOpen = false;
    private boolean sheetOpen = false;
    private boolean gameModeOpen = false;
    private volatile boolean hasSearchResults = false;
    private boolean antiFingerprint = true;
    private boolean rejectCookies = true;
    private long lastBackAtMs = 0;
    private String lastBackFromUrl = "";
    private long activeTabId = 1;
    private String currentTheme = "dark";
    private float density = 1.0f;
    private int imeBottomPx = 0;
    private int navBottomPx = 0;
    private int statusTopPx = 0;
    private int lastShellW = -2;
    private int lastShellH = -2;
    private int lastShellGravity = -1;
    private int lastContentBottomMargin = -1;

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
        initDownloadManager();

        String shellHtml = nativeInit(getFilesDir().getAbsolutePath());
        String bridgeShim = "<script>"
                + "document.documentElement.classList.add('android-host');"
                + "window.addEventListener('DOMContentLoaded',function(){document.body&&document.body.classList.add('android-host');});"
                + "window.ipc={postMessage:function(s){if(window.CairnBridge){window.CairnBridge.postMessage(String(s));}}};"
                + "</script>";
        String patched = shellHtml.replace("<script>", bridgeShim + "<script>");
        shellView.loadDataWithBaseURL("https://cairn.local/", patched, "text/html", "utf-8", null);
        mainHandler.postDelayed(this::maybeAutoSyncAdblock, 1500);
    }

    private void maybeAutoSyncAdblock() {
        new Thread(() -> {
            if (!nativeAdblockNeedsSync()) {
                return;
            }
            final String msg = nativeSyncAdblock();
            runOnUiThread(() -> {
                if (isDestroyed() || isFinishing()) {
                    return;
                }
                evalShell("window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__(" + nativeStateJson() + ");");
                if (msg != null && !msg.isEmpty()) {
                    evalShell("window.__CAIRN_STATUS__ && window.__CAIRN_STATUS__(" + JSONObject.quote(msg) + ");");
                }
            });
        }).start();
    }

    private void initDownloadManager() {
        downloadManager = (DownloadManager) getSystemService(Context.DOWNLOAD_SERVICE);
        downloadReceiver = new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {
                if (DownloadManager.ACTION_DOWNLOAD_COMPLETE.equals(intent.getAction())) {
                    pollActiveDownloads();
                }
            }
        };
        IntentFilter filter = new IntentFilter(DownloadManager.ACTION_DOWNLOAD_COMPLETE);
        try {
            if (Build.VERSION.SDK_INT >= 33) {
                registerReceiver(downloadReceiver, filter, Context.RECEIVER_EXPORTED);
            } else {
                registerReceiver(downloadReceiver, filter);
            }
        } catch (Throwable ignored) {
        }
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
        if (root.getPaddingTop() != top || root.getPaddingBottom() != bottom) {
            root.setPadding(0, top, 0, bottom);
            root.requestLayout();
        }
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

        @JavascriptInterface
        public void pollDownloads() {
            runOnUiThread(MainActivity.this::pollActiveDownloads);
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
                    case "android_download":
                        enqueueAndroidDownload(
                                op.getLong("id"),
                                op.getString("url"),
                                op.optString("filename", "download"),
                                op.optString("mime_type", ""),
                                null,
                                null
                        );
                        break;
                    case "android_open_download":
                        openDownloadedItem(
                                op.optLong("dm_id", -1),
                                op.optString("content_uri", ""),
                                op.optString("mime_type", ""),
                                op.optString("filename", "")
                        );
                        break;
                    case "android_open_downloads_folder":
                        try {
                            Intent iDl = new Intent(DownloadManager.ACTION_VIEW_DOWNLOADS);
                            iDl.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                            startActivity(iDl);
                        } catch (Throwable ignored) {
                            Toast.makeText(this, "Could not open Downloads app", Toast.LENGTH_SHORT).show();
                        }
                        break;
                    case "android_cancel_download":
                    case "android_remove_download": {
                        long dmId = op.optLong("dm_id", -1);
                        if (downloadManager != null && dmId >= 0) {
                            try {
                                downloadManager.remove(dmId);
                            } catch (Throwable ignored) {
                            }
                        }
                        break;
                    }
                    case "android_go_back": {
                        WebView wv = tabViews.get(op.optLong("tab_id", activeTabId));
                        if (wv != null) {
                            performSmartWebBack(wv);
                        } else {
                            handleRustOps(nativeHandleIpc("{\"type\":\"go_home\"}"));
                        }
                        break;
                    }
                    case "android_go_forward": {
                        WebView wv = tabViews.get(op.optLong("tab_id", activeTabId));
                        if (wv != null && wv.canGoForward()) {
                            wv.goForward();
                        }
                        break;
                    }
                    case "clear_tab_history": {
                        long tId = op.optLong("tab_id", activeTabId);
                        WebView wv = tabViews.get(tId);
                        if (wv != null) {
                            wv.stopLoading();
                            wv.clearHistory();
                            wv.loadUrl("about:blank");
                        }
                        tabHosts.remove(tId);
                        lastBackFromUrl = "";
                        lastBackAtMs = 0;
                        break;
                    }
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
                    case "capture_active_thumb": {
                        long tId = op.optLong("tab_id", activeTabId);
                        captureTabThumbnail(tId);
                        break;
                    }
                    case "layout":
                        showWeb = op.optBoolean("show_web", false);
                        activeTabId = op.optLong("active_tab_id", 1);
                        isFullscreen = op.optBoolean("fullscreen", false);
                        tabDrawerOpen = op.optBoolean("tab_drawer_open", false);
                        tabsOpen = op.optBoolean("tabs_open", tabDrawerOpen);
                        omniFocus = op.optBoolean("omni_focus", false);
                        suggestOpen = op.optBoolean("suggest_open", false);
                        sheetOpen = op.optBoolean("sheet_open", false);
                        gameModeOpen = op.optBoolean("game_mode", false);
                        antiFingerprint = op.optBoolean("anti_fingerprint", true);
                        boolean nextRejectCookies = op.optBoolean("reject_cookies", true);
                        if (nextRejectCookies != rejectCookies) {
                            rejectCookies = nextRejectCookies;
                            applyThirdPartyCookiePolicyToAllTabs();
                        }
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
                            if (resJson == null || resJson.isEmpty()) {
                                return;
                            }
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

    private void applyShellLayout(int w, int h, int gravity) {
        if (lastShellW == w && lastShellH == h && lastShellGravity == gravity) {
            return;
        }
        lastShellW = w;
        lastShellH = h;
        lastShellGravity = gravity;
        FrameLayout.LayoutParams shellLp = new FrameLayout.LayoutParams(w, h);
        shellLp.gravity = gravity;
        shellView.setLayoutParams(shellLp);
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

        int bg = currentTheme.equals("light") ? Color.WHITE : Color.BLACK;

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
        } else if (showWeb && !omniFocus && !tabsOpen) {
            shellView.setVisibility(View.VISIBLE);
            // Fixed slim dock height: suggestions & tab previews open full-screen so WebView never thrashes!
            int dockPx = dp(104f);
            int rawH = root.getHeight();
            if (rawH > 0) {
                int usableH = Math.max(dp(120), rawH - root.getPaddingTop() - root.getPaddingBottom());
                int maxDockPx = Math.max(dp(64), Math.round(usableH * 0.45f));
                if (dockPx > maxDockPx) {
                    dockPx = maxDockPx;
                }
            }
            contentContainer.setVisibility(View.VISIBLE);
            setContentLayout(ViewGroup.LayoutParams.MATCH_PARENT, dockPx);
            applyShellLayout(ViewGroup.LayoutParams.MATCH_PARENT, dockPx, Gravity.BOTTOM);
            shellView.setBackgroundColor(bg);
            showOnlyActiveTab();
        } else {
            shellView.setVisibility(View.VISIBLE);
            progressBar.setVisibility(View.GONE);
            contentContainer.setVisibility(View.GONE);
            applyShellLayout(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    Gravity.FILL
            );
            shellView.setBackgroundColor(bg);
        }
    }

    private void setContentLayout(int w, int bottomMargin) {
        if (lastContentBottomMargin == bottomMargin) {
            return;
        }
        lastContentBottomMargin = bottomMargin;
        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(w, ViewGroup.LayoutParams.MATCH_PARENT);
        lp.bottomMargin = bottomMargin;
        contentContainer.setLayoutParams(lp);
    }

    private void showOnlyActiveTab() {
        for (Map.Entry<Long, WebView> e : tabViews.entrySet()) {
            e.getValue().setVisibility(e.getKey() == activeTabId ? View.VISIBLE : View.GONE);
        }
    }

    private void captureTabThumbnail(final long tabId) {
        final WebView wv = tabViews.get(tabId);
        if (wv == null || wv.getVisibility() != View.VISIBLE || wv.getWidth() < 40 || wv.getHeight() < 40) {
            return;
        }
        try {
            int targetW = Math.min(320, wv.getWidth());
            float scale = targetW / (float) wv.getWidth();
            int targetH = Math.max(120, Math.min(480, Math.round(wv.getHeight() * scale)));
            Bitmap bmp = Bitmap.createBitmap(targetW, targetH, Bitmap.Config.RGB_565);
            android.graphics.Canvas canvas = new android.graphics.Canvas(bmp);
            canvas.drawColor("light".equals(currentTheme) ? Color.WHITE : Color.BLACK);
            canvas.scale(scale, scale);
            canvas.translate(-wv.getScrollX(), -wv.getScrollY());
            wv.draw(canvas);
            java.io.ByteArrayOutputStream baos = new java.io.ByteArrayOutputStream(16384);
            bmp.compress(Bitmap.CompressFormat.JPEG, 62, baos);
            bmp.recycle();
            String b64 = android.util.Base64.encodeToString(baos.toByteArray(), android.util.Base64.NO_WRAP);
            String dataUrl = "data:image/jpeg;base64," + b64;
            tabThumbs.put(tabId, dataUrl);
            evalShell("window.__CAIRN_TAB_THUMB__ && window.__CAIRN_TAB_THUMB__(" + tabId + "," + JSONObject.quote(dataUrl) + ");");
        } catch (Throwable ignored) {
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

                        // Left-edge swipe-right: exit fullscreen or loop-free smart back.
                        if (startX <= dp(28) && dx > dp(64) && Math.abs(dx) > Math.abs(dy) * 2.0f) {
                            triggered = true;
                            if (fsActive) {
                                handleBackAction();
                            } else {
                                performSmartWebBack(wv);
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
        if (tabId != activeTabId || !showWeb || fsActive || omniFocus || tabsOpen) {
            progressBar.animate().cancel();
            progressBar.setVisibility(View.GONE);
            progressBar.setAlpha(1f);
            return;
        }
        if (progress >= 100) {
            progressBar.animate().cancel();
            progressBar.setScaleX(1f);
            progressBar.animate().alpha(0f).setDuration(180).withEndAction(() -> {
                progressBar.setVisibility(View.GONE);
                progressBar.setScaleX(0f);
                progressBar.setAlpha(1f);
            }).start();
        } else {
            progressBar.animate().cancel();
            progressBar.setAlpha(1f);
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
            }
            try {
                CookieManager.getInstance().setAcceptThirdPartyCookies(wv, !rejectCookies && !isPrivate);
            } catch (Throwable ignored) {
            }

            attachWebViewSwipeGestures(wv);
            final WebView dlRef = wv;
            wv.setDownloadListener((dlUrl, ua, cd, mime, len) ->
                    enqueueFromWebView(dlUrl, ua, cd, mime, dlRef.getUrl()));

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
                    String reqHost = uri.getHost() != null ? uri.getHost().toLowerCase() : "";
                    if (reqHost.equals("googlevideo.com") || reqHost.endsWith(".googlevideo.com")) {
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
                        if (isYouTubeJsonAdPath(reqUrl)) {
                            return new WebResourceResponse("application/json", "utf-8", 200, "OK",
                                    null, new ByteArrayInputStream("{}".getBytes()));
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
                    injectShieldJs(ref, host);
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
                    injectShieldJs(ref, host);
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
                    injectShieldJs(ref, host);
                    updateProgressBar(tabId, 100);
                    evalShell("window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__(" + nativeStateJson() + ");");
                    mainHandler.postDelayed(() -> {
                        if (!isDestroyed() && !isFinishing() && tabId == activeTabId && showWeb && !omniFocus && !tabsOpen) {
                            captureTabThumbnail(tabId);
                        }
                    }, 380);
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

    private void injectShieldJs(WebView view, String host) {
        try {
            String js = nativeShieldJsForHost(host != null ? host : "", rejectCookies);
            if (js != null && !js.isEmpty()) {
                view.evaluateJavascript(js, null);
            }
        } catch (Throwable ignored) {
        }
    }

    private void applyThirdPartyCookiePolicyToAllTabs() {
        CookieManager cm = null;
        try {
            cm = CookieManager.getInstance();
        } catch (Throwable ignored) {
        }
        if (cm == null) {
            return;
        }
        for (Map.Entry<Long, WebView> e : tabViews.entrySet()) {
            boolean isPriv = Boolean.TRUE.equals(tabPrivate.get(e.getKey()));
            try {
                cm.setAcceptThirdPartyCookies(e.getValue(), !rejectCookies && !isPriv);
            } catch (Throwable ignored) {
            }
        }
    }

    private static boolean isYouTubeJsonAdPath(String url) {
        String low = url.toLowerCase();
        return (low.contains("youtube.com/") || low.contains("youtube-nocookie.com/"))
                && (low.contains("/api/stats/ads")
                        || low.contains("/api/stats/atr")
                        || low.contains("/pagead/")
                        || low.contains("/ptracking")
                        || low.contains("/get_midroll_info")
                        || low.contains("/youtubei/v1/player/ad_break"));
    }

    private static boolean isConsentBounceUrl(String url) {
        if (url == null) {
            return false;
        }
        String low = url.toLowerCase();
        return low.startsWith("https://consent.youtube.com/")
                || low.startsWith("http://consent.youtube.com/")
                || low.startsWith("https://consent.google.")
                || low.startsWith("http://consent.google.");
    }

    private static String normalizeHistoryUrl(String url) {
        if (url == null) {
            return "";
        }
        String trimmed = url.trim();
        while (trimmed.endsWith("/")) {
            trimmed = trimmed.substring(0, trimmed.length() - 1);
        }
        String low = trimmed.toLowerCase();
        if (low.startsWith("https://m.youtube.com")) {
            return "https://youtube.com" + low.substring("https://m.youtube.com".length());
        }
        if (low.startsWith("https://www.youtube.com")) {
            return "https://youtube.com" + low.substring("https://www.youtube.com".length());
        }
        if (low.startsWith("http://m.youtube.com")) {
            return "https://youtube.com" + low.substring("http://m.youtube.com".length());
        }
        if (low.startsWith("http://www.youtube.com")) {
            return "https://youtube.com" + low.substring("http://www.youtube.com".length());
        }
        return low;
    }

    private void performSmartWebBack(WebView wv) {
        long now = SystemClock.uptimeMillis();
        String curUrl = wv.getUrl() != null ? wv.getUrl() : "";
        String curNorm = normalizeHistoryUrl(curUrl);
        boolean bouncedBack = !lastBackFromUrl.isEmpty()
                && curNorm.equals(lastBackFromUrl)
                && (now - lastBackAtMs) < 2200;

        WebBackForwardList list = wv.copyBackForwardList();
        int curIdx = list != null ? list.getCurrentIndex() : -1;
        int targetIdx = -1;
        String curSkip = curNorm;
        boolean skippedBounce = false;

        for (int i = curIdx - 1; i >= 0; i--) {
            WebHistoryItem item = list.getItemAtIndex(i);
            String u = item != null ? item.getUrl() : null;
            if (u == null || u.isEmpty() || u.startsWith("about:") || u.startsWith("data:")) {
                continue;
            }
            if (isConsentBounceUrl(u)) {
                continue;
            }
            String uNorm = normalizeHistoryUrl(u);
            if (uNorm.equals(curSkip)) {
                continue;
            }
            if (bouncedBack && !skippedBounce) {
                // Previous back hit a redirector that immediately bounced back to curUrl; skip past it.
                curSkip = uNorm;
                skippedBounce = true;
                continue;
            }
            targetIdx = i;
            break;
        }

        if (targetIdx >= 0) {
            lastBackFromUrl = curNorm;
            lastBackAtMs = now;
            wv.goBackOrForward(targetIdx - curIdx);
        } else {
            // Never reload an old HTTP URL from Rust mirror history — return cleanly to Home!
            handleRustOps(nativeHandleIpc("{\"type\":\"go_home\"}"));
        }
    }

    private void destroyTabView(long tabId) {
        tabHosts.remove(tabId);
        tabThumbs.remove(tabId);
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
        if (sheetOpen || omniFocus || tabsOpen || suggestOpen || tabDrawerOpen || gameModeOpen) {
            evalShell("window.__CAIRN_CLOSE_TOP__ && window.__CAIRN_CLOSE_TOP__();");
            return;
        }
        if (showWeb) {
            WebView active = tabViews.get(activeTabId);
            if (active != null) {
                performSmartWebBack(active);
                return;
            }
            handleRustOps(nativeHandleIpc("{\"type\":\"go_home\"}"));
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

    private void enqueueFromWebView(String dlUrl, String userAgent, String contentDisposition, String mimeType, String referer) {
        if (dlUrl == null) {
            return;
        }
        String low = dlUrl.toLowerCase();
        if (!low.startsWith("http://") && !low.startsWith("https://")) {
            evalShell("window.__CAIRN_SAFETY_WARN__ && window.__CAIRN_SAFETY_WARN__(\"Cannot download this link type directly.\");");
            return;
        }
        String guessed = "download";
        try {
            guessed = URLUtil.guessFileName(dlUrl, contentDisposition, mimeType);
        } catch (Throwable ignored) {
        }
        String safeMime = mimeType != null ? mimeType : "";
        try {
            JSONObject enq = new JSONObject(nativeEnqueueDownload(dlUrl, guessed, safeMime));
            if (!enq.optBoolean("ok", false)) {
                evalShell("window.__CAIRN_SAFETY_WARN__ && window.__CAIRN_SAFETY_WARN__("
                        + JSONObject.quote(enq.optString("error", "Download blocked")) + ");");
                return;
            }
            enqueueAndroidDownload(
                    enq.getLong("id"),
                    enq.getString("url"),
                    enq.optString("filename", guessed),
                    enq.optString("mime_type", safeMime),
                    userAgent,
                    referer
            );
            scheduleSaveAll();
        } catch (Throwable ignored) {
            Toast.makeText(this, "Could not start download", Toast.LENGTH_SHORT).show();
        }
    }

    private void enqueueAndroidDownload(
            long id,
            String url,
            String filename,
            String mimeType,
            String userAgent,
            String referer
    ) {
        if (downloadManager == null) {
            nativeUpdateDownload(id, -1, "failed", 0, 0, "", "", "DownloadManager unavailable");
            pushDownloadsSnapshot();
            return;
        }
        try {
            DownloadManager.Request req = new DownloadManager.Request(Uri.parse(url));
            req.setTitle(filename);
            req.setDescription("Cairn Browser download");
            req.setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED);
            if (mimeType != null && !mimeType.isEmpty()) {
                req.setMimeType(mimeType);
            }
            try {
                String cookie = CookieManager.getInstance().getCookie(url);
                if (cookie != null && !cookie.isEmpty()) {
                    req.addRequestHeader("Cookie", cookie);
                }
            } catch (Throwable ignored) {
            }
            if (userAgent != null && !userAgent.isEmpty()) {
                req.addRequestHeader("User-Agent", userAgent);
            }
            if (referer != null && (referer.startsWith("http://") || referer.startsWith("https://"))) {
                req.addRequestHeader("Referer", referer);
            }
            if (Build.VERSION.SDK_INT >= 29) {
                try {
                    req.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, filename);
                } catch (Throwable ignored) {
                    req.setDestinationInExternalFilesDir(this, Environment.DIRECTORY_DOWNLOADS, filename);
                }
            } else {
                req.setDestinationInExternalFilesDir(this, Environment.DIRECTORY_DOWNLOADS, filename);
            }
            long dmId = downloadManager.enqueue(req);
            nativeAttachDownloadDmId(id, dmId);
            scheduleSaveAll();
            pushDownloadsSnapshot();
            Toast.makeText(this, "Downloading " + filename + " (Menu → Downloads)", Toast.LENGTH_SHORT).show();
            scheduleDownloadPoll(450);
        } catch (Throwable e) {
            String msg = e.getMessage() != null ? e.getMessage() : "Could not enqueue download";
            nativeUpdateDownload(id, -1, "failed", 0, 0, "", "", msg);
            scheduleSaveAll();
            pushDownloadsSnapshot();
            Toast.makeText(this, "Download failed: " + filename, Toast.LENGTH_SHORT).show();
        }
    }

    private void openDownloadedItem(long dmId, String contentUri, String mimeType, String filename) {
        Uri uri = null;
        if (downloadManager != null && dmId >= 0) {
            try {
                uri = downloadManager.getUriForDownloadedFile(dmId);
            } catch (Throwable ignored) {
            }
        }
        if (uri == null && contentUri != null && !contentUri.isEmpty()) {
            try {
                uri = Uri.parse(contentUri);
            } catch (Throwable ignored) {
            }
        }
        if (uri == null) {
            Toast.makeText(this, "File not available: " + filename, Toast.LENGTH_SHORT).show();
            return;
        }
        String mime = (mimeType != null && !mimeType.isEmpty()) ? mimeType : "*/*";
        try {
            Intent open = new Intent(Intent.ACTION_VIEW);
            open.setDataAndType(uri, mime);
            open.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(open);
        } catch (Throwable ignored) {
            try {
                Intent fallback = new Intent(Intent.ACTION_VIEW);
                fallback.setDataAndType(uri, "*/*");
                fallback.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_ACTIVITY_NEW_TASK);
                startActivity(fallback);
            } catch (Throwable ignored2) {
                try {
                    Intent viewAll = new Intent(DownloadManager.ACTION_VIEW_DOWNLOADS);
                    viewAll.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    startActivity(viewAll);
                } catch (Throwable ignored3) {
                    Toast.makeText(this, "No app found to open " + filename, Toast.LENGTH_SHORT).show();
                }
            }
        }
    }

    private void pushDownloadsSnapshot() {
        evalShell("window.__CAIRN_DOWNLOADS__ && window.__CAIRN_DOWNLOADS__(" + nativeDownloadsJson() + ");");
    }

    private void scheduleDownloadPoll(long delayMs) {
        if (!downloadPollScheduled) {
            downloadPollScheduled = true;
            mainHandler.postDelayed(downloadPollTask, delayMs);
        }
    }

    private void pollActiveDownloads() {
        if (downloadManager == null) {
            return;
        }
        boolean anyChanged = false;
        boolean anyTerminal = false;
        int stillActive = 0;
        try {
            JSONObject rootObj = new JSONObject(nativeDownloadsJson());
            JSONArray items = rootObj.optJSONArray("items");
            if (items == null) {
                return;
            }
            for (int i = 0; i < items.length(); i++) {
                JSONObject item = items.getJSONObject(i);
                String curStatus = item.optString("status", "");
                if (!"queued".equals(curStatus) && !"downloading".equals(curStatus)) {
                    continue;
                }
                long id = item.optLong("id", 0);
                long dmId = item.optLong("android_dm_id", -1);
                String filename = item.optString("filename", "download");
                if (dmId < 0) {
                    stillActive++;
                    continue;
                }
                Cursor c = null;
                try {
                    c = downloadManager.query(new DownloadManager.Query().setFilterById(dmId));
                    if (c == null || !c.moveToFirst()) {
                        if (nativeUpdateDownload(id, dmId, "canceled", 0, 0, "", "", "Removed from Downloads")) {
                            anyChanged = true;
                            anyTerminal = true;
                        }
                        continue;
                    }
                    int stCol = c.getColumnIndex(DownloadManager.COLUMN_STATUS);
                    int dlCol = c.getColumnIndex(DownloadManager.COLUMN_BYTES_DOWNLOADED_SO_FAR);
                    int totCol = c.getColumnIndex(DownloadManager.COLUMN_TOTAL_SIZE_BYTES);
                    int uriCol = c.getColumnIndex(DownloadManager.COLUMN_LOCAL_URI);
                    int reasonCol = c.getColumnIndex(DownloadManager.COLUMN_REASON);

                    int dmStatus = stCol >= 0 ? c.getInt(stCol) : DownloadManager.STATUS_PENDING;
                    long dlBytes = dlCol >= 0 ? Math.max(0L, c.getLong(dlCol)) : 0L;
                    long totBytes = totCol >= 0 ? Math.max(0L, c.getLong(totCol)) : 0L;
                    String localUri = (uriCol >= 0 && !c.isNull(uriCol)) ? c.getString(uriCol) : "";
                    int reason = reasonCol >= 0 ? c.getInt(reasonCol) : 0;

                    String nextStatus = "downloading";
                    String err = "";
                    String contentUri = "";
                    if (dmStatus == DownloadManager.STATUS_PENDING) {
                        nextStatus = "queued";
                        stillActive++;
                    } else if (dmStatus == DownloadManager.STATUS_RUNNING
                            || dmStatus == DownloadManager.STATUS_PAUSED) {
                        nextStatus = "downloading";
                        stillActive++;
                    } else if (dmStatus == DownloadManager.STATUS_SUCCESSFUL) {
                        nextStatus = "completed";
                        anyTerminal = true;
                        try {
                            Uri fUri = downloadManager.getUriForDownloadedFile(dmId);
                            if (fUri != null) {
                                contentUri = fUri.toString();
                            }
                        } catch (Throwable ignored) {
                        }
                    } else if (dmStatus == DownloadManager.STATUS_FAILED) {
                        nextStatus = "failed";
                        err = downloadReasonText(reason);
                        anyTerminal = true;
                    }
                    boolean changed = nativeUpdateDownload(id, dmId, nextStatus, dlBytes, totBytes, localUri, contentUri, err);
                    if (changed) {
                        anyChanged = true;
                        if ("completed".equals(nextStatus) && !"completed".equals(curStatus)) {
                            Toast.makeText(this, "Downloaded " + filename, Toast.LENGTH_SHORT).show();
                        } else if ("failed".equals(nextStatus) && !"failed".equals(curStatus)) {
                            Toast.makeText(this, "Download failed: " + filename, Toast.LENGTH_SHORT).show();
                        }
                    }
                } finally {
                    if (c != null) {
                        c.close();
                    }
                }
            }
        } catch (Throwable ignored) {
        }
        if (anyChanged) {
            pushDownloadsSnapshot();
        }
        if (anyTerminal) {
            scheduleSaveAll();
        }
        if (stillActive > 0) {
            scheduleDownloadPoll(600);
        }
    }

    private static String downloadReasonText(int reason) {
        switch (reason) {
            case DownloadManager.ERROR_CANNOT_RESUME:
                return "Cannot resume";
            case DownloadManager.ERROR_DEVICE_NOT_FOUND:
                return "Storage unavailable";
            case DownloadManager.ERROR_FILE_ALREADY_EXISTS:
                return "File already exists";
            case DownloadManager.ERROR_FILE_ERROR:
                return "File write error";
            case DownloadManager.ERROR_HTTP_DATA_ERROR:
                return "Network data error";
            case DownloadManager.ERROR_INSUFFICIENT_SPACE:
                return "Not enough storage";
            case DownloadManager.ERROR_TOO_MANY_REDIRECTS:
                return "Too many redirects";
            case DownloadManager.ERROR_UNHANDLED_HTTP_CODE:
                return "Server rejected download";
            default:
                return reason >= 400 && reason < 600 ? ("HTTP " + reason) : "Download failed";
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        WebView active = tabViews.get(activeTabId);
        if (active != null) {
            active.onResume();
        }
        pollActiveDownloads();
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
        mainHandler.removeCallbacks(downloadPollTask);
        if (downloadReceiver != null) {
            try {
                unregisterReceiver(downloadReceiver);
            } catch (Throwable ignored) {
            }
            downloadReceiver = null;
        }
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
