//! Reproducible performance benchmark for Cairn Browser rendering, adblock, and motion (Section 4L).
//! Run with: `cargo test --release --test perf_bench -- --nocapture`

use std::time::Instant;

use cairn_browser::adblock::AdBlockEngine;
use cairn_browser::motion::benchmark_120fps;
use cairn_engine::CairnPageEngine;

#[test]
fn bench_cairn_browser_render_and_adblock() {
    // 1. Adblock compile + 1,000 lookup latency.
    let mut rules = String::with_capacity(200_000);
    for i in 0..4_000 {
        rules.push_str(&format!("||adnet{i}.example.invalid^\n"));
    }
    for i in 0..1_000 {
        rules.push_str(&format!(
            "||tracker{i}.invalid/collect/v{i}.js$third-party\n"
        ));
    }
    let mut ab = AdBlockEngine::new();
    let t_ab_comp = Instant::now();
    let added = ab.ingest_list_text("easylist", &rules);
    let ab_comp_ms = t_ab_comp.elapsed().as_secs_f64() * 1000.0;

    let mut blocked = 0usize;
    let t_ab_chk = Instant::now();
    for i in 0..1_000 {
        let u = format!("https://tracker{i}.invalid/collect/v{i}.js");
        if ab.check_url(&u, Some("publisher.test")).blocked {
            blocked += 1;
        }
    }
    let ab_chk_us = t_ab_chk.elapsed().as_micros();

    // 2. HTML5 -> CSS -> Layout -> Boa JS -> tiny-skia first render & 20 scroll frames.
    let mut body = String::new();
    for i in 0..30 {
        body.push_str(&format!(
            r#"<div class="card"><h2 id="h{i}">Card {i}</h2><p>Independent pure-Rust browser rendering benchmark content line {i}.</p></div>"#
        ));
    }
    let html = format!(
        r#"<!doctype html><html><head><title>Perf Bench</title>
        <style>
          body {{ margin: 0; padding: 12px; background: #000000; color: #f5f5f5; }}
          .card {{ padding: 12px; margin-bottom: 10px; background: #16181d; border-radius: 10px; }}
          h2 {{ color: #34d399; margin: 0 0 4px 0; }}
        </style></head><body>{body}
        <script>document.getElementById('h0').textContent = 'Card 0 (JS)';</script>
        </body></html>"#
    );

    let mut page = CairnPageEngine::new(true, true, false);
    let t_load = Instant::now();
    let res = page.load_html(
        "https://bench.local/",
        &html,
        720,
        1280,
        2.0,
        true,
        false,
        |_, _| true,
    );
    let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(res.width, 720);

    let mut scroll_times_us: Vec<u128> = Vec::with_capacity(20);
    for i in 0..20 {
        page.scroll_by((i % 5) as f32 * 40.0);
        let t0 = Instant::now();
        let _px = page.render_frame(720, 1280, 2.0, true);
        scroll_times_us.push(t0.elapsed().as_micros());
    }
    scroll_times_us.sort_unstable();
    let scroll_p50_us = scroll_times_us[10];
    let scroll_p95_us = scroll_times_us[19];

    // 3. 120Hz motion scheduler benchmark.
    let mot = benchmark_120fps(600);

    println!(
        "CAIRN_BROWSER_BENCH ab_added={added} ab_blocked={blocked} ab_compile_ms={ab_comp_ms:.2} ab_1000_lookup_us={ab_chk_us} page_load_ms={load_ms:.2} scroll_p50_us={scroll_p50_us} scroll_p95_us={scroll_p95_us} motion_p99_us={} motion_fps_cap={:.0}",
        mot.p99_us, mot.avg_fps_capacity
    );
}
