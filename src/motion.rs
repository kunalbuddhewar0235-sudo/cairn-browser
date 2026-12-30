//! Smooth 120 FPS spring-damper animation engine (target frame time: 8.333 ms).
//!
//! Uses semi-implicit Euler integration clamped with sub-stepping so transitions
//! stay silky smooth at up to 120 Hz (or higher refresh rates) and never explode
//! after window suspension or frame hiccups.

use std::time::{Duration, Instant};

/// Target display refresh rate cap (120 FPS).
pub const TARGET_FPS: u32 = 120;
/// Target frame duration at 120 FPS (~8.333 ms).
pub const TARGET_FRAME_TIME: Duration = Duration::from_nanos(8_333_333);

/// Critically-damped / mildly snappy spring state for UI transforms.
#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f64,
    pub velocity: f64,
    pub target: f64,
    pub stiffness: f64,
    pub damping: f64,
    pub mass: f64,
}

impl Spring {
    pub fn new(initial: f64, stiffness: f64, damping: f64) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            stiffness,
            damping,
            mass: 1.0,
        }
    }

    /// Snappy spring tuned for tab switches, thumb-bar drawers, and buttons.
    pub fn snappy(initial: f64) -> Self {
        Self::new(initial, 420.0, 34.0)
    }

    /// Smooth spring tuned for Steam-like game tile zoom and fullscreen transitions.
    pub fn gentle(initial: f64) -> Self {
        Self::new(initial, 260.0, 26.0)
    }

    pub fn set_target(&mut self, target: f64) {
        self.target = target;
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < 0.0008 && self.velocity.abs() < 0.001
    }

    /// Advance the spring by `dt_secs` using sub-stepping for numerical stability.
    pub fn step(&mut self, dt_secs: f64) -> f64 {
        let clamped_dt = dt_secs.clamp(0.0, 0.05);
        let max_substep = 1.0 / 240.0;
        let mut remaining = clamped_dt;

        while remaining > 0.0 {
            let h = remaining.min(max_substep);
            let force = -self.stiffness * (self.value - self.target);
            let drag = -self.damping * self.velocity;
            let accel = (force + drag) / self.mass;
            self.velocity += accel * h;
            self.value += self.velocity * h;
            remaining -= h;
        }

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }
        self.value
    }
}

/// Animated state coordinator for Cairn Browser's major transitions.
#[derive(Debug, Clone)]
pub struct MotionState {
    pub theme_blend: Spring, // 0.0 = pure dark (#000000), 1.0 = pure light (#FFFFFF)
    pub game_mode_blend: Spring, // 0.0 = browser, 1.0 = Steam-like Game Mode
    pub tab_drawer: Spring,  // 0.0 = closed, 1.0 = open
    pub add_game_sheet: Spring, // 0.0 = closed, 1.0 = open
    pub adblock_sheet: Spring, // 0.0 = closed, 1.0 = open
    pub fullscreen_blend: Spring, // 0.0 = windowed, 1.0 = fullscreen
}

impl MotionState {
    pub fn new(light_mode: bool) -> Self {
        Self {
            theme_blend: Spring::gentle(if light_mode { 1.0 } else { 0.0 }),
            game_mode_blend: Spring::snappy(0.0),
            tab_drawer: Spring::snappy(0.0),
            add_game_sheet: Spring::snappy(0.0),
            adblock_sheet: Spring::snappy(0.0),
            fullscreen_blend: Spring::gentle(0.0),
        }
    }

    pub fn step_all(&mut self, dt_secs: f64) {
        self.theme_blend.step(dt_secs);
        self.game_mode_blend.step(dt_secs);
        self.tab_drawer.step(dt_secs);
        self.add_game_sheet.step(dt_secs);
        self.adblock_sheet.step(dt_secs);
        self.fullscreen_blend.step(dt_secs);
    }

    pub fn any_active(&self) -> bool {
        !(self.theme_blend.is_settled()
            && self.game_mode_blend.is_settled()
            && self.tab_drawer.is_settled()
            && self.add_game_sheet.is_settled()
            && self.adblock_sheet.is_settled()
            && self.fullscreen_blend.is_settled())
    }
}

/// Summary metrics from a 120 FPS frame-pacing benchmark.
#[derive(Debug, Clone)]
pub struct FrameBenchReport {
    pub frames: usize,
    pub target_fps: u32,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
    pub avg_fps_capacity: f64,
    pub missed_budget_frames: usize,
}

/// Benchmark spring-physics animation frames against the 120 FPS (8.333 ms) frame budget.
pub fn benchmark_120fps(frames: usize) -> FrameBenchReport {
    let n = frames.max(10);
    let mut motion = MotionState::new(false);
    let dt = 1.0 / TARGET_FPS as f64;
    let mut samples_us = Vec::with_capacity(n);
    let mut missed = 0usize;

    for i in 0..n {
        if i % 120 == 0 {
            motion
                .theme_blend
                .set_target(if (i / 120) % 2 == 0 { 1.0 } else { 0.0 });
            motion
                .game_mode_blend
                .set_target(if (i / 120) % 2 == 0 { 1.0 } else { 0.0 });
            motion
                .tab_drawer
                .set_target(if (i / 120) % 3 == 0 { 1.0 } else { 0.0 });
            motion
                .add_game_sheet
                .set_target(if (i / 120) % 4 == 0 { 1.0 } else { 0.0 });
            motion
                .fullscreen_blend
                .set_target(if (i / 120) % 5 == 0 { 1.0 } else { 0.0 });
        }
        let t0 = Instant::now();
        // Simulate updating 6 chrome springs + 24 Steam-like game tile hover springs per frame.
        motion.step_all(dt);
        let mut tile_acc = 0.0;
        for tile in 0..24 {
            let mut s = Spring::snappy(0.0);
            s.set_target(1.0 + (tile as f64) * 0.01);
            tile_acc += s.step(dt);
        }
        std::hint::black_box(tile_acc);
        let elapsed = t0.elapsed();
        if elapsed > TARGET_FRAME_TIME {
            missed += 1;
        }
        samples_us.push(elapsed.as_nanos() as u64 / 1000);
    }

    samples_us.sort_unstable();
    let avg_us: f64 = samples_us.iter().map(|&x| x as f64).sum::<f64>() / n as f64;
    let avg_fps_capacity = if avg_us > 0.0 {
        1_000_000.0 / avg_us
    } else {
        120_000.0
    };

    FrameBenchReport {
        frames: n,
        target_fps: TARGET_FPS,
        p50_us: samples_us[n / 2],
        p95_us: samples_us[(n * 95) / 100],
        p99_us: samples_us[(n * 99) / 100],
        max_us: samples_us[n - 1],
        avg_fps_capacity,
        missed_budget_frames: missed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_cleanly_at_120hz() {
        let mut s = Spring::snappy(0.0);
        s.set_target(1.0);
        for _ in 0..240 {
            s.step(1.0 / 120.0);
        }
        assert!(s.is_settled());
        assert!((s.value - 1.0).abs() < 0.001);
    }

    #[test]
    fn spring_handles_huge_dt_without_exploding() {
        let mut s = Spring::gentle(0.0);
        s.set_target(1.0);
        let v = s.step(10.0);
        assert!(v.is_finite());
        assert!((0.0..=1.5).contains(&v));
    }
}
