//! The launcher's look, after Ignition's menus: buttons as red pills with a white and black
//! rim and yellow outlined capitals, on a dark frame with rounded corners. Everything is drawn
//! here (a toy race track with kerbs, a chequered flag); no picture, font or logo of the game
//! is used. The font is Lilita One (SIL Open Font License, assets/OFL.txt).

use launcher::Look;
use launcher::egui::epaint::{CubicBezierShape, Mesh, PathStroke};
use launcher::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Frame, Painter, Pos2,
    Rect, Response, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2, pos2, vec2,
};
use std::sync::Arc;

const RED: Color32 = Color32::from_rgb(196, 12, 12);
const RED_HOVER: Color32 = Color32::from_rgb(226, 34, 26);
const RED_DARK: Color32 = Color32::from_rgb(120, 8, 8);
const YELLOW: Color32 = Color32::from_rgb(252, 222, 24);
const YELLOW_DIM: Color32 = Color32::from_rgb(196, 160, 30);
const BLUE: Color32 = Color32::from_rgb(34, 140, 214);
const GREY: Color32 = Color32::from_rgb(78, 74, 78);
const TEXT: Color32 = Color32::from_rgb(232, 232, 226);

const DISPLAY: &str = "lilita";

fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY.into()))
}

pub struct IgnitionLook;

impl Look for IgnitionLook {
    fn window_size(&self) -> ([f32; 2], [f32; 2]) {
        ([820.0, 620.0], [680.0, 520.0])
    }

    fn install(&self, ctx: &egui::Context) {
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert(
            DISPLAY.into(),
            Arc::new(FontData::from_static(include_bytes!("../assets/LilitaOne-Regular.ttf"))),
        );
        // egui's own fonts behind it, for the signs Lilita lacks
        let mut family = vec![DISPLAY.to_string()];
        family.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
        fonts.families.insert(FontFamily::Name(DISPLAY.into()), family);
        ctx.set_fonts(fonts);

        let mut style = (*ctx.global_style()).clone();
        style.text_styles.insert(TextStyle::Button, display(16.0));
        style.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
        // a row starts as high as the pill buttons: what comes before one in a row (a path, a
        // list) is centred on the same line
        style.spacing.interact_size.y = 30.0;
        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = Color32::from_rgb(14, 22, 14);
        v.window_fill = Color32::from_rgb(26, 22, 24);
        v.window_stroke = Stroke::new(2.0, Color32::WHITE);
        v.extreme_bg_color = Color32::from_rgb(16, 14, 16);
        v.faint_bg_color = Color32::from_rgb(30, 26, 28);
        v.selection.bg_fill = RED;
        v.selection.stroke = Stroke::new(1.5, YELLOW);
        v.hyperlink_color = BLUE;
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_gray(90));
        for (w, fill, text) in [
            (&mut v.widgets.inactive, RED_DARK, YELLOW_DIM),
            (&mut v.widgets.hovered, RED, YELLOW),
            (&mut v.widgets.active, RED_HOVER, YELLOW),
            (&mut v.widgets.open, RED, YELLOW),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.5, Color32::WHITE);
            w.fg_stroke = Stroke::new(1.5, text);
            w.corner_radius = CornerRadius::same(12);
            w.expansion = 0.0;
        }
        ctx.set_global_style(style);
    }

    fn background(&self, painter: &Painter, rect: Rect) {
        gradient(painter, rect, Color32::from_rgb(40, 82, 34), Color32::from_rgb(12, 30, 14));
        track(painter, rect);
        // the status line's ground
        let low = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 90.0), rect.max);
        gradient(painter, low, Color32::TRANSPARENT, Color32::from_black_alpha(220));
        // a black frame with round corners, as around the game's menu screens
        let r = CornerRadius::same(90);
        painter.rect_stroke(rect.expand(50.0), r, Stroke::new(110.0, Color32::BLACK), StrokeKind::Middle);
    }

    fn header(&self, ui: &mut Ui, title: &str, version: &str) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
        let p = ui.painter();
        flag(p, Rect::from_min_size(pos2(rect.left() + 4.0, rect.top() + 9.0), vec2(56.0, 40.0)));
        let x = rect.left() + 76.0;
        let title = outlined(p, pos2(x, rect.center().y), Align2::LEFT_CENTER, &title.to_uppercase(), display(46.0), YELLOW, 3.0);
        outlined(
            p,
            pos2(title.right() + 14.0, title.bottom() - 9.0),
            Align2::LEFT_BOTTOM,
            "LAUNCHER",
            display(20.0),
            Color32::WHITE,
            2.0,
        );
        if !version.is_empty() {
            outlined(p, rect.right_center(), Align2::RIGHT_CENTER, &format!("v{version}"), FontId::proportional(13.0), Color32::from_gray(210), 1.0);
        }
    }

    fn tab(&self, ui: &mut Ui, text: &str, size: Vec2, on: bool) -> Response {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let hover = response.hovered() && ui.is_enabled();
        let fill = match (ui.is_enabled(), on, hover) {
            (false, ..) => Color32::from_rgb(90, 54, 54),
            (_, true, _) => RED_HOVER,
            (_, false, true) => RED,
            _ => RED_DARK,
        };
        let rect = if on { rect.translate(vec2(0.0, -2.0)) } else { rect };
        pill(ui.painter(), rect, fill);
        let colour = if on || hover { YELLOW } else { YELLOW_DIM };
        label(ui.painter(), rect, &text.to_uppercase(), size.y * 0.56, colour);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }

    fn panel(&self, painter: &Painter, rect: Rect) {
        let r = CornerRadius::same(20);
        painter.rect_filled(rect.translate(vec2(4.0, 6.0)), r, Color32::from_black_alpha(110));
        painter.rect_filled(rect, r, Color32::from_rgba_unmultiplied(12, 10, 12, 222));
        painter.rect_stroke(rect, r, Stroke::new(3.0, Color32::BLACK), StrokeKind::Outside);
        painter.rect_stroke(rect.shrink(1.0), r, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
    }

    fn section(&self, ui: &mut Ui, text: &str) {
        ui.add_space(4.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let p = ui.painter();
        let t = outlined(p, rect.left_center(), Align2::LEFT_CENTER, &text.to_uppercase(), display(22.0), YELLOW, 2.0);
        // a kerb under the title
        let y = rect.bottom() - 2.0;
        let mut x = rect.left();
        let end = (t.right() + 60.0).min(rect.right());
        let mut red = true;
        while x < end {
            let w = 12.0f32.min(end - x);
            p.rect_filled(Rect::from_min_size(pos2(x, y - 2.0), vec2(w, 4.0)), 0, if red { RED } else { Color32::WHITE });
            red = !red;
            x += 12.0;
        }
        ui.add_space(4.0);
    }

    fn note(&self, ui: &mut Ui, text: &str) {
        ui.label(egui::RichText::new(text).color(Color32::from_gray(176)).size(13.5));
    }

    fn button(&self, ui: &mut Ui, text: &str) -> Response {
        let text = text.to_uppercase();
        let font = display(17.0);
        let w = ui.painter().layout_no_wrap(text.clone(), font, Color32::WHITE).size().x;
        let size = vec2(w + 36.0, 30.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let rect = rect.shrink2(vec2(4.0, 2.0)).translate(vec2(0.0, 1.0));
        let hover = response.hovered() && ui.is_enabled();
        let fill = match (ui.is_enabled(), hover) {
            (false, _) => Color32::from_rgb(90, 54, 54),
            (_, true) => RED_HOVER,
            _ => RED,
        };
        pill(ui.painter(), rect, fill);
        let colour = if !ui.is_enabled() {
            YELLOW_DIM
        } else if hover {
            Color32::from_rgb(255, 244, 120)
        } else {
            YELLOW
        };
        label(ui.painter(), rect, &text, 17.0, colour);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }

    fn big_button(&self, ui: &mut Ui, text: &str, size: Vec2, main: bool) -> Response {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let rect = rect.shrink(4.0);
        let hover = response.hovered() && ui.is_enabled();
        let fill = match (ui.is_enabled(), main, hover) {
            (false, ..) => Color32::from_rgb(90, 54, 54),
            (_, true, false) => RED,
            (_, true, true) => RED_HOVER,
            (_, false, false) => GREY,
            (_, false, true) => Color32::from_rgb(104, 98, 104),
        };
        pill(ui.painter(), rect, fill);
        let colour = match (main, hover) {
            (true, true) => Color32::from_rgb(255, 244, 120),
            (true, false) => YELLOW,
            (false, _) => Color32::WHITE,
        };
        label(ui.painter(), rect, &text.to_uppercase(), rect.height() * 0.62, colour);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }

    fn dialog_title(&self, ui: &mut Ui, text: &str) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        outlined(ui.painter(), rect.left_center(), Align2::LEFT_CENTER, &text.to_uppercase(), display(24.0), YELLOW, 2.0);
    }

    fn dialog_frame(&self, _ctx: &egui::Context) -> Frame {
        Frame::new()
            .fill(Color32::from_rgb(22, 18, 20))
            .stroke(Stroke::new(2.0, Color32::WHITE))
            .corner_radius(18)
            .inner_margin(22)
    }

    fn error_colour(&self) -> Color32 {
        Color32::from_rgb(255, 120, 96)
    }
}

/// A red (or other) pill with the game's rim: black, white, black.
fn pill(p: &Painter, rect: Rect, fill: Color32) {
    let round = |r: Rect| CornerRadius::same((r.height() / 2.0).min(255.0) as u8);
    p.rect_filled(rect.expand(4.0).translate(vec2(3.0, 4.0)), round(rect.expand(4.0)), Color32::from_black_alpha(120));
    p.rect_filled(rect.expand(4.0), round(rect.expand(4.0)), Color32::BLACK);
    p.rect_filled(rect.expand(2.5), round(rect.expand(2.5)), Color32::WHITE);
    p.rect_filled(rect.expand(1.0), round(rect.expand(1.0)), Color32::BLACK);
    p.rect_filled(rect, round(rect), fill);
    // a shine on the upper half
    let shine = Rect::from_min_max(
        pos2(rect.left() + rect.height() * 0.3, rect.top() + 2.0),
        pos2(rect.right() - rect.height() * 0.3, rect.center().y),
    );
    p.rect_filled(shine, round(shine), Color32::from_white_alpha(26));
}

/// A pill's text, centred and made smaller if it does not fit.
fn label(p: &Painter, rect: Rect, text: &str, size: f32, colour: Color32) {
    let wide = p.layout_no_wrap(text.to_string(), display(size), colour).size().x;
    let room = rect.width() - rect.height() * 0.6;
    let size = if wide > room { size * room / wide } else { size };
    outlined(p, rect.center() + vec2(0.0, 1.0), Align2::CENTER_CENTER, text, display(size), colour, 1.5);
}

/// Text with a black outline (the game's menu letters); returns where it is.
fn outlined(p: &Painter, pos: Pos2, align: Align2, text: &str, font: FontId, colour: Color32, width: f32) -> Rect {
    for k in 0..12 {
        let a = k as f32 * std::f32::consts::TAU / 12.0;
        p.text(pos + vec2(a.cos(), a.sin()) * width, align, text, font.clone(), Color32::BLACK);
    }
    p.text(pos + vec2(width * 0.6, width * 1.2), align, text, font.clone(), Color32::BLACK);
    p.text(pos, align, text, font, colour)
}

/// A vertical gradient.
fn gradient(p: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(rect.left_top(), top);
    m.colored_vertex(rect.right_top(), top);
    m.colored_vertex(rect.right_bottom(), bottom);
    m.colored_vertex(rect.left_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

/// A toy race track across the window: kerbs, tarmac, a dashed middle line.
fn track(p: &Painter, rect: Rect) {
    let (w, h) = (rect.width(), rect.height());
    let at = |x: f32, y: f32| pos2(rect.left() + x * w, rect.top() + y * h);
    let curve = CubicBezierShape::from_points_stroke(
        [at(-0.15, 0.95), at(0.45, 1.25), at(0.35, -0.25), at(1.15, 0.12)],
        false,
        Color32::TRANSPARENT,
        PathStroke::NONE,
    );
    let points = curve.flatten(Some(0.5));
    let width = (h * 0.2).clamp(80.0, 150.0);
    // the kerbs: white, red pieces over it
    p.add(Shape::line(points.clone(), Stroke::new(width + 22.0, Color32::from_gray(225))));
    dashes(p, &points, 16.0, 16.0, Stroke::new(width + 22.0, Color32::from_rgb(178, 20, 20)));
    p.add(Shape::line(points.clone(), Stroke::new(width, Color32::from_rgb(70, 70, 74))));
    p.add(Shape::line(points.clone(), Stroke::new(width * 0.5, Color32::from_rgb(76, 76, 80))));
    dashes(p, &points, 26.0, 22.0, Stroke::new(4.0, Color32::from_gray(210)));
}

/// Pieces `on` long with gaps `off` along a line.
fn dashes(p: &Painter, points: &[Pos2], on: f32, off: f32, stroke: Stroke) {
    let mut piece = Vec::new();
    let mut s = 0.0;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let len = a.distance(b);
        if len <= 0.0 {
            continue;
        }
        let mut t = 0.0;
        while t < len {
            let phase = s % (on + off);
            let drawing = phase < on;
            let step = if drawing { on - phase } else { on + off - phase }.min(len - t);
            let from = a + (b - a) * (t / len);
            let to = a + (b - a) * ((t + step) / len);
            if drawing {
                if piece.is_empty() {
                    piece.push(from);
                }
                piece.push(to);
            } else if piece.len() > 1 {
                p.add(Shape::line(std::mem::take(&mut piece), stroke));
            } else {
                piece.clear();
            }
            t += step;
            s += step;
        }
    }
    if piece.len() > 1 {
        p.add(Shape::line(piece, stroke));
    }
}

/// A waving chequered flag on a pole.
fn flag(p: &Painter, rect: Rect) {
    let (cols, rows) = (7, 5);
    let cw = rect.width() / cols as f32;
    let ch = rect.height() / rows as f32;
    let wave = |x: f32| (x / rect.width() * std::f32::consts::PI * 1.6).sin() * 4.0;
    // its outline first
    let mut outline = Vec::new();
    for i in 0..=cols {
        let x = i as f32 * cw;
        outline.push(pos2(rect.left() + x, rect.top() + wave(x)));
    }
    for i in (0..=cols).rev() {
        let x = i as f32 * cw;
        outline.push(pos2(rect.left() + x, rect.bottom() + wave(x)));
    }
    p.add(Shape::line(outline.clone(), Stroke::new(5.0, Color32::BLACK)));
    for c in 0..cols {
        for r in 0..rows {
            let (x0, x1) = (c as f32 * cw, (c + 1) as f32 * cw);
            let (y0, y1) = (r as f32 * ch, (r + 1) as f32 * ch);
            let quad = vec![
                pos2(rect.left() + x0, rect.top() + y0 + wave(x0)),
                pos2(rect.left() + x1, rect.top() + y0 + wave(x1)),
                pos2(rect.left() + x1, rect.top() + y1 + wave(x1)),
                pos2(rect.left() + x0, rect.top() + y1 + wave(x0)),
            ];
            let colour = if (c + r) % 2 == 0 { Color32::from_gray(20) } else { Color32::WHITE };
            p.add(Shape::convex_polygon(quad, colour, Stroke::NONE));
        }
    }
    // the pole
    p.line_segment([pos2(rect.left(), rect.top() - 4.0), pos2(rect.left(), rect.bottom() + 12.0)], Stroke::new(5.0, Color32::BLACK));
    p.line_segment([pos2(rect.left(), rect.top() - 3.0), pos2(rect.left(), rect.bottom() + 11.0)], Stroke::new(2.5, Color32::from_gray(210)));
}

/// The window's icon: a chequered disc in a red ring with the game's rim.
pub fn icon() -> egui::IconData {
    const N: u32 = 64;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    let c = (N as f32 - 1.0) / 2.0;
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = (x as f32 - c, y as f32 - c);
            let d = (dx * dx + dy * dy).sqrt();
            let px: [u8; 4] = if d > 31.5 {
                [0, 0, 0, 0]
            } else if d > 29.0 {
                [0, 0, 0, 255]
            } else if d > 26.0 {
                [255, 255, 255, 255]
            } else if d > 18.0 {
                [196, 12, 12, 255]
            } else if d > 16.5 {
                [0, 0, 0, 255]
            } else if ((x / 8) + (y / 8)) % 2 == 0 {
                [20, 20, 20, 255]
            } else {
                [255, 255, 255, 255]
            };
            rgba.extend_from_slice(&px);
        }
    }
    egui::IconData { rgba, width: N, height: N }
}
