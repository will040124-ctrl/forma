//! Semantic zoom: continuous camera mapping + hysteretic discrete tiers.
//!
//! Geometry is always continuous (`Camera`); content tiers are discrete and
//! change only across `threshold ± band`, so zoom jitter near a threshold
//! cannot flip the visible tier.

use forma_motion::{MotionPreset, Spring};
use forma_layout::MorphRect;

/// Discrete content tier chosen by zoom level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticLevel {
    /// Far view: the collection.
    Collection,
    /// Mid view: individual objects.
    Object,
    /// Near view: object detail.
    Detail,
    /// Deep view: a single focused object.
    Focus,
}

impl SemanticLevel {
    pub const COUNT: usize = 4;

    pub fn index(self) -> usize {
        match self {
            SemanticLevel::Collection => 0,
            SemanticLevel::Object => 1,
            SemanticLevel::Detail => 2,
            SemanticLevel::Focus => 3,
        }
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            0 => SemanticLevel::Collection,
            1 => SemanticLevel::Object,
            2 => SemanticLevel::Detail,
            _ => SemanticLevel::Focus,
        }
    }
}

/// Continuous crossfade between two adjacent tiers.
///
/// `weight` 0 is fully `from`, 1 is fully `to`. Outside every transition band
/// `from == to` and `weight == 0`, so callers can mix unconditionally without
/// branching on whether a transition is active.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SemanticBlend {
    pub from: SemanticLevel,
    pub to: SemanticLevel,
    pub weight: f32,
}

impl SemanticBlend {
    /// Interpolates by `weight`. Sizes, opacities and offsets all mix through
    /// this so a tier change reads as one continuous move.
    pub fn mix(self, from_value: f32, to_value: f32) -> f32 {
        from_value + (to_value - from_value) * self.weight
    }
}

/// Threshold machine with hysteresis.
///
/// `raw_level` switches exactly at the thresholds (what a naive zoom would
/// show). `update` is the visible tier: it climbs only above `T + band` and
/// descends only below `T − band`.
#[derive(Clone, Copy, Debug)]
pub struct SemanticZoom {
    thresholds: [f32; 3],
    band: f32,
    blend_widths: [f32; 3],
    level: SemanticLevel,
}

impl SemanticZoom {
    /// Panics if the thresholds are not strictly increasing.
    pub fn new(thresholds: [f32; 3], band: f32) -> Self {
        assert!(
            thresholds[0] < thresholds[1] && thresholds[1] < thresholds[2],
            "semantic zoom thresholds must be strictly increasing"
        );
        Self {
            thresholds,
            band: band.max(0.0),
            blend_widths: [0.12; 3],
            level: SemanticLevel::Collection,
        }
    }

    pub fn thresholds(&self) -> [f32; 3] {
        self.thresholds
    }

    pub fn band(&self) -> f32 {
        self.band
    }

    pub fn level(&self) -> SemanticLevel {
        self.level
    }

    pub fn raw_level(&self, zoom: f32) -> SemanticLevel {
        let mut index = 0;
        while index < 3 && zoom >= self.thresholds[index] {
            index += 1;
        }
        SemanticLevel::from_index(index)
    }

    pub fn blend_widths(&self) -> [f32; 3] {
        self.blend_widths
    }

    /// Crossfade width around each threshold. The default `[0.12; 3]` suits the
    /// usual `[0.7, 1.2, 2.0]` thresholds; other zoom scales need their own.
    pub fn set_blend_widths(&mut self, widths: [f32; 3]) {
        self.blend_widths = widths.map(|w| if w.is_finite() { w.max(0.0) } else { 0.0 });
    }

    /// Continuous tier weights, centred on each threshold: at `zoom == T` the
    /// weight is exactly 0.5.
    ///
    /// Deliberately **not** hysteretic. A crossfade has no discrete flip to
    /// flicker, so hysteresis would only make the weight jump. This is the raw
    /// continuous view; [`level`](Self::level) stays the hysteretic discrete
    /// view. Pick one strategy per surface rather than mixing them.
    pub fn blend(&self, zoom: f32) -> SemanticBlend {
        let settled = |level: SemanticLevel| SemanticBlend {
            from: level,
            to: level,
            weight: 0.0,
        };
        if !zoom.is_finite() {
            return settled(SemanticLevel::Collection);
        }

        // When bands overlap the nearest threshold centre wins, so the result
        // never depends on iteration order.
        let mut best: Option<(usize, f32, f32)> = None;
        for (index, &threshold) in self.thresholds.iter().enumerate() {
            let width = self.blend_widths[index];
            if width <= 0.0 {
                continue;
            }
            let distance = (zoom - threshold).abs();
            // Tolerance keeps the exact upper edge inside the band, so the weight
            // reaches 1.0 instead of dropping back to a settled 0.0 on float noise.
            if distance > width * 0.5 + 1e-6 {
                continue;
            }
            let closer = match best {
                Some((_, nearest, _)) => distance < nearest,
                None => true,
            };
            if closer {
                let weight = (zoom - (threshold - width * 0.5)) / width;
                best = Some((index, distance, weight));
            }
        }

        match best {
            Some((index, _, weight)) => SemanticBlend {
                from: SemanticLevel::from_index(index),
                to: SemanticLevel::from_index(index + 1),
                weight: weight.clamp(0.0, 1.0),
            },
            None => settled(self.raw_level(zoom)),
        }
    }

    /// Advances the hysteretic tier for the given zoom. Returns `true` when
    /// the visible tier changed.
    pub fn update(&mut self, zoom: f32) -> bool {
        let mut index = self.level.index();
        while index < 3 && zoom > self.thresholds[index] + self.band {
            index += 1;
        }
        while index > 0 && zoom < self.thresholds[index - 1] - self.band {
            index -= 1;
        }
        let changed = index != self.level.index();
        self.level = SemanticLevel::from_index(index);
        changed
    }

    /// Sets the hysteresis half-width. Call `update` afterwards to re-evaluate
    /// the tier against the current zoom.
    pub fn set_band(&mut self, band: f32) {
        self.band = band.max(0.0);
    }

    /// Moves one threshold by `delta`, clamped to `[lo, hi]` and kept at least
    /// `min_gap` away from its neighbours. Returns the resulting threshold.
    pub fn adjust_threshold(
        &mut self,
        index: usize,
        delta: f32,
        min_gap: f32,
        lo: f32,
        hi: f32,
    ) -> f32 {
        let index = index.min(2);
        let min_gap = min_gap.max(0.0);
        let lower = if index == 0 {
            lo
        } else {
            (self.thresholds[index - 1] + min_gap).max(lo)
        };
        let upper = if index == 2 {
            hi
        } else {
            (self.thresholds[index + 1] - min_gap).min(hi)
        };
        if lower > upper {
            return self.thresholds[index];
        }
        self.thresholds[index] = (self.thresholds[index] + delta).clamp(lower, upper);
        self.thresholds[index]
    }
}

/// 2D spatial canvas: spring-driven zoom/center, pan inertia, culling and
/// transformed hit testing. This is the camera side of a SpatialCanvas; the
/// caller owns the world content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialCanvas {
    pub viewport: [f32; 2],
    pub zoom: Spring,
    pub center: [Spring; 2],
    /// World units per second added to the center target after a pan release.
    pub inertia: [f32; 2],
    pub min_zoom: f32,
    pub max_zoom: f32,
    /// Inertia decay rate (1/s).
    pub friction: f32,
    bounded_springs: bool,
}

impl SpatialCanvas {
    pub fn new(
        viewport: [f32; 2],
        zoom: f32,
        center: [f32; 2],
        min_zoom: f32,
        max_zoom: f32,
    ) -> Self {
        let min_zoom = min_zoom.max(1e-3);
        let max_zoom = max_zoom.max(min_zoom + 1e-3);
        let (kz, cz, mz) = MotionPreset::Focus.spring();
        let (kc, cc, mc) = MotionPreset::Natural.spring();
        Self {
            viewport,
            zoom: Spring::new(zoom.clamp(min_zoom, max_zoom), kz, cz, mz),
            center: [
                Spring::new(center[0], kc, cc, mc),
                Spring::new(center[1], kc, cc, mc),
            ],
            inertia: [0.0, 0.0],
            min_zoom,
            max_zoom,
            friction: 3.2,
            bounded_springs: false,
        }
    }

    /// Keeps camera springs from overshooting or moving away from a new target.
    pub fn with_bounded_springs(mut self) -> Self {
        self.bounded_springs = true;
        self.zoom = self.zoom.with_critical_damping();
        self.center = self.center.map(Spring::with_critical_damping);
        self
    }

    fn retarget_axis(bounded: bool, axis: &mut Spring, target: f32) {
        if bounded {
            axis.retarget_bounded(target);
        } else {
            axis.retarget(target);
        }
    }

    pub fn retarget_center(&mut self, center: [f32; 2]) {
        for (axis, target) in self.center.iter_mut().zip(center) {
            Self::retarget_axis(self.bounded_springs, axis, target);
        }
    }

    pub fn camera(&self) -> Camera {
        Camera::new(self.viewport, self.zoom.position, self.center_now())
    }

    pub fn center_now(&self) -> [f32; 2] {
        [self.center[0].position, self.center[1].position]
    }

    pub fn world_to_screen(&self, world: [f32; 2]) -> [f32; 2] {
        self.camera().world_to_screen(world)
    }

    pub fn screen_to_world(&self, screen: [f32; 2]) -> [f32; 2] {
        self.camera().screen_to_world(screen)
    }

    /// World-space bounds currently inside the viewport.
    pub fn visible_bounds(&self) -> [f32; 4] {
        let zoom = self.zoom.position.max(1e-4);
        let center = self.center_now();
        let half_w = self.viewport[0] * 0.5 / zoom;
        let half_h = self.viewport[1] * 0.5 / zoom;
        [
            center[0] - half_w,
            center[1] - half_h,
            center[0] + half_w,
            center[1] + half_h,
        ]
    }

    /// Moves the camera opposite to a screen-space drag, so content follows
    /// the pointer. Cancels inertia.
    pub fn pan_by(&mut self, screen_delta: [f32; 2]) {
        let zoom = self.zoom.target.clamp(self.min_zoom, self.max_zoom);
        self.inertia = [0.0, 0.0];
        self.retarget_center([
            self.center[0].target - screen_delta[0] / zoom,
            self.center[1].target - screen_delta[1] / zoom,
        ]);
    }

    pub fn set_inertia(&mut self, world_velocity: [f32; 2]) {
        self.inertia = world_velocity;
    }

    /// Converts screen-space release velocity (px/s) into clamped world-space pan inertia.
    pub fn fling_screen(&mut self, screen_velocity: [f32; 2]) {
        let zoom = self.zoom.target.clamp(self.min_zoom, self.max_zoom);
        let max_speed = 2400.0 / zoom;
        let vx = (-screen_velocity[0] / zoom).clamp(-max_speed, max_speed);
        let vy = (-screen_velocity[1] / zoom).clamp(-max_speed, max_speed);
        self.inertia = [vx, vy];
    }

    pub fn stop_inertia(&mut self) {
        self.inertia = [0.0, 0.0];
    }

    pub fn zoom_to(&mut self, zoom: f32) {
        let target = zoom.clamp(self.min_zoom, self.max_zoom);
        Self::retarget_axis(self.bounded_springs, &mut self.zoom, target);
    }

    /// Zooms while keeping the world point under `screen` fixed.
    pub fn zoom_at(&mut self, zoom: f32, screen: [f32; 2]) {
        let zoom = zoom.clamp(self.min_zoom, self.max_zoom);
        let camera = Camera::new(
            self.viewport,
            self.zoom.target.clamp(self.min_zoom, self.max_zoom),
            [self.center[0].target, self.center[1].target],
        );
        let center = camera.anchored_center(zoom, screen);
        self.zoom_to(zoom);
        self.retarget_center(center);
    }

    /// Centers `world` and zooms to `zoom`, clearing inertia.
    pub fn focus(&mut self, world: [f32; 2], zoom: f32) {
        self.stop_inertia();
        self.zoom_to(zoom);
        self.retarget_center(world);
    }

    /// Moves to the current target immediately, clearing velocity and inertia.
    /// Returns whether the visible camera changed.
    pub fn settle_to_target(&mut self) -> bool {
        let zoom = self.zoom.target.clamp(self.min_zoom, self.max_zoom);
        let changed = self.zoom.position != zoom
            || self.center.iter().any(|axis| axis.position != axis.target);
        self.stop_inertia();
        self.zoom.target = zoom;
        self.zoom.position = zoom;
        self.zoom.velocity = 0.0;
        for axis in &mut self.center {
            axis.position = axis.target;
            axis.velocity = 0.0;
        }
        changed
    }

    /// Advances inertia, zoom and center springs. Returns true while moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        let mut active = false;
        let speed = (self.inertia[0] * self.inertia[0] + self.inertia[1] * self.inertia[1]).sqrt();
        if speed > 1.0 {
            self.retarget_center([
                self.center[0].target + self.inertia[0] * dt,
                self.center[1].target + self.inertia[1] * dt,
            ]);
            let decay = (-self.friction * dt).exp();
            self.inertia = [self.inertia[0] * decay, self.inertia[1] * decay];
            active = true;
        } else if speed > 0.0 {
            self.inertia = [0.0, 0.0];
        }
        if self.bounded_springs {
            active |= self.zoom.step_to_rest(dt, 0.00005, 0.001);
            for spring in &mut self.center {
                active |= spring.step_to_rest(dt, 0.005, 0.05);
            }
            return active;
        }
        if !self.zoom.is_settled(0.0005, 0.01) {
            self.zoom.step(dt);
            active = true;
        }
        for spring in &mut self.center {
            if !spring.is_settled(0.02, 0.5) {
                spring.step(dt);
                active = true;
            }
        }
        active
    }

    /// Hit test in world space after transform: `screen` is transformed back
    /// through the current camera, then compared with the world rect.
    pub fn hit_rect(&self, screen: [f32; 2], rect: MorphRect) -> bool {
        let world = self.screen_to_world(screen);
        world[0] >= rect.x
            && world[0] <= rect.x + rect.w
            && world[1] >= rect.y
            && world[1] <= rect.y + rect.h
    }

    /// Superellipse hit test in world space: `|x/a|^n + |y/b|^n ≤ 1`.
    pub fn hit_superellipse(
        &self,
        screen: [f32; 2],
        rect: MorphRect,
        exponent: f32,
    ) -> bool {
        let world = self.screen_to_world(screen);
        let half = [rect.w * 0.5, rect.h * 0.5];
        if half[0] <= 0.0 || half[1] <= 0.0 {
            return false;
        }
        let cx = rect.x + half[0];
        let cy = rect.y + half[1];
        let nx = ((world[0] - cx) / half[0]).abs();
        let ny = ((world[1] - cy) / half[1]).abs();
        nx.powf(exponent.clamp(1.0, 8.0)) + ny.powf(exponent.clamp(1.0, 8.0)) <= 1.0
    }

    /// True when the world rect intersects the visible world bounds.
    pub fn is_visible(&self, rect: &MorphRect) -> bool {
        let b = self.visible_bounds();
        rect.x + rect.w >= b[0]
            && rect.x <= b[2]
            && rect.y + rect.h >= b[1]
            && rect.y <= b[3]
    }
}

/// Screen-space camera: `screen = viewport/2 + (world − center)·zoom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub zoom: f32,
    pub center: [f32; 2],
    pub viewport: [f32; 2],
}

impl Camera {
    pub fn new(viewport: [f32; 2], zoom: f32, center: [f32; 2]) -> Self {
        Self {
            zoom: zoom.max(1e-4),
            center,
            viewport,
        }
    }

    pub fn world_to_screen(&self, world: [f32; 2]) -> [f32; 2] {
        [
            self.viewport[0] * 0.5 + (world[0] - self.center[0]) * self.zoom,
            self.viewport[1] * 0.5 + (world[1] - self.center[1]) * self.zoom,
        ]
    }

    pub fn screen_to_world(&self, screen: [f32; 2]) -> [f32; 2] {
        [
            self.center[0] + (screen[0] - self.viewport[0] * 0.5) / self.zoom,
            self.center[1] + (screen[1] - self.viewport[1] * 0.5) / self.zoom,
        ]
    }

    /// Camera center that keeps the world point under `screen` fixed while the
    /// zoom changes to `zoom`.
    pub fn anchored_center(&self, zoom: f32, screen: [f32; 2]) -> [f32; 2] {
        let world = self.screen_to_world(screen);
        let zoom = zoom.max(1e-4);
        [
            world[0] - (screen[0] - self.viewport[0] * 0.5) / zoom,
            world[1] - (screen[1] - self.viewport[1] * 0.5) / zoom,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zoom() -> SemanticZoom {
        SemanticZoom::new([1.30, 2.05, 2.80], 0.06)
    }

    #[test]
    fn raw_level_switches_exactly_at_thresholds() {
        let machine = zoom();
        assert_eq!(machine.raw_level(1.299), SemanticLevel::Collection);
        assert_eq!(machine.raw_level(1.30), SemanticLevel::Object);
        assert_eq!(machine.raw_level(2.05), SemanticLevel::Detail);
        assert_eq!(machine.raw_level(2.80), SemanticLevel::Focus);
        assert_eq!(machine.raw_level(3.20), SemanticLevel::Focus);
    }

    #[test]
    fn visible_level_needs_the_full_band_to_climb() {
        let mut machine = zoom();
        assert!(!machine.update(1.31));
        assert_eq!(machine.raw_level(1.31), SemanticLevel::Object);
        assert_eq!(machine.level(), SemanticLevel::Collection);

        assert!(machine.update(1.37));
        assert_eq!(machine.level(), SemanticLevel::Object);
    }

    #[test]
    fn visible_level_needs_the_full_band_to_descend() {
        let mut machine = zoom();
        assert!(machine.update(1.40));
        assert_eq!(machine.level(), SemanticLevel::Object);

        assert!(!machine.update(1.26));
        assert_eq!(machine.level(), SemanticLevel::Object);
        assert!(machine.update(1.23));
        assert_eq!(machine.level(), SemanticLevel::Collection);
    }

    #[test]
    fn zero_band_matches_raw_level() {
        let mut machine = SemanticZoom::new([1.30, 2.05, 2.80], 0.0);
        assert!(machine.update(1.31));
        assert_eq!(machine.level(), machine.raw_level(1.31));
        assert!(machine.update(1.29));
        assert_eq!(machine.level(), machine.raw_level(1.29));
    }

    #[test]
    fn chatter_inside_band_does_not_flip_visible_level() {
        let mut machine = zoom();
        machine.update(1.36);
        let mut raw_flips = 0;
        let mut visible_flips = 0;
        let mut last_raw = machine.raw_level(1.36);
        for i in 0..20 {
            let z = if i % 2 == 0 { 1.264 } else { 1.336 };
            let raw = machine.raw_level(z);
            if raw != last_raw {
                raw_flips += 1;
                last_raw = raw;
            }
            if machine.update(z) {
                visible_flips += 1;
            }
        }
        assert!(raw_flips >= 19);
        assert_eq!(visible_flips, 0);
    }

    #[test]
    fn climbing_supports_large_jumps() {
        let mut machine = zoom();
        assert!(machine.update(3.0));
        assert_eq!(machine.level(), SemanticLevel::Focus);
        assert!(machine.update(0.6));
        assert_eq!(machine.level(), SemanticLevel::Collection);
    }

    #[test]
    fn adjust_threshold_keeps_neighbour_gap() {
        let mut machine = zoom();
        let t0 = machine.adjust_threshold(0, 1.0, 0.15, 0.75, 3.1);
        assert!((t0 - 1.90).abs() < 1e-6);
        assert!(t0 < machine.thresholds()[1]);
        let t1 = machine.adjust_threshold(1, -2.0, 0.15, 0.75, 3.1);
        assert!((t1 - 2.05).abs() < 1e-6);
        assert!(t1 > machine.thresholds()[0] + 0.149);
    }

    #[test]
    fn anchored_zoom_keeps_pointer_world_point_fixed() {
        let camera = Camera::new([760.0, 480.0], 0.72, [500.0, 380.0]);
        let pointer = [150.0, 157.5];
        let world = camera.screen_to_world(pointer);
        let center = camera.anchored_center(1.48, pointer);
        let next = Camera::new([760.0, 480.0], 1.48, center);
        let screen = next.world_to_screen(world);
        assert!((screen[0] - pointer[0]).abs() < 1e-3);
        assert!((screen[1] - pointer[1]).abs() < 1e-3);
        assert!((center[0] - 336.1).abs() < 0.2);
        assert!((center[1] - 321.2).abs() < 0.2);
    }

    #[test]
    fn world_screen_roundtrip() {
        let camera = Camera::new([760.0, 480.0], 2.538, [600.0, 365.0]);
        for world in [[0.0, 0.0], [500.0, 380.0], [1000.0, 760.0]] {
            let screen = camera.world_to_screen(world);
            let back = camera.screen_to_world(screen);
            assert!((back[0] - world[0]).abs() < 1e-3);
            assert!((back[1] - world[1]).abs() < 1e-3);
        }
    }

    fn canvas() -> SpatialCanvas {
        SpatialCanvas::new([760.0, 480.0], 1.0, [500.0, 380.0], 0.4, 3.0)
    }

    #[test]
    fn pan_moves_the_target_against_the_drag() {
        let mut c = canvas();
        let before = [c.center[0].target, c.center[1].target];
        c.pan_by([100.0, 50.0]);
        assert!((c.center[0].target - (before[0] - 100.0)).abs() < 1e-3);
        assert!((c.center[1].target - (before[1] - 50.0)).abs() < 1e-3);
    }

    #[test]
    fn zoom_at_keeps_pointer_world_point_fixed() {
        let mut c = canvas();
        let pointer = [150.0, 157.5];
        let world = c.screen_to_world(pointer);
        c.zoom_at(2.0, pointer);
        let target_camera = Camera::new(
            c.viewport,
            c.zoom.target,
            [c.center[0].target, c.center[1].target],
        );
        let screen = target_camera.world_to_screen(world);
        assert!((screen[0] - pointer[0]).abs() < 0.5);
        assert!((screen[1] - pointer[1]).abs() < 0.5);
    }

    #[test]
    fn settle_to_target_stops_zoom_pan_and_inertia() {
        let mut canvas = SpatialCanvas::new([800.0, 480.0], 1.0, [0.0, 0.0], 0.5, 2.0);
        canvas.focus([40.0, -20.0], 1.5);
        canvas.step(1.0 / 60.0);
        canvas.set_inertia([200.0, 100.0]);

        assert!(canvas.settle_to_target());
        assert_eq!(canvas.camera().zoom, 1.5);
        assert_eq!(canvas.center_now(), [40.0, -20.0]);
        assert_eq!(canvas.zoom.velocity, 0.0);
        assert_eq!(canvas.inertia, [0.0; 2]);
        assert!(!canvas.step(1.0 / 60.0));
        assert!(!canvas.settle_to_target());
    }

    #[test]
    fn focus_centers_and_zooms_with_springs() {
        let mut c = canvas();
        c.focus([200.0, 300.0], 1.8);
        for _ in 0..300 {
            c.step(1.0 / 60.0);
        }
        assert!((c.center_now()[0] - 200.0).abs() < 0.1);
        assert!((c.center_now()[1] - 300.0).abs() < 0.1);
        assert!((c.zoom.position - 1.8).abs() < 0.01);
        assert!(!c.step(1.0 / 60.0));
    }

    #[test]
    fn bounded_camera_reverses_without_crossing_zoom_or_center_targets() {
        let mut camera = canvas().with_bounded_springs();
        for (center, zoom, frames) in [
            ([240.0, -60.0], 1.8, 5),
            ([45.0, 20.0], 0.85, 3),
            ([80.0, -15.0], 1.25, 80),
        ] {
            camera.focus(center, zoom);
            for frame in 0..frames {
                let before = [camera.zoom.position, camera.center[0].position, camera.center[1].position];
                camera.step([0.008, 0.017, 0.041][frame % 3]);
                let after = [
                    camera.zoom.position,
                    camera.center[0].position,
                    camera.center[1].position,
                ];
                for ((from, to), position) in before
                    .into_iter()
                    .zip([zoom, center[0], center[1]])
                    .zip(after)
                {
                    assert!((from.min(to)..=from.max(to)).contains(&position));
                }
            }
        }
        assert_eq!(camera.zoom.position, 1.25);
        assert_eq!(camera.center_now(), [80.0, -15.0]);
        assert!(!camera.step(1.0 / 60.0));
    }

    #[test]
    fn inertia_moves_then_decays() {
        let mut c = canvas();
        let before = c.center[0].target;
        c.set_inertia([800.0, 0.0]);
        assert!(c.step(1.0 / 60.0));
        assert!(c.center[0].target > before);
        let mut steps = 0;
        while c.step(1.0 / 60.0) && steps < 600 {
            steps += 1;
        }
        assert!(steps < 600);
        assert_eq!(c.inertia, [0.0, 0.0]);
        assert!(c.center[0].target > before + 100.0);
    }

    #[test]
    fn culling_uses_the_visible_world_bounds() {
        let c = SpatialCanvas::new([760.0, 480.0], 1.0, [0.0, 0.0], 0.4, 3.0);
        let b = c.visible_bounds();
        assert!((b[0] + 380.0).abs() < 0.01);
        assert!((b[2] - 380.0).abs() < 0.01);
        assert!(c.is_visible(&MorphRect::new(-10.0, -10.0, 50.0, 50.0)));
        assert!(!c.is_visible(&MorphRect::new(500.0, 500.0, 10.0, 10.0)));
    }

    #[test]
    fn hit_testing_respects_the_camera_transform() {
        let c = SpatialCanvas::new([760.0, 480.0], 2.0, [100.0, 100.0], 0.4, 3.0);
        let rect = MorphRect::new(80.0, 80.0, 40.0, 40.0);
        // World (100,100) projects to the viewport center.
        assert!(c.hit_rect([380.0, 240.0], rect));
        assert!(!c.hit_rect([20.0, 20.0], rect));
    }

    #[test]
    fn superellipse_hit_test_cuts_the_corners() {
        let c = SpatialCanvas::new([760.0, 480.0], 1.0, [50.0, 50.0], 0.4, 3.0);
        let rect = MorphRect::new(0.0, 0.0, 100.0, 100.0);
        // Viewport center maps to world (50,50).
        assert!(c.hit_superellipse([380.0, 240.0], rect, 4.0));
        assert!(c.hit_superellipse([425.0, 240.0], rect, 4.0));
        assert!(!c.hit_superellipse([425.0, 285.0], rect, 4.0));
    }

    #[test]
    fn stop_inertia_freezes_the_target() {
        let mut c = canvas();
        c.set_inertia([600.0, 0.0]);
        c.stop_inertia();
        let target = c.center[0].target;
        c.step(1.0 / 60.0);
        assert_eq!(c.inertia, [0.0, 0.0]);
        assert_eq!(c.center[0].target, target);
    }

    /* ─────────── continuous blend ─────────── */

    fn blend_machine() -> SemanticZoom {
        let mut machine = SemanticZoom::new([0.7, 1.2, 2.0], 0.06);
        machine.set_blend_widths([0.20, 0.20, 0.40]);
        machine
    }

    #[test]
    fn blend_is_settled_outside_every_band() {
        let machine = blend_machine();
        for z in [0.1, 0.5, 0.95, 1.05, 1.5, 2.5] {
            let b = machine.blend(z);
            assert_eq!(b.from, b.to, "zoom {z} should be settled");
            assert_eq!(b.weight, 0.0);
            assert_eq!(b.from, machine.raw_level(z), "must agree with raw_level");
        }
    }

    #[test]
    fn blend_is_half_at_the_threshold() {
        let machine = blend_machine();
        let b = machine.blend(0.7);
        assert_eq!(b.from, SemanticLevel::Collection);
        assert_eq!(b.to, SemanticLevel::Object);
        assert!((b.weight - 0.5).abs() < 1e-6, "got {}", b.weight);
    }

    #[test]
    fn blend_reaches_both_band_edges() {
        let machine = blend_machine();
        let low = machine.blend(0.6);
        assert_eq!((low.from, low.to), (SemanticLevel::Collection, SemanticLevel::Object));
        assert!(low.weight.abs() < 1e-6, "got {}", low.weight);
        let high = machine.blend(0.8);
        assert!((high.weight - 1.0).abs() < 1e-6, "got {}", high.weight);
    }

    #[test]
    fn blend_is_monotonic_across_a_band() {
        let machine = blend_machine();
        let mut previous = -1.0;
        for step in 0..=20 {
            let z = 0.6 + step as f32 * 0.01;
            let w = machine.blend(z).weight;
            assert!(w >= previous - 1e-6, "weight went backwards at {z}");
            previous = w;
        }
    }

    #[test]
    fn blend_covers_every_transition() {
        let machine = blend_machine();
        let pairs = [
            (0.7, SemanticLevel::Collection, SemanticLevel::Object),
            (1.2, SemanticLevel::Object, SemanticLevel::Detail),
            (2.0, SemanticLevel::Detail, SemanticLevel::Focus),
        ];
        for (z, from, to) in pairs {
            let b = machine.blend(z);
            assert_eq!((b.from, b.to), (from, to), "at zoom {z}");
        }
    }

    #[test]
    fn blend_ignores_hysteresis_history() {
        let mut machine = blend_machine();
        let before = machine.blend(0.72);
        // Drive the discrete tier around; the continuous view must not move.
        machine.update(2.5);
        machine.update(0.1);
        machine.update(1.25);
        assert_eq!(machine.blend(0.72), before);
    }

    #[test]
    fn zero_width_disables_a_transition() {
        let mut machine = blend_machine();
        machine.set_blend_widths([0.0, 0.20, 0.40]);
        let b = machine.blend(0.7);
        assert_eq!(b.from, b.to);
        assert_eq!(b.from, machine.raw_level(0.7));
    }

    #[test]
    fn overlapping_bands_pick_the_nearest_threshold() {
        let mut machine = SemanticZoom::new([0.7, 1.2, 2.0], 0.06);
        machine.set_blend_widths([1.0, 1.0, 0.4]);
        // zoom 1.0 is inside both bands: 0.3 from 0.7 but only 0.2 from 1.2.
        let b = machine.blend(1.0);
        assert_eq!((b.from, b.to), (SemanticLevel::Object, SemanticLevel::Detail));
        // And the mirror case: 0.9 is 0.2 from 0.7, 0.3 from 1.2.
        let b = machine.blend(0.9);
        assert_eq!((b.from, b.to), (SemanticLevel::Collection, SemanticLevel::Object));
    }

    #[test]
    fn blend_survives_non_finite_zoom_and_widths() {
        let mut machine = blend_machine();
        let b = machine.blend(f32::NAN);
        assert_eq!(b.from, SemanticLevel::Collection);
        assert_eq!(b.weight, 0.0);
        machine.set_blend_widths([f32::NAN, -1.0, 0.4]);
        assert_eq!(machine.blend_widths()[0], 0.0);
        assert_eq!(machine.blend_widths()[1], 0.0);
    }

    #[test]
    fn mix_interpolates_by_weight() {
        let machine = blend_machine();
        let b = machine.blend(0.7);
        assert!((b.mix(18.0, 30.0) - 24.0).abs() < 1e-4);
        let settled = machine.blend(0.2);
        assert_eq!(settled.mix(18.0, 30.0), 18.0);
    }

    #[test]
    fn blend_equals_a_linear_ramp_over_its_band() {
        // An app that fades over [0.66, 0.84] and [0.86, 1.00] expresses those as
        // band centres 0.75 / 0.93 with widths 0.18 / 0.14. The blend must
        // reproduce its hand-computed weights exactly, so adopting it is a
        // no-op for the rendered result.
        let mut machine = SemanticZoom::new([0.75, 0.93, 2.0], 0.06);
        machine.set_blend_widths([0.18, 0.14, 0.40]);
        for step in 0..=40 {
            let z = 0.55 + step as f32 * 0.015;
            let expected_mid = ((z - 0.66) / 0.18).clamp(0.0, 1.0);
            let b = machine.blend(z);
            if b.from == SemanticLevel::Collection && b.to == SemanticLevel::Object {
                assert!(
                    (b.weight - expected_mid).abs() < 1e-5,
                    "mid weight at {z}: {} vs {expected_mid}",
                    b.weight
                );
            }
        }
        for step in 0..=20 {
            let z = 0.84 + step as f32 * 0.01;
            let expected_near = ((z - 0.86) / 0.14).clamp(0.0, 1.0);
            let b = machine.blend(z);
            if b.from == SemanticLevel::Object && b.to == SemanticLevel::Detail {
                assert!(
                    (b.weight - expected_near).abs() < 1e-5,
                    "near weight at {z}: {} vs {expected_near}",
                    b.weight
                );
            }
        }
    }

    #[test]
    fn fling_screen_maps_opposite_world_velocity_and_clamps() {
        let mut canvas = SpatialCanvas::new([800.0, 600.0], 2.0, [0.0, 0.0], 0.5, 4.0);
        canvas.fling_screen([400.0, -200.0]);
        assert!((canvas.inertia[0] + 200.0).abs() < 1e-4);
        assert!((canvas.inertia[1] - 100.0).abs() < 1e-4);

        canvas.fling_screen([100_000.0, -100_000.0]);
        assert!((canvas.inertia[0].abs() - 1200.0).abs() < 1e-4);
        assert!((canvas.inertia[1].abs() - 1200.0).abs() < 1e-4);
    }
}
