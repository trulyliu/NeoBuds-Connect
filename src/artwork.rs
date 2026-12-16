//! Original procedural vector artwork and minimal icons matching the dark matte
//! aesthetic of the NeoBuds Evo companion interface.

use std::f32::consts::PI;

use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, CornerRadius, Shape, Stroke, Vec2};

use crate::protocol::{AncMode, EarSide};

/// Draw the hero composition for the main screen: two floating matte-dark earbuds
/// above a sculpted pebble charging case with a glowing white front LED bar.
pub fn draw_hero_earbuds_and_case(
    painter: &Painter,
    rect: Rect,
    left_online: bool,
    right_online: bool,
    case_online: bool,
) {
    let cx = rect.center().x;
    let cy = rect.center().y;
    let scale = (rect.width().min(rect.height()) / 245.0).clamp(0.8, 1.35);

    // Subtle soft ground shadow beneath the charging case only (pure matte backdrop like reference)
    painter.rect_filled(
        Rect::from_center_size(
            Pos2::new(cx, cy + 96.0 * scale),
            Vec2::new(118.0 * scale, 14.0 * scale),
        ),
        CornerRadius::same(7),
        Color32::from_rgba_unmultiplied(0, 0, 0, 90),
    );

    // Floating Left & Right earbuds
    let bud_y = cy - 42.0 * scale;
    draw_floating_earbud(
        painter,
        Pos2::new(cx - 27.0 * scale, bud_y),
        scale * 0.96,
        true,
        left_online,
    );
    draw_floating_earbud(
        painter,
        Pos2::new(cx + 27.0 * scale, bud_y),
        scale * 0.96,
        false,
        right_online,
    );

    // Charging case below
    draw_charging_case(painter, Pos2::new(cx, cy + 56.0 * scale), scale, case_online);
}

fn draw_floating_earbud(
    painter: &Painter,
    origin: Pos2,
    s: f32,
    is_left: bool,
    online: bool,
) {
    let dir = if is_left { -1.0 } else { 1.0 };
    let dim = if online { 1.0 } else { 0.45 };
    let col = |r: u8, g: u8, b: u8, a: u8| -> Color32 {
        Color32::from_rgba_unmultiplied(
            (r as f32 * dim) as u8,
            (g as f32 * dim) as u8,
            (b as f32 * dim) as u8,
            a,
        )
    };

    // Subtle drop shadow
    painter.circle_filled(
        origin + Vec2::new(dir * 2.0 * s, 26.0 * s),
        18.0 * s,
        Color32::from_rgba_unmultiplied(0, 0, 0, 55),
    );

    // Silicone ear tip (outer side)
    let tip_center = origin + Vec2::new(dir * 21.0 * s, -8.0 * s);
    painter.circle_filled(tip_center, 11.5 * s, col(24, 25, 28, 255));
    painter.circle_filled(
        tip_center + Vec2::new(-dir * 1.5 * s, -2.5 * s),
        6.5 * s,
        col(42, 44, 48, 190),
    );

    // Acoustic bulb body
    let head_center = origin + Vec2::new(dir * 9.0 * s, -12.0 * s);
    painter.circle_filled(head_center, 15.5 * s, col(36, 38, 42, 255));
    painter.circle_filled(
        head_center + Vec2::new(dir * 2.0 * s, -4.0 * s),
        10.5 * s,
        col(58, 61, 67, 210),
    );
    painter.circle_filled(
        head_center + Vec2::new(-dir * 3.0 * s, 4.0 * s),
        8.0 * s,
        col(20, 21, 24, 210),
    );

    // Sculpted angled stem (polygon)
    let stem_pts = vec![
        origin + Vec2::new(-dir * 4.0 * s, -20.0 * s),
        origin + Vec2::new(dir * 11.0 * s, -14.0 * s),
        origin + Vec2::new(dir * 17.0 * s, 32.0 * s),
        origin + Vec2::new(dir * 10.5 * s, 38.0 * s),
        origin + Vec2::new(dir * 2.0 * s, 35.0 * s),
        origin + Vec2::new(-dir * 5.0 * s, -10.0 * s),
    ];
    painter.add(Shape::convex_polygon(
        stem_pts,
        col(54, 57, 63, 255),
        Stroke::new(1.0 * s, col(92, 96, 104, 170)),
    ));

    // Inner metallic highlight facet along the stem
    let highlight_pts = vec![
        origin + Vec2::new(dir * 1.0 * s, -12.0 * s),
        origin + Vec2::new(dir * 8.0 * s, -10.0 * s),
        origin + Vec2::new(dir * 13.0 * s, 30.0 * s),
        origin + Vec2::new(dir * 6.5 * s, 32.0 * s),
    ];
    painter.add(Shape::convex_polygon(
        highlight_pts,
        col(76, 80, 88, 175),
        Stroke::NONE,
    ));

    // Dark recessed acoustic vent near top of stem
    let vent_a = origin + Vec2::new(dir * 2.5 * s, -14.5 * s);
    let vent_b = origin + Vec2::new(dir * 6.0 * s, -8.0 * s);
    painter.line_segment(
        [vent_a, vent_b],
        Stroke::new(3.6 * s, col(14, 15, 17, 255)),
    );
    painter.line_segment(
        [vent_a + Vec2::new(dir * 1.2 * s, 0.0), vent_b + Vec2::new(dir * 1.2 * s, 0.0)],
        Stroke::new(1.0 * s, col(110, 115, 124, 160)),
    );

    // Bottom charging pin trim
    painter.line_segment(
        [
            origin + Vec2::new(dir * 5.0 * s, 34.0 * s),
            origin + Vec2::new(dir * 13.5 * s, 33.5 * s),
        ],
        Stroke::new(1.8 * s, col(125, 130, 138, 180)),
    );
}

fn draw_charging_case(painter: &Painter, center: Pos2, s: f32, case_online: bool) {
    let w = 148.0 * s;
    let h = 84.0 * s;
    let case_rect = Rect::from_center_size(center, Vec2::new(w, h));
    let rad = (h * 0.48) as u8;

    // Outer dark shell
    painter.rect_filled(case_rect, CornerRadius::same(rad), Color32::from_rgb(14, 15, 17));

    // Sculpted matte-graphite body
    let body = case_rect.shrink2(Vec2::new(2.0 * s, 2.0 * s));
    painter.rect_filled(
        body,
        CornerRadius::same((h * 0.46) as u8),
        Color32::from_rgb(26, 27, 30),
    );

    // Smooth upper-dome metallic reflection
    let upper = Rect::from_center_size(
        center - Vec2::new(0.0, h * 0.14),
        Vec2::new(w * 0.86, h * 0.50),
    );
    painter.rect_filled(
        upper,
        CornerRadius::same((h * 0.25) as u8),
        Color32::from_rgba_unmultiplied(68, 71, 78, 42),
    );

    // Central darker satin stripe (characteristic twin-tone matte/gloss pebble shell)
    let center_band = Rect::from_center_size(center, Vec2::new(w * 0.56, h * 0.95));
    painter.rect_filled(
        center_band,
        CornerRadius::same((h * 0.34) as u8),
        Color32::from_rgba_unmultiplied(16, 17, 19, 130),
    );

    // Subtle specular highlight along top center
    let top_spec = Rect::from_center_size(
        center - Vec2::new(0.0, h * 0.30),
        Vec2::new(w * 0.50, h * 0.18),
    );
    painter.rect_filled(
        top_spec,
        CornerRadius::same((h * 0.09) as u8),
        Color32::from_rgba_unmultiplied(120, 124, 132, 34),
    );

    // Subtle lid seam
    let seam_y = center.y + 4.0 * s;
    painter.line_segment(
        [
            Pos2::new(case_rect.left() + 8.0 * s, seam_y),
            Pos2::new(case_rect.right() - 8.0 * s, seam_y),
        ],
        Stroke::new(1.2 * s, Color32::from_rgba_unmultiplied(6, 7, 8, 220)),
    );

    // Rim outline
    painter.rect_stroke(
        case_rect,
        CornerRadius::same(rad),
        Stroke::new(1.0 * s, Color32::from_rgba_unmultiplied(92, 96, 104, 58)),
        egui::StrokeKind::Inside,
    );

    // Front recessed LED slot + crisp white horizontal indicator bar
    let led_y = center.y + 10.5 * s;
    let led_w = 46.0 * s;
    let led_alpha = if case_online { 255 } else { 230 };
    painter.rect_filled(
        Rect::from_center_size(Pos2::new(center.x, led_y), Vec2::new(led_w + 10.0 * s, 8.5 * s)),
        CornerRadius::same(4),
        Color32::from_rgba_unmultiplied(235, 242, 255, 32),
    );
    painter.rect_filled(
        Rect::from_center_size(Pos2::new(center.x, led_y), Vec2::new(led_w, 2.8 * s)),
        CornerRadius::same(2),
        Color32::from_rgba_unmultiplied(245, 248, 255, led_alpha),
    );
}

/// Draw a larger single matte earbud with a concentric glowing blue pressure-touch
/// indicator on the stem (matching Picture 2).
pub fn draw_single_earbud_touch_diagram(painter: &Painter, rect: Rect, side: EarSide) {
    let center = rect.center();
    let s = (rect.height() / 160.0).clamp(0.85, 1.35);
    let is_left = side == EarSide::Left;
    let dir = if is_left { -1.0 } else { 1.0 };

    // Ear tip (smooth dark matte oval)
    let tip = center + Vec2::new(dir * 34.0 * s, -16.0 * s);
    painter.circle_filled(tip, 19.0 * s, Color32::from_rgb(22, 23, 26));
    painter.circle_filled(
        tip + Vec2::new(-dir * 3.0 * s, -4.0 * s),
        12.0 * s,
        Color32::from_rgb(44, 46, 51),
    );
    painter.circle_filled(
        tip + Vec2::new(-dir * 5.0 * s, -7.0 * s),
        6.0 * s,
        Color32::from_rgba_unmultiplied(88, 92, 100, 95),
    );

    // Earbud acoustic chamber
    let bulb = center + Vec2::new(dir * 12.0 * s, -22.0 * s);
    painter.circle_filled(bulb, 26.5 * s, Color32::from_rgb(32, 34, 38));
    painter.circle_filled(
        bulb + Vec2::new(dir * 4.0 * s, -7.0 * s),
        18.0 * s,
        Color32::from_rgb(56, 59, 65),
    );
    painter.circle_filled(
        bulb + Vec2::new(dir * 6.0 * s, -11.0 * s),
        10.0 * s,
        Color32::from_rgba_unmultiplied(102, 106, 114, 75),
    );
    painter.circle_filled(
        bulb + Vec2::new(-dir * 6.0 * s, 6.0 * s),
        13.0 * s,
        Color32::from_rgb(18, 19, 22),
    );

    // Sleek rounded capsule stem (smoothly matching Picture 2's sculpted matte stem)
    let stem_cx = center.x - dir * 16.0 * s;
    let stem_rect = Rect::from_min_max(
        Pos2::new(stem_cx - 11.0 * s, center.y - 31.0 * s),
        Pos2::new(stem_cx + 11.0 * s, center.y + 52.0 * s),
    );
    painter.rect_filled(stem_rect, CornerRadius::same((11.0 * s) as u8), Color32::from_rgb(38, 40, 44));
    // Inner metallic highlight strip
    let ridge = Rect::from_min_max(
        Pos2::new(stem_cx - 4.5 * s, center.y - 24.0 * s),
        Pos2::new(stem_cx + 3.0 * s, center.y + 44.0 * s),
    );
    painter.rect_filled(
        ridge,
        CornerRadius::same((4.0 * s) as u8),
        Color32::from_rgba_unmultiplied(92, 96, 105, 95),
    );
    painter.rect_stroke(
        stem_rect,
        CornerRadius::same((11.0 * s) as u8),
        Stroke::new(1.0 * s, Color32::from_rgba_unmultiplied(96, 100, 108, 120)),
        egui::StrokeKind::Inside,
    );

    // Touch / pressure concentric glowing blue target circle on the stem
    let touch_pos = Pos2::new(stem_cx, center.y + 24.0 * s);
    painter.circle_filled(
        touch_pos,
        22.0 * s,
        Color32::from_rgba_unmultiplied(92, 162, 232, 42),
    );
    painter.circle_stroke(
        touch_pos,
        22.0 * s,
        Stroke::new(1.4 * s, Color32::from_rgba_unmultiplied(135, 198, 255, 165)),
    );
    painter.circle_filled(
        touch_pos,
        13.0 * s,
        Color32::from_rgba_unmultiplied(105, 178, 245, 88),
    );
    painter.circle_stroke(
        touch_pos,
        13.0 * s,
        Stroke::new(1.3 * s, Color32::from_rgba_unmultiplied(165, 215, 255, 215)),
    );
    painter.circle_filled(touch_pos, 4.0 * s, Color32::from_rgb(205, 235, 255));
}

/// Draw crisp vector icons for the 6 ANC modes matching Picture 1.
pub fn draw_anc_mode_icon(painter: &Painter, center: Pos2, radius: f32, mode: AncMode, active: bool) {
    let fg = if active {
        Color32::from_rgb(26, 26, 28)
    } else {
        Color32::from_rgb(155, 158, 164)
    };
    let s = radius / 22.0;

    // Subtle inner outline ring matching Picture 1's circular badge style
    painter.circle_stroke(
        center,
        radius * 0.72,
        Stroke::new(
            1.2 * s,
            if active {
                Color32::from_rgb(42, 42, 46)
            } else {
                Color32::from_rgba_unmultiplied(150, 154, 162, 90)
            },
        ),
    );

    match mode {
        AncMode::Deep => {
            // Minimal airplane icon (diagonal up-right)
            let p_nose = center + Vec2::new(6.8 * s, -6.8 * s);
            let p_tail = center + Vec2::new(-6.8 * s, 6.8 * s);
            painter.line_segment([p_tail, p_nose], Stroke::new(2.0 * s, fg));
            // Main wings
            painter.line_segment(
                [center + Vec2::new(-6.5 * s, -3.5 * s), center + Vec2::new(2.0 * s, -0.5 * s)],
                Stroke::new(1.9 * s, fg),
            );
            painter.line_segment(
                [center + Vec2::new(3.5 * s, 6.5 * s), center + Vec2::new(0.5 * s, -2.0 * s)],
                Stroke::new(1.9 * s, fg),
            );
            // Tail fins
            painter.line_segment(
                [center + Vec2::new(-7.5 * s, 3.0 * s), center + Vec2::new(-4.5 * s, 5.5 * s)],
                Stroke::new(1.5 * s, fg),
            );
            painter.line_segment(
                [center + Vec2::new(-3.0 * s, 7.5 * s), center + Vec2::new(-5.5 * s, 4.5 * s)],
                Stroke::new(1.5 * s, fg),
            );
        }
        AncMode::Medium => {
            // Minimal coffee cup + steam waves
            let cup = Rect::from_center_size(center + Vec2::new(-1.0 * s, 2.5 * s), Vec2::new(10.5 * s, 7.5 * s));
            painter.rect_stroke(cup, CornerRadius::same(2), Stroke::new(1.5 * s, fg), egui::StrokeKind::Middle);
            // Handle
            painter.circle_stroke(center + Vec2::new(5.5 * s, 2.2 * s), 2.3 * s, Stroke::new(1.3 * s, fg));
            // Saucer
            painter.line_segment(
                [center + Vec2::new(-7.0 * s, 7.8 * s), center + Vec2::new(5.5 * s, 7.8 * s)],
                Stroke::new(1.5 * s, fg),
            );
            // 3 little steam lines
            for dx in [-3.2, -0.8, 1.6] {
                painter.line_segment(
                    [center + Vec2::new(dx * s, -2.5 * s), center + Vec2::new((dx + 0.5) * s, -6.2 * s)],
                    Stroke::new(1.2 * s, fg),
                );
            }
        }
        AncMode::Low => {
            // Minimal open book icon
            let spine_top = center + Vec2::new(0.0, -4.5 * s);
            let spine_bot = center + Vec2::new(0.0, 5.5 * s);
            painter.line_segment([spine_top, spine_bot], Stroke::new(1.4 * s, fg));
            let left_book = Rect::from_min_max(center + Vec2::new(-8.0 * s, -5.5 * s), spine_bot);
            let right_book = Rect::from_min_max(spine_top - Vec2::new(0.0, 1.0 * s), center + Vec2::new(8.0 * s, 5.5 * s));
            painter.rect_stroke(left_book, CornerRadius::same(1), Stroke::new(1.4 * s, fg), egui::StrokeKind::Middle);
            painter.rect_stroke(right_book, CornerRadius::same(1), Stroke::new(1.4 * s, fg), egui::StrokeKind::Middle);
            // Tiny text lines inside pages
            for y in [-2.2, 0.8] {
                painter.line_segment(
                    [center + Vec2::new(-5.8 * s, y * s), center + Vec2::new(-2.0 * s, y * s)],
                    Stroke::new(1.0 * s, fg),
                );
                painter.line_segment(
                    [center + Vec2::new(2.0 * s, y * s), center + Vec2::new(5.8 * s, y * s)],
                    Stroke::new(1.0 * s, fg),
                );
            }
        }
        AncMode::Ambient => {
            draw_ear_waves_icon(painter, center, 8.5 * s, fg);
        }
        AncMode::Wind => {
            // 3 smooth horizontal wind streams with subtle curls
            for (dy, len, curl_dir) in [(-4.2, 11.5, -1.0), (0.0, 14.0, 1.0), (4.2, 9.5, 1.0)] {
                let x0 = center.x - 7.0 * s;
                let x1 = x0 + len * s;
                let y = center.y + dy * s;
                painter.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], Stroke::new(1.5 * s, fg));
                // Small curl arc at right end
                let c = Pos2::new(x1, y + curl_dir * 2.1 * s);
                draw_arc(
                    painter,
                    c,
                    2.1 * s,
                    if curl_dir < 0.0 { -PI * 0.2 } else { -PI * 0.8 },
                    if curl_dir < 0.0 { PI * 0.9 } else { PI * 0.2 },
                    Stroke::new(1.4 * s, fg),
                );
            }
        }
        AncMode::Off => {
            painter.text(
                center + Vec2::new(0.0, -3.2 * s),
                Align2::CENTER_CENTER,
                "ANC",
                FontId::proportional(8.8 * s),
                fg,
            );
            painter.text(
                center + Vec2::new(0.0, 4.4 * s),
                Align2::CENTER_CENTER,
                "OFF",
                FontId::proportional(7.2 * s),
                fg,
            );
        }
    }
}

/// Ear + dual curved sound waves icon (used both in the Ambient mode button and at the bottom of the vertical slider).
pub fn draw_ear_waves_icon(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let s = size / 8.5;
    // Outer ear C-arc
    draw_arc(
        painter,
        center + Vec2::new(-2.8 * s, -0.5 * s),
        5.2 * s,
        -PI * 0.72,
        PI * 0.55,
        Stroke::new(1.6 * s, color),
    );
    // Ear lobe curve
    draw_arc(
        painter,
        center + Vec2::new(-4.0 * s, 4.8 * s),
        2.5 * s,
        0.0,
        PI * 0.95,
        Stroke::new(1.6 * s, color),
    );
    // Inner ear curve
    draw_arc(
        painter,
        center + Vec2::new(-2.8 * s, -0.3 * s),
        2.4 * s,
        -PI * 0.55,
        PI * 0.45,
        Stroke::new(1.3 * s, color),
    );
    // Two sound wave arcs on the right
    draw_arc(
        painter,
        center + Vec2::new(1.8 * s, -0.5 * s),
        4.2 * s,
        -PI * 0.34,
        PI * 0.34,
        Stroke::new(1.3 * s, color),
    );
    draw_arc(
        painter,
        center + Vec2::new(2.2 * s, -0.5 * s),
        6.8 * s,
        -PI * 0.30,
        PI * 0.30,
        Stroke::new(1.3 * s, color),
    );
}

/// Draw hexagon settings icon in top-right header (matching Picture 1).
pub fn draw_hexagon_settings_icon(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    let mut pts = Vec::with_capacity(7);
    for i in 0..6 {
        let a = (i as f32) * PI / 3.0 - PI / 6.0;
        pts.push(center + Vec2::new(a.cos() * radius, a.sin() * radius));
    }
    pts.push(pts[0]);
    painter.add(Shape::line(pts, Stroke::new(1.6, color)));
    painter.circle_stroke(center, radius * 0.36, Stroke::new(1.6, color));
}

/// Draw clean original audio quality badges (Hi-Res & active HD codec) in top-left of Home.
pub fn draw_audio_badges(painter: &Painter, top_left: Pos2, hires: bool, codec_top: &str, codec_bottom: &str) {
    let mut x = top_left.x;
    let y = top_left.y;

    if hires {
        let r = Rect::from_min_size(Pos2::new(x, y), Vec2::new(34.0, 38.0));
        // Top gold banner
        let top_r = Rect::from_min_size(r.min, Vec2::new(34.0, 14.0));
        painter.rect_filled(top_r, CornerRadius::same(2), Color32::from_rgb(138, 122, 56));
        painter.text(
            top_r.center(),
            Align2::CENTER_CENTER,
            "Hi-Res",
            FontId::proportional(8.8),
            Color32::from_rgb(20, 20, 20),
        );
        // Middle dark block
        let mid_r = Rect::from_min_size(Pos2::new(r.left(), r.top() + 14.0), Vec2::new(34.0, 14.0));
        painter.rect_filled(mid_r, CornerRadius::ZERO, Color32::from_rgb(28, 28, 28));
        painter.text(
            mid_r.center(),
            Align2::CENTER_CENTER,
            "AUDIO",
            FontId::proportional(8.2),
            Color32::from_rgb(175, 155, 78),
        );
        // Bottom subtle band
        let bot_r = Rect::from_min_size(Pos2::new(r.left(), r.top() + 28.0), Vec2::new(34.0, 10.0));
        painter.rect_filled(bot_r, CornerRadius::same(1), Color32::from_rgb(118, 118, 122));
        painter.text(
            bot_r.center(),
            Align2::CENTER_CENTER,
            "WIRELESS",
            FontId::proportional(5.6),
            Color32::from_rgb(24, 24, 26),
        );
        painter.rect_stroke(
            r,
            CornerRadius::same(2),
            Stroke::new(1.0, Color32::from_rgb(122, 108, 52)),
            egui::StrokeKind::Inside,
        );
        x += 44.0;
    }

    if !codec_bottom.is_empty() {
        let badge_w = if codec_top.len() > 4 || codec_bottom.len() > 4 {
            48.0
        } else {
            40.0
        };
        let r = Rect::from_min_size(Pos2::new(x, y), Vec2::new(badge_w, 38.0));
        let top_r = Rect::from_min_size(r.min, Vec2::new(badge_w, 22.0));
        let bot_r = Rect::from_min_size(Pos2::new(r.left(), r.top() + 22.0), Vec2::new(badge_w, 16.0));
        let (top_bg, bot_bg) = if hires {
            (Color32::from_rgb(112, 52, 46), Color32::from_rgb(40, 82, 84))
        } else {
            (Color32::from_rgb(62, 65, 72), Color32::from_rgb(42, 45, 51))
        };
        painter.rect_filled(top_r, CornerRadius::same(2), top_bg);
        painter.rect_filled(bot_r, CornerRadius::same(2), bot_bg);
        painter.text(
            top_r.center(),
            Align2::CENTER_CENTER,
            codec_top,
            FontId::proportional(11.0),
            Color32::from_rgb(218, 178, 170),
        );
        painter.text(
            bot_r.center(),
            Align2::CENTER_CENTER,
            codec_bottom,
            FontId::proportional(9.5),
            Color32::from_rgb(185, 222, 224),
        );
    }
}

/// Draw crisp radio button circle matching Picture 3.
pub fn draw_radio_indicator(painter: &Painter, center: Pos2, selected: bool) {
    let radius = 9.0;
    if selected {
        painter.circle_stroke(center, radius, Stroke::new(1.6, Color32::WHITE));
        painter.circle_filled(center, 4.8, Color32::WHITE);
    } else {
        painter.circle_stroke(center, radius, Stroke::new(1.4, Color32::from_rgb(145, 148, 154)));
    }
}

/// Helper to draw a smooth circular arc using line segments.
pub fn draw_arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    stroke: Stroke,
) {
    let steps = 16;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = start_angle + (end_angle - start_angle) * t;
        pts.push(center + Vec2::new(a.cos() * radius, a.sin() * radius));
    }
    painter.add(Shape::line(pts, stroke));
}

/// Draw sleek minimal bottom-nav icons.
pub fn draw_nav_icon(painter: &Painter, center: Pos2, tab_idx: usize, active: bool) {
    let fg = if active {
        Color32::WHITE
    } else {
        Color32::from_rgb(138, 140, 146)
    };
    match tab_idx {
        0 => {
            // Earbuds pair icon (matching Picture 1 bottom-left "耳机" tab!)
            for dx in [-4.5, 4.5] {
                let top = center + Vec2::new(dx, -3.5);
                if active {
                    painter.circle_filled(top, 3.2, fg);
                } else {
                    painter.circle_stroke(top, 3.0, Stroke::new(1.5, fg));
                }
                painter.line_segment(
                    [top + Vec2::new(if dx < 0.0 { 1.5 } else { -1.5 }, 2.2), top + Vec2::new(if dx < 0.0 { 1.5 } else { -1.5 }, 9.0)],
                    Stroke::new(1.8, fg),
                );
            }
        }
        1 => {
            // Touch / gesture concentric icon
            painter.circle_stroke(center, 7.0, Stroke::new(1.4, fg));
            painter.circle_stroke(center, 3.6, Stroke::new(1.4, fg));
            painter.circle_filled(center, 1.4, fg);
        }
        2 => {
            // HD audio equalizer bars icon
            for (dx, h) in [(-6.0, 5.0), (-2.0, 10.0), (2.0, 13.0), (6.0, 7.0)] {
                painter.line_segment(
                    [center + Vec2::new(dx, -h * 0.5), center + Vec2::new(dx, h * 0.5)],
                    Stroke::new(1.8, fg),
                );
            }
        }
        _ => {
            // Bluetooth / Device icon
            let top = center + Vec2::new(0.0, -7.5);
            let bot = center + Vec2::new(0.0, 7.5);
            let r1 = center + Vec2::new(5.0, -3.5);
            let r2 = center + Vec2::new(5.0, 3.5);
            let l1 = center + Vec2::new(-4.5, -3.5);
            let l2 = center + Vec2::new(-4.5, 3.5);
            painter.line_segment([top, bot], Stroke::new(1.5, fg));
            painter.line_segment([top, r1], Stroke::new(1.5, fg));
            painter.line_segment([r1, l2], Stroke::new(1.5, fg));
            painter.line_segment([l1, r2], Stroke::new(1.5, fg));
            painter.line_segment([r2, bot], Stroke::new(1.5, fg));
        }
    }
}

/// Draw a minimal minimize-to-tray icon (subtle tray cradle + downward arrow).
pub fn draw_minimize_to_tray_icon(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let s = size;
    let left = center.x - s * 0.78;
    let right = center.x + s * 0.78;
    let bottom = center.y + s * 0.62;
    let lip_top = center.y + s * 0.18;
    let stroke = Stroke::new(1.5, color);
    painter.line_segment([Pos2::new(left, lip_top), Pos2::new(left, bottom)], stroke);
    painter.line_segment([Pos2::new(left, bottom), Pos2::new(right, bottom)], stroke);
    painter.line_segment([Pos2::new(right, bottom), Pos2::new(right, lip_top)], stroke);

    let arrow_top = center.y - s * 0.68;
    let arrow_tip = center.y + s * 0.24;
    painter.line_segment(
        [Pos2::new(center.x, arrow_top), Pos2::new(center.x, arrow_tip)],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x - s * 0.38, arrow_tip - s * 0.36),
            Pos2::new(center.x, arrow_tip),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x + s * 0.38, arrow_tip - s * 0.36),
            Pos2::new(center.x, arrow_tip),
        ],
        stroke,
    );
}
