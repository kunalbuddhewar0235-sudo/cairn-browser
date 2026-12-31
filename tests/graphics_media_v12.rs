use cairn_engine::CairnPageEngine;
use cairn_media::clearkey::{ClearKeySession, KeySystemStatus, query_key_system};
use cairn_media::video::{
    YuvPlanes, decode_av1_chunk, decode_h264_annex_b, decode_vp8_frame, decode_vp9_chunk,
    yuv_to_rgba,
};
use cairn_media::{CodecSupport, can_play_type};

#[test]
fn js_webgl_glsl_vm_webgpu_and_clearkey_eme_work_end_to_end() {
    let mut engine = CairnPageEngine::new(true, true, false);
    let html = r#"<!doctype html><html><body>
        <canvas id="gl" width="32" height="32"></canvas>
        <script>
            const c = document.getElementById('gl');
            const gl = c.getContext('webgl2');
            const vs = gl.createShader(gl.VERTEX_SHADER);
            gl.shaderSource(vs, '#version 300 es\nlayout(location=0) in vec2 p; out vec2 vP; void main(){ vP = p; gl_Position = vec4(p, 0.0, 1.0); }');
            const fs = gl.createShader(gl.FRAGMENT_SHADER);
            gl.shaderSource(fs, '#version 300 es\nin vec2 vP; uniform float uBoost; out vec4 frag; void main(){ if (vP.x < 0.0) { discard; } frag = vec4(clamp(uBoost, 0.0, 1.0), 0.2, 0.8, 1.0); }');
            gl.compileShader(vs);
            gl.compileShader(fs);
            const prog = gl.createProgram();
            gl.attachShader(prog, vs);
            gl.attachShader(prog, fs);
            gl.linkProgram(prog);
            gl.useProgram(prog);
            gl.uniform1f(gl.getUniformLocation(prog, 'uBoost'), 0.9);
            const buf = gl.createBuffer();
            gl.bindBuffer(gl.ARRAY_BUFFER, buf);
            gl.bufferData(gl.ARRAY_BUFFER, [-1,-1, 1,-1, 1,1, -1,-1, 1,1, -1,1], gl.STATIC_DRAW);
            gl.enableVertexAttribArray(0);
            gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 8, 0);
            gl.clearColor(0, 0, 0, 1);
            gl.clear(gl.COLOR_BUFFER_BIT);
            gl.drawArrays(gl.TRIANGLES, 0, 6);
            const pxLeft = gl.readPixels(4, 16, 1, 1, 0, 0);
            const pxRight = gl.readPixels(28, 16, 1, 1, 0, 0);
            console.log('GL_L=' + pxLeft[0] + ' GL_R=' + pxRight[0] + ' REN=' + gl.getParameter(gl.RENDERER));

            navigator.gpu.requestAdapter({ forceFallbackAdapter: true }).then(function(a) {
                return a.requestDevice().then(function(d) {
                    const b1 = d.createBuffer({ size: 4, usage: 1 });
                    const b2 = d.createBuffer({ size: 4, usage: 2 });
                    d.queue.writeBuffer(b1, 0, new Uint8Array([7, 8, 9, 10]));
                    const enc = d.createCommandEncoder();
                    enc.copyBufferToBuffer(b1, 0, b2, 0, 4);
                    d.queue.submit([enc.finish()]);
                    const out = new Uint8Array(b2.getMappedRange());
                    const sm = d.createShaderModule({ code: '@compute @workgroup_size(1) fn main() {}' });
                    const bad = d.createShaderModule({ code: '@compute @workgroup_size(1) fn main() { let x: u32 = true; }' });
                    const gpuCtx = c.getContext('webgpu');
                    gpuCtx.configure({ device: d });
                    return sm.compilationInfo().then(function(ci) {
                        return bad.compilationInfo().then(function(bci) {
                            console.log('GPU_COPY=' + out[2] + ' WGSL_ERRS=' + ci.messages.length + ' BAD_ERRS=' + bci.messages.length + ' HAS_TEX=' + Boolean(gpuCtx.getCurrentTexture()));
                        });
                    });
                });
            });

            navigator.requestMediaKeySystemAccess('org.w3.clearkey', [{}]).then((acc) => {
                console.log('EME_CK=' + acc.keySystem);
            });
            navigator.requestMediaKeySystemAccess('com.widevine.alpha', [{}]).catch((e) => {
                console.log('EME_WV=REJECTED');
            });
        </script>
    </body></html>"#;

    let res = engine.load_html("cairn://test", html, 320, 240, 1.0, true, false, |_, _| {
        true
    });
    let logs = res.console_logs.join(" | ");
    assert!(logs.contains("GL_L=0"), "discard failed: {logs}");
    assert!(logs.contains("GL_R=229"), "GLSL uniform1f failed: {logs}");
    assert!(
        logs.contains("CairnEngine WebGL-GLSL-VM"),
        "renderer mismatch: {logs}"
    );
    assert!(
        logs.contains("GPU_COPY=9"),
        "WebGPU buffer copy failed: {logs}"
    );
    assert!(
        logs.contains("WGSL_ERRS=0")
            && logs.contains("BAD_ERRS=1")
            && logs.contains("HAS_TEX=true"),
        "real naga WGSL validation / webgpu canvas failed: {logs}"
    );
    assert!(
        logs.contains("EME_CK=org.w3.clearkey"),
        "ClearKey rejected: {logs}"
    );
    assert!(
        logs.contains("EME_WV=REJECTED"),
        "Widevine must reject: {logs}"
    );
}

#[test]
fn pure_rust_video_codecs_and_clearkey_matrix_are_honest() {
    assert_eq!(
        can_play_type("video/webm; codecs=vp8"),
        CodecSupport::SupportedPureRustVideo
    );
    assert_eq!(
        can_play_type("video/webm; codecs=vp09.00.10.08"),
        CodecSupport::SupportedPureRustVideo
    );
    assert_eq!(
        can_play_type("video/mp4; codecs=av01.0.04M.08"),
        CodecSupport::SupportedPureRustVideo
    );
    assert_eq!(
        can_play_type("video/mp4; codecs=avc1.42E01E"),
        CodecSupport::SupportedPureRustVideo
    );
    assert_eq!(
        can_play_type("video/mp4; widevine"),
        CodecSupport::UnsupportedDrm
    );

    assert_eq!(
        query_key_system("org.w3.clearkey"),
        KeySystemStatus::SupportedClearKey
    );
    assert_eq!(
        query_key_system("com.widevine.alpha"),
        KeySystemStatus::UnsupportedProprietaryDrm
    );

    let frame = yuv_to_rgba(YuvPlanes {
        width: 4,
        height: 4,
        y: &[128; 16],
        y_stride: 4,
        u: &[128; 4],
        v: &[128; 4],
        uv_stride: 2,
        sub_x: true,
        sub_y: true,
    });
    assert_eq!(frame.rgba.len(), 64);
    assert!(decode_vp8_frame(b"invalid", 0).is_err());
    assert!(decode_vp9_chunk(b"invalid", 0).is_err());
    let av1 = decode_av1_chunk(b"invalid", 0);
    assert!(av1.is_err() || av1.unwrap().is_empty());
    let h264 = decode_h264_annex_b(b"\x00\x00\x00\x01\x67bad");
    assert!(h264.is_err() || h264.unwrap().is_empty());

    let mut ck = ClearKeySession::new();
    ck.add_key([0u8; 16], [1u8; 16]);
    let ct = ck
        .decrypt_cenc_aes128_ctr(&[0u8; 16], &[2u8; 16], b"hello-cairn")
        .unwrap();
    let pt = ck
        .decrypt_cenc_aes128_ctr(&[0u8; 16], &[2u8; 16], &ct)
        .unwrap();
    assert_eq!(pt, b"hello-cairn");
}

#[test]
fn simulated_android_viewport_keyboard_and_lifecycle_pipeline() {
    let mut eng = CairnPageEngine::new(true, true, false);
    let html = r#"<!doctype html><html><body style="margin:0;background:#000;color:#fff;">
        <div id="status">init</div>
        <script>
            var seen = [];
            window.addEventListener('keydown', function(e) {
                seen.push(e.key + ':D');
                document.getElementById('status').textContent = seen.join(',');
            });
            window.addEventListener('keyup', function(e) {
                seen.push(e.key + ':U');
                document.getElementById('status').textContent = seen.join(',');
            });
        </script>
    </body></html>"#;
    // Simulate Android portrait mobile surface (1080x2200 dpr 2.0) -> desktop toggle (1280x720 dpr 1.0)
    let _ = eng.load_html(
        "https://example.invalid/game",
        html,
        1080,
        2200,
        2.0,
        true,
        false,
        |_, _| true,
    );
    eng.send_key("ArrowUp", "ArrowUp", true);
    eng.send_key("ArrowUp", "ArrowUp", false);
    eng.send_key(" ", "Space", true);
    let mobile_px = eng.render_frame_slice(1080, 1948, 2.0, true);
    assert_eq!(mobile_px.len(), 1080 * 1948 * 4);
    let desktop_px = eng.render_frame_slice(1280, 720, 1.0, true);
    assert_eq!(desktop_px.len(), 1280 * 720 * 4);
    // Simulate LowMemory / Pause / Resume
    eng.suspend();
    eng.resume();
    let after_resume = eng.render_frame_slice(1080, 1948, 2.0, true);
    assert_eq!(after_resume.len(), 1080 * 1948 * 4);
    assert_eq!(
        eng.dom.get_element_by_id("status").map(|_| true),
        Some(true)
    );
}

#[test]
fn reader_mode_media_controls_and_webgpu_lifecycle_end_to_end() {
    let mut eng = CairnPageEngine::new(true, true, false);
    let html = r#"<!doctype html><html><head><title>Article</title></head><body>
        <nav>Skip Nav Menu</nav>
        <h1>Main Heading</h1>
        <h2>Sub Heading</h2>
        <p>Clean body paragraph extracted without clutter.</p>
        <script>
          const out = [];
          navigator.gpu.requestAdapter({ forceFallbackAdapter: true }).then(async a => {
            const dev = await a.requestDevice();
            const b = dev.createBuffer({ size: 16, usage: 0 });
            const bgl = dev.createBindGroupLayout({ entries: [] });
            const _pl = dev.createPipelineLayout({ bindGroupLayouts: [bgl] });
            const bg = dev.createBindGroup({ layout: bgl, entries: [{ binding: 0, resource: { buffer: b } }] });
            const cs = dev.createShaderModule({ code: '@compute @workgroup_size(1) fn main() {}' });
            const pipe = dev.createComputePipeline({ compute: { module: cs, entryPoint: 'main' } });
            const enc = dev.createCommandEncoder();
            const pass = enc.beginComputePass();
            pass.setPipeline(pipe);
            pass.setBindGroup(0, bg);
            pass.end();
            const t = dev.createTexture({ size: [8, 8] });
            b.destroy();
            t.destroy();
            const lostPromise = dev.lost.then(info => console.log('LOST=' + info.reason));
            dev.destroy();
            await lostPromise;
            console.log('BG_ID=' + (bg._id > 0));
          });
        </script>
    </body></html>"#;
    let res = eng.load_html(
        "https://example.invalid/post",
        html,
        720,
        1280,
        2.0,
        true,
        false,
        |_, _| true,
    );
    let logs = res.console_logs.join(" | ");
    assert!(
        logs.contains("LOST=destroyed"),
        "device.lost failed: {logs}"
    );
    assert!(
        logs.contains("BG_ID=true"),
        "createBindGroup failed: {logs}"
    );

    let reader = eng.extract_reader_html(true, "#34d399");
    assert!(reader.contains("Main Heading"));
    assert!(reader.contains("Clean body paragraph"));
    assert!(reader.contains("Contents"));
    assert!(!reader.contains("Skip Nav Menu"));

    eng.dispatch_media_control("speed_15");
    eng.dispatch_media_control("mute");
}
