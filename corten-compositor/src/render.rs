use corten_theme::Palette;
use smithay::backend::renderer::Color32F;
use smithay::utils::{Logical, Rectangle};

/// Smoothly interpolates `current` zoom magnification toward `target` (spring-damped ease-out).
pub fn step_smooth_zoom(current: f64, target: f64) -> f64 {
    let diff = target - current;
    if diff.abs() < 0.002 {
        target
    } else {
        current + diff * 0.24
    }
}

/// Smoothly interpolates scrollable tiling horizontal offset toward target offset.
pub fn step_smooth_scroll(current: f64, target: f64) -> f64 {
    let diff = target - current;
    if diff.abs() < 0.5 {
        target
    } else {
        current + diff * 0.26
    }
}

/// Computes cohesive SSD titlebar background, accent strip, and text RGB colors,
/// gently dimming inactive windows and highlighting sticky/PiP windows.
pub fn compute_titlebar_colors(
    palette: &Palette,
    is_active: bool,
    is_sticky: bool,
) -> (Color32F, [u8; 3], Option<Color32F>) {
    compute_titlebar_colors_blended(palette, if is_active { 1.0 } else { 0.0 }, is_sticky)
}

/// Smoothly blends SSD titlebar colors using continuous `focus_t` (`0.0` = inactive, `1.0` = active).
pub fn compute_titlebar_colors_blended(
    palette: &Palette,
    focus_t: f32,
    is_sticky: bool,
) -> (Color32F, [u8; 3], Option<Color32F>) {
    let t = focus_t.clamp(0.0, 1.0);
    let inactive_r = palette.background.r * 0.92;
    let inactive_g = palette.background.g * 0.92;
    let inactive_b = palette.background.b * 0.92;
    let inactive_a = 0.88_f32;
    let active_r = palette.surface.r;
    let active_g = palette.surface.g;
    let active_b = palette.surface.b;
    let active_a = 0.96_f32;

    let bg = Color32F::new(
        inactive_r + (active_r - inactive_r) * t,
        inactive_g + (active_g - inactive_g) * t,
        inactive_b + (active_b - inactive_b) * t,
        inactive_a + (active_a - inactive_a) * t,
    );

    let lerp_u8 =
        |a: f32, b: f32| -> u8 { ((a + (b - a) * t) * 255.0).round().clamp(0.0, 255.0) as u8 };
    let text_rgb = [
        lerp_u8(palette.text_muted.r, palette.text_primary.r),
        lerp_u8(palette.text_muted.g, palette.text_primary.g),
        lerp_u8(palette.text_muted.b, palette.text_primary.b),
    ];

    let sticky_badge = if is_sticky {
        Some(Color32F::new(
            palette.primary.r,
            palette.primary.g,
            palette.primary.b,
            0.95,
        ))
    } else {
        None
    };
    (bg, text_rgb, sticky_badge)
}

/// Computes smoothly blended top/bottom header plate colors and glass rim RGBA for a window.
pub fn titlebar_gradient_plates(palette: &Palette, focus_t: f32) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let t = focus_t.clamp(0.0, 1.0);
    let (header_bg, _, _) = compute_titlebar_colors_blended(palette, t, false);
    let lift_r = 0.018 + (0.035 - 0.018) * t;
    let lift_g = 0.020 + (0.038 - 0.020) * t;
    let lift_b = 0.025 + (0.048 - 0.025) * t;
    let top_a = 0.95 + (0.98 - 0.95) * t;
    let bg_top = [
        (header_bg.r() + lift_r).min(1.0),
        (header_bg.g() + lift_g).min(1.0),
        (header_bg.b() + lift_b).min(1.0),
        top_a,
    ];
    let bg_bottom = [header_bg.r(), header_bg.g(), header_bg.b(), 0.98];
    let rim = [1.0, 1.0, 1.0, 0.07 + (0.16 - 0.07) * t];
    (bg_top, bg_bottom, rim)
}

/// Smoothly interpolates outer shadow radius, halo radiance, border color, and border width
/// between unfocused (`0.0`) and focused (`1.0`) window states.
pub fn compute_blended_window_rim(
    palette: &Palette,
    focus_t: f32,
    active_border_alpha: f32,
    active_border_w: f32,
    active_halo_radiance: f32,
) -> (i32, [f32; 4], [f32; 4], f32) {
    let t = focus_t.clamp(0.0, 1.0);
    let glow_size = (28.0 + 10.0 * t).round() as i32;
    let halo_color = [
        palette.primary.r,
        palette.primary.g,
        palette.primary.b,
        active_halo_radiance * t,
    ];
    let inactive_rim = [1.0_f32, 1.0_f32, 1.0_f32, 0.09_f32];
    let active_rim = [
        palette.primary.r,
        palette.primary.g,
        palette.primary.b,
        active_border_alpha,
    ];
    let border_color = [
        inactive_rim[0] + (active_rim[0] - inactive_rim[0]) * t,
        inactive_rim[1] + (active_rim[1] - inactive_rim[1]) * t,
        inactive_rim[2] + (active_rim[2] - inactive_rim[2]) * t,
        inactive_rim[3] + (active_rim[3] - inactive_rim[3]) * t,
    ];
    let border_w = 1.0 + (active_border_w - 1.0) * t;
    (glow_size, halo_color, border_color, border_w)
}

/// Applies real-time 1:1 horizontal workspace parallax and vertical Overview/Show-Desktop
/// finger tracking to a window rectangle.
pub fn apply_gesture_window_transform(
    rect: Rectangle<i32, Logical>,
    swipe_dx: f64,
    swipe_dy: f64,
    gesture_active: bool,
) -> Rectangle<i32, Logical> {
    let offset_x = (swipe_dx * 1.4).round() as i32;
    let mut out = rect;
    out.loc.x += offset_x;

    if gesture_active && swipe_dy.abs() > swipe_dx.abs() && swipe_dy.abs() > 4.0 {
        if swipe_dy < 0.0 {
            // Upward swipe: 1:1 preview toward Expose Overview (lift + subtle centered scale)
            let t = (-swipe_dy / 140.0).clamp(0.0, 1.0) as f32;
            let scale = 1.0 - 0.08 * t;
            let new_w = ((out.size.w as f32) * scale).round() as i32;
            let new_h = ((out.size.h as f32) * scale).round() as i32;
            let dw = out.size.w - new_w;
            let dh = out.size.h - new_h;
            out.loc.x += dw / 2;
            out.loc.y += dh / 2 - (36.0 * t).round() as i32;
            out.size.w = new_w.max(32);
            out.size.h = new_h.max(32);
        } else {
            // Downward swipe: 1:1 preview toward Show Desktop
            let t = (swipe_dy / 140.0).clamp(0.0, 1.0) as f32;
            out.loc.y += (72.0 * t).round() as i32;
        }
    }

    out
}

/// Sends a lightweight, non-blocking OSD toast pill to `corten-panel` via D-Bus.
pub fn send_panel_toast(message: &str) {
    let payload = format!("toast:{}", message);
    let _ = std::process::Command::new("busctl")
        .args([
            "--user",
            "call",
            "org.corten.Panel",
            "/org/corten/Panel",
            "org.corten.Panel",
            "TriggerModule",
            "s",
            &payload,
        ])
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use corten_theme::ThemeMode;

    #[test]
    fn test_smooth_zoom_convergence() {
        let mut z = 1.0;
        for _ in 0..40 {
            z = step_smooth_zoom(z, 2.0);
        }
        assert!((z - 2.0).abs() < 1e-6);
    }

    #[test]
    fn test_smooth_scroll_convergence() {
        let mut x = 0.0;
        for _ in 0..40 {
            x = step_smooth_scroll(x, 640.0);
        }
        assert!((x - 640.0).abs() < 1e-6);
    }

    #[test]
    fn test_titlebar_colors_dim_inactive_and_highlight_sticky() {
        let palette = Palette::for_mode(ThemeMode::Dark);
        let (active_bg, active_txt, no_sticky) = compute_titlebar_colors(&palette, true, false);
        let (inactive_bg, inactive_txt, sticky_badge) =
            compute_titlebar_colors(&palette, false, true);
        assert!(active_bg.a() > inactive_bg.a());
        assert!(active_txt[0] > inactive_txt[0]);
        assert!(no_sticky.is_none());
        assert!(sticky_badge.is_some());

        let (mid_bg, mid_txt, _) = compute_titlebar_colors_blended(&palette, 0.5, false);
        assert!(mid_bg.a() > inactive_bg.a() && mid_bg.a() < active_bg.a());
        assert!(mid_txt[0] >= inactive_txt[0] && mid_txt[0] <= active_txt[0]);
    }

    #[test]
    fn test_blended_rim_and_vertical_gesture_transform() {
        let palette = Palette::for_mode(ThemeMode::Dark);
        let (gs0, halo0, bc0, bw0) = compute_blended_window_rim(&palette, 0.0, 0.9, 2.0, 0.16);
        let (gs1, halo1, bc1, bw1) = compute_blended_window_rim(&palette, 1.0, 0.9, 2.0, 0.16);
        assert!(gs1 > gs0);
        assert_eq!(halo0[3], 0.0);
        assert!((halo1[3] - 0.16).abs() < 1e-5);
        assert!(bc1[3] > bc0[3]);
        assert!(bw1 > bw0);

        let rect = Rectangle::new(
            smithay::utils::Point::from((100, 100)),
            smithay::utils::Size::from((800, 600)),
        );
        let up = apply_gesture_window_transform(rect, 0.0, -70.0, true);
        assert!(up.size.w < rect.size.w);
        assert!(up.size.h < rect.size.h);

        let down = apply_gesture_window_transform(rect, 0.0, 70.0, true);
        assert!(down.loc.y > rect.loc.y);
    }
}
