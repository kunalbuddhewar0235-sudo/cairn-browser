package dev.cairn.browser;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.util.DisplayMetrics;
import android.view.Display;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import java.io.ByteArrayInputStream;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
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
    private static native String nativeCheckUrlSafety(String url);
    private static native String nativeCosmeticCssForHost(String host);
    private static native void nativeOnNavigated(long tabId, String url);
    private static native void nativeOnTitle(long tabId, String title);
    private static native String nativeSyncAdblock();
    private static native String nativeAddGame(String url, String title, String category);
    private static native String nativeCrawl(String url);
    private static native String nativeSeedDemo();
    private static native String nativeLiveSearch(String query);
    private static native void nativeSaveAll();

    private final ExecutorService ioExecutor = Executors.newSingleThreadExecutor();
    private FrameLayout root;
    private FrameLayout contentContainer;
    private FrameLayout fullscreenContainer;
    private WebView shellView;
    private final Map<Long, WebView> tabViews = new HashMap<>();
    private final Map<Long, Boolean> tabPrivate = new HashMap<>();

    private View customFullscreenView = null;
    private WebChromeClient.CustomViewCallback customViewCallback = null;

    private boolean showWeb = false;
    private boolean isFullscreen = false;
    private boolean tabDrawerOpen = false;
    private boolean suggestOpen = false;
    private boolean antiFingerprint = true;
    private long activeTabId = 1;
    private String currentTheme = "dark";
    private float density = 1.0f;
    private int imeBottomPx = 0;
    private int navBottomPx = 0;
    private int statusTopPx = 0;
    private long lastBadgePushMs = 0;

    @SuppressLint({"SetJavaScriptEnabled", "AddJavascriptInterface"})
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        requestHighRefreshRate();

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
        root.addView(fullscreenContainer, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
        ));

        setContentView(root);
        applyThemeBars("dark");
        installImeInsetsListener();

        String shellHtml = nativeInit(getFilesDir().getAbsolutePath());
        String bridgeShim = "<script>window.ipc={postMessage:function(s){if(window.CairnBridge){window.CairnBridge.postMessage(String(s));}}};</script>";
        String patched = shellHtml.replace("<script>", bridgeShim + "<script>");
        shellView.loadDataWithBaseURL("https://cairn.local/", patched, "text/html", "utf-8", null);
    }

    private void installImeInsetsListener() {
        if (Build.VERSION.SDK_INT >= 30) {
            root.setOnApplyWindowInsetsListener((v, insets) -> {
                Insets ime = insets.getInsets(WindowInsets.Type.ime());
                Insets bars = insets.getInsets(WindowInsets.Type.systemBars());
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
                evalShell("window.ipc={postMessage:function(s){window.CairnBridge&&window.CairnBridge.postMessage(String(s));}};");
            }
        });
    }

    private class CairnJsBridge {
        @JavascriptInterface
        public void postMessage(final String rawJson) {
            runOnUiThread(() -> handleRustOps(nativeHandleIpc(rawJson)));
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
                        antiFingerprint = op.optBoolean("anti_fingerprint", true);
                        String theme = op.optString("theme", "dark");
                        if (!theme.equals(currentTheme)) {
                            currentTheme = theme;
                            applyThemeBars(theme);
                        }
                        applyLayout();
                        break;
                    case "bg_sync_adblock":
                        runBg(() -> nativeSyncAdblock());
                        break;
                    case "bg_seed_demo":
                        runBg(() -> nativeSeedDemo());
                        break;
                    case "bg_crawl": {
                        final String url = op.optString("url", "");
                        runBg(() -> nativeCrawl(url));
                        break;
                    }
                    case "bg_live_search": {
                        final String q = op.optString("query", "");
                        new Thread(() -> {
                            final String resJson = nativeLiveSearch(q);
                            runOnUiThread(() -> {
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
        } else {
            exitImmersiveBars();
        }
        updateRootPadding();

        if (customFullscreenView != null) {
            contentContainer.setVisibility(View.GONE);
            shellView.setVisibility(View.GONE);
            fullscreenContainer.setVisibility(View.VISIBLE);
            return;
        }
        fullscreenContainer.setVisibility(View.GONE);
        shellView.setVisibility(View.VISIBLE);

        if (fsActive) {
            contentContainer.setVisibility(View.VISIBLE);
            setContentLayout(ViewGroup.LayoutParams.MATCH_PARENT, 0);
            FrameLayout.LayoutParams pillLp = new FrameLayout.LayoutParams(dp(180), dp(50));
            pillLp.gravity = Gravity.BOTTOM | Gravity.END;
            shellView.setLayoutParams(pillLp);
            shellView.setBackgroundColor(Color.TRANSPARENT);
            showOnlyActiveTab();
        } else if (showWeb) {
            float dockDp = 108f + (tabDrawerOpen ? 46f : 0f) + (suggestOpen ? 182f : 0f);
            int maxDockPx = Math.round(root.getHeight() * 0.65f);
            int dockPx = dp(dockDp);
            if (maxDockPx > dp(112) && dockPx > maxDockPx) {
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
            if (isPrivate) {
                s.setCacheMode(WebSettings.LOAD_NO_CACHE);
                s.setSaveFormData(false);
                s.setGeolocationEnabled(false);
                try {
                    CookieManager.getInstance().setAcceptThirdPartyCookies(wv, false);
                } catch (Throwable ignored) {
                }
            }

            final WebView ref = wv;
            wv.setWebViewClient(new WebViewClient() {
                @Override
                public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                    Uri uri = request.getUrl();
                    if (uri == null) {
                        return null;
                    }
                    String reqUrl = uri.toString();
                    if (!reqUrl.startsWith("http://") && !reqUrl.startsWith("https://")) {
                        return null;
                    }
                    Uri pageUri = null;
                    try {
                        Map<String, String> headers = request.getRequestHeaders();
                        if (headers != null && headers.containsKey("Referer")) {
                            pageUri = Uri.parse(headers.get("Referer"));
                        }
                    } catch (Throwable ignored) {
                    }
                    String pageHost = (pageUri != null && pageUri.getHost() != null) ? pageUri.getHost() : "";
                    if (nativeShouldBlockUrl(reqUrl, pageHost)) {
                        long now = SystemClock.uptimeMillis();
                        if (now - lastBadgePushMs > 200) {
                            lastBadgePushMs = now;
                            runOnUiThread(() -> evalShell(
                                    "window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__(" + nativeStateJson() + ");"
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
                            || low.startsWith("file:") || low.startsWith("data:")) {
                        evalShell("window.__CAIRN_SAFETY_WARN__ && window.__CAIRN_SAFETY_WARN__(\"Blocked unsafe navigation.\");");
                        return true;
                    }
                    if (low.startsWith("http://") || low.startsWith("https://")) {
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
                        if (nativeShouldBlockUrl(target, "")) {
                            return true;
                        }
                        nativeOnNavigated(tabId, target);
                        return false;
                    }
                    return true;
                }

                @Override
                public void onPageFinished(WebView view, String loadedUrl) {
                    nativeOnNavigated(tabId, loadedUrl);
                    String title = view.getTitle();
                    if (title != null && !title.isEmpty()) {
                        nativeOnTitle(tabId, title);
                    }
                    String host = "";
                    try {
                        Uri u = Uri.parse(loadedUrl);
                        if (u.getHost() != null) {
                            host = u.getHost();
                        }
                    } catch (Throwable ignored) {
                    }
                    String css = nativeCosmeticCssForHost(host);
                    String js = buildPageInjectionJs(css, antiFingerprint);
                    ref.evaluateJavascript(js, null);
                    evalShell("window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__(" + nativeStateJson() + ");");
                }
            });

            wv.setWebChromeClient(new WebChromeClient() {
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

        if (!url.equals(wv.getUrl())) {
            if (antiFingerprint) {
                Map<String, String> headers = new HashMap<>();
                headers.put("DNT", "1");
                headers.put("Sec-GPC", "1");
                wv.loadUrl(url, headers);
            } else {
                wv.loadUrl(url);
            }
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
                ic.hide(android.view.WindowInsets.Type.statusBars() | android.view.WindowInsets.Type.navigationBars());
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
                ic.show(android.view.WindowInsets.Type.statusBars() | android.view.WindowInsets.Type.navigationBars());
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

    @Override
    public void onBackPressed() {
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
        if (showWeb) {
            WebView active = tabViews.get(activeTabId);
            if (active != null && active.canGoBack()) {
                active.goBack();
                return;
            }
            handleRustOps(nativeHandleIpc("{\"type\":\"go_back\"}"));
            return;
        }
        super.onBackPressed();
    }

    private void scheduleSaveAll() {
        if (!ioExecutor.isShutdown()) {
            ioExecutor.execute(MainActivity::nativeSaveAll);
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        scheduleSaveAll();
    }

    @Override
    protected void onDestroy() {
        if (!ioExecutor.isShutdown()) {
            ioExecutor.execute(MainActivity::nativeSaveAll);
            ioExecutor.shutdown();
        }
        for (WebView wv : tabViews.values()) {
            wv.destroy();
        }
        tabViews.clear();
        if (shellView != null) {
            shellView.destroy();
        }
        super.onDestroy();
    }
}
