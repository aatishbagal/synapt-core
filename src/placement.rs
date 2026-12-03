// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Aatish Bagal

//! Window placement math shared by Synapt and SynaptClip.
//!
//! Everything here works in physical pixels on the desktop's global coordinate
//! space, where monitors may sit at negative coordinates and carry different
//! scale factors. The apps convert to and from their windowing toolkit only at
//! the boundary, so the logic stays pure and testable on any OS.

use serde::{Deserialize, Serialize};

/// A point in physical pixels on the global desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    /// Horizontal position; may be negative left of the primary monitor.
    pub x: i32,
    /// Vertical position; may be negative above the primary monitor.
    pub y: i32,
}

/// A rectangle in physical pixels on the global desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
}

impl Rect {
    /// Whether the point lies inside the rectangle (right and bottom edges excluded).
    pub fn contains(&self, point: Point) -> bool {
        let (px, py) = (i64::from(point.x), i64::from(point.y));
        let (x, y) = (i64::from(self.x), i64::from(self.y));
        px >= x && py >= y && px < x + i64::from(self.width) && py < y + i64::from(self.height)
    }

    /// Whether the rectangle has no area.
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// A window size in logical (scale-independent) pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LogicalSize {
    /// Width in logical pixels.
    pub width: f64,
    /// Height in logical pixels.
    pub height: f64,
}

/// One connected monitor, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MonitorInfo {
    /// Full bounds of the monitor.
    pub bounds: Rect,
    /// Usable area excluding menu bars, docks and taskbars.
    pub work_area: Rect,
    /// Physical pixels per logical pixel on this monitor.
    pub scale_factor: f64,
    /// Whether the OS reports this monitor as the primary one.
    pub is_primary: bool,
}

impl MonitorInfo {
    /// The area a window is centred in: the work area, or the full bounds when
    /// the platform reports an empty work area.
    pub fn usable_area(&self) -> Rect {
        if self.work_area.is_empty() {
            self.bounds
        } else {
            self.work_area
        }
    }
}

/// Which screen a window should open on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenMode {
    /// The monitor under the mouse cursor.
    #[default]
    Cursor,
    /// The primary monitor.
    Primary,
}

/// The primary monitor, or the first one when none is flagged primary.
fn primary_or_first(monitors: &[MonitorInfo]) -> Option<&MonitorInfo> {
    monitors.iter().find(|m| m.is_primary).or_else(|| monitors.first())
}

/// Pick the monitor a window should open on.
///
/// In cursor mode the monitor containing the cursor wins; a cursor outside every
/// monitor, or no cursor at all, falls back to the primary monitor. Returns None
/// only when there are no monitors.
pub fn pick_monitor(
    monitors: &[MonitorInfo],
    cursor: Option<Point>,
    mode: ScreenMode,
) -> Option<&MonitorInfo> {
    if mode == ScreenMode::Cursor {
        if let Some(point) = cursor {
            if let Some(hit) = monitors.iter().find(|m| m.bounds.contains(point)) {
                return Some(hit);
            }
        }
    }
    primary_or_first(monitors)
}

/// Centre a physical window size inside an area. A window larger than the area
/// is shrunk to fit and placed at the area's origin on that axis.
pub fn center_in(area: Rect, width: u32, height: u32) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    let x = i64::from(area.x) + (i64::from(area.width) - i64::from(width)) / 2;
    let y = i64::from(area.y) + (i64::from(area.height) - i64::from(height)) / 2;
    Rect {
        x: clamp_i32(x),
        y: clamp_i32(y),
        width,
        height,
    }
}

/// Convert a logical size to physical pixels at a scale factor, rounding to the
/// nearest pixel. Invalid scale factors are treated as 1.0.
pub fn to_physical(size: LogicalSize, scale_factor: f64) -> (u32, u32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 { scale_factor } else { 1.0 };
    (to_u32(size.width * scale), to_u32(size.height * scale))
}

/// Full placement: pick the target monitor, size the window for that monitor's
/// scale factor and centre it in the usable area. Returns the frame in physical
/// pixels together with the chosen monitor, or None when there are no monitors.
pub fn place_window(
    monitors: &[MonitorInfo],
    cursor: Option<Point>,
    mode: ScreenMode,
    size: LogicalSize,
) -> Option<(Rect, MonitorInfo)> {
    let monitor = *pick_monitor(monitors, cursor, mode)?;
    let (width, height) = to_physical(size, monitor.scale_factor);
    Some((center_in(monitor.usable_area(), width, height), monitor))
}

fn clamp_i32(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

fn to_u32(value: f64) -> u32 {
    if value.is_finite() && value > 0.0 {
        value.round().min(f64::from(u32::MAX)) as u32
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect { x, y, width, height }
    }

    fn monitor(bounds: Rect, scale_factor: f64, is_primary: bool) -> MonitorInfo {
        MonitorInfo { bounds, work_area: bounds, scale_factor, is_primary }
    }

    fn two_side_by_side() -> Vec<MonitorInfo> {
        vec![
            monitor(rect(0, 0, 2560, 1600), 2.0, true),
            monitor(rect(2560, 0, 1920, 1080), 1.0, false),
        ]
    }

    #[test]
    fn cursor_on_second_monitor_picks_it() {
        let monitors = two_side_by_side();
        let hit = pick_monitor(&monitors, Some(Point { x: 3000, y: 500 }), ScreenMode::Cursor);
        assert_eq!(hit.map(|m| m.bounds.x), Some(2560));
    }

    #[test]
    fn primary_mode_ignores_cursor() {
        let monitors = two_side_by_side();
        let hit = pick_monitor(&monitors, Some(Point { x: 3000, y: 500 }), ScreenMode::Primary);
        assert!(hit.is_some_and(|m| m.is_primary));
    }

    #[test]
    fn cursor_outside_every_monitor_falls_back_to_primary() {
        let monitors = two_side_by_side();
        let hit = pick_monitor(&monitors, Some(Point { x: -5000, y: 9000 }), ScreenMode::Cursor);
        assert!(hit.is_some_and(|m| m.is_primary));
        let none = pick_monitor(&monitors, None, ScreenMode::Cursor);
        assert!(none.is_some_and(|m| m.is_primary));
    }

    #[test]
    fn no_primary_flag_falls_back_to_first() {
        let monitors = vec![monitor(rect(0, 0, 800, 600), 1.0, false)];
        let hit = pick_monitor(&monitors, Some(Point { x: 9999, y: 0 }), ScreenMode::Cursor);
        assert_eq!(hit.map(|m| m.bounds.width), Some(800));
    }

    #[test]
    fn no_monitors_returns_none() {
        assert!(pick_monitor(&[], Some(Point { x: 0, y: 0 }), ScreenMode::Cursor).is_none());
        let size = LogicalSize { width: 680.0, height: 480.0 };
        assert!(place_window(&[], None, ScreenMode::Primary, size).is_none());
    }

    #[test]
    fn monitors_at_negative_coordinates() {
        let monitors = vec![
            monitor(rect(0, 0, 1920, 1080), 1.0, true),
            monitor(rect(-1920, -200, 1920, 1080), 1.0, false),
        ];
        let size = LogicalSize { width: 680.0, height: 480.0 };
        let (frame, chosen) =
            place_window(&monitors, Some(Point { x: -100, y: -150 }), ScreenMode::Cursor, size)
                .expect("placement");
        assert!(!chosen.is_primary);
        assert_eq!(frame, rect(-1920 + 620, -200 + 300, 680, 480));
    }

    #[test]
    fn edges_are_half_open() {
        let monitors = two_side_by_side();
        let at_seam = pick_monitor(&monitors, Some(Point { x: 2560, y: 0 }), ScreenMode::Cursor);
        assert_eq!(at_seam.map(|m| m.bounds.x), Some(2560));
        let last_px = pick_monitor(&monitors, Some(Point { x: 2559, y: 1599 }), ScreenMode::Cursor);
        assert_eq!(last_px.map(|m| m.bounds.x), Some(0));
    }

    #[test]
    fn mixed_scale_factors_size_for_the_target_monitor() {
        let monitors = two_side_by_side();
        let size = LogicalSize { width: 680.0, height: 480.0 };
        let (retina, _) =
            place_window(&monitors, Some(Point { x: 10, y: 10 }), ScreenMode::Cursor, size)
                .expect("placement");
        assert_eq!((retina.width, retina.height), (1360, 960));
        assert_eq!((retina.x, retina.y), (600, 320));
        let (external, _) =
            place_window(&monitors, Some(Point { x: 3000, y: 10 }), ScreenMode::Cursor, size)
                .expect("placement");
        assert_eq!((external.width, external.height), (680, 480));
        assert_eq!((external.x, external.y), (2560 + 620, 300));
    }

    #[test]
    fn fractional_scale_rounds() {
        assert_eq!(to_physical(LogicalSize { width: 680.0, height: 480.0 }, 1.25), (850, 600));
        assert_eq!(to_physical(LogicalSize { width: 680.0, height: 480.0 }, 0.0), (680, 480));
        assert_eq!(to_physical(LogicalSize { width: 680.0, height: 480.0 }, f64::NAN), (680, 480));
    }

    #[test]
    fn window_larger_than_monitor_is_clamped() {
        let frame = center_in(rect(100, 50, 800, 600), 2000, 400);
        assert_eq!(frame, rect(100, 150, 800, 400));
        let both = center_in(rect(-800, -600, 800, 600), 5000, 5000);
        assert_eq!(both, rect(-800, -600, 800, 600));
    }

    #[test]
    fn work_area_excludes_menu_bar_and_empty_work_area_uses_bounds() {
        let mut with_menu = monitor(rect(0, 0, 1000, 1000), 1.0, true);
        with_menu.work_area = rect(0, 50, 1000, 950);
        let frame = center_in(with_menu.usable_area(), 200, 100);
        assert_eq!(frame, rect(400, 475, 200, 100));

        let mut empty = monitor(rect(0, 0, 1000, 1000), 1.0, true);
        empty.work_area = rect(0, 0, 0, 0);
        assert_eq!(empty.usable_area(), rect(0, 0, 1000, 1000));
    }

    #[test]
    fn screen_mode_serde_round_trip() {
        assert_eq!(serde_json::to_string(&ScreenMode::Cursor).ok().as_deref(), Some("\"cursor\""));
        let parsed: ScreenMode = serde_json::from_str("\"primary\"").expect("parse");
        assert_eq!(parsed, ScreenMode::Primary);
        assert_eq!(ScreenMode::default(), ScreenMode::Cursor);
    }

    #[test]
    fn monitor_info_serde_round_trip() {
        let original = two_side_by_side()[1];
        let json = serde_json::to_string(&original).expect("serialize");
        let back: MonitorInfo = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, original);
    }
}
