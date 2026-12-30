//! Small pictures for the menu and the folder tree, drawn with lines, so that no picture file is shipped.
//!
//! Each one is drawn in a box of 18 by 18 points, like the pictures of the design.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    Services,
    Sites,
    Packages,
    Mail,
    Backups,
    Folder,
    File,
    Home,
    Settings,
}

impl Glyph {
    /// The color of the square behind a picture of the menu. White lines on it have enough contrast.
    /// A folder and a file have no square.
    pub fn accent(self) -> Option<Color32> {
        let rgb = |r, g, b| Some(Color32::from_rgb(r, g, b));
        match self {
            Glyph::Home => rgb(0x3A, 0x66, 0xD8),
            Glyph::Services => rgb(0x0B, 0x7A, 0x3B),
            Glyph::Sites => rgb(0x0E, 0x7C, 0x86),
            Glyph::Packages => rgb(0x6A, 0x4F, 0xC1),
            Glyph::Mail => rgb(0xB5, 0x52, 0x0C),
            Glyph::Backups => rgb(0xB8, 0x32, 0x80),
            Glyph::Settings => rgb(0x55, 0x60, 0x7F),
            Glyph::Folder | Glyph::File => None,
        }
    }
}

/// Draws a picture with its box centered on `center`. `line` is the color of the lines, which is also
/// the color of text next to it.
pub fn paint(painter: &Painter, center: Pos2, glyph: Glyph, line: Color32) {
    let at = |x: f32, y: f32| center + vec2(x - 9.0, y - 9.0);
    let stroke = Stroke::new(1.6, line);
    let rounded = |painter: &Painter, rect: Rect, radius: u8, fill: Color32, stroke: Stroke| {
        painter.rect(rect, radius, fill, stroke, eframe::egui::StrokeKind::Inside);
    };
    match glyph {
        Glyph::Services => {
            // Two stacked servers, each with a light.
            for top in [3.0, 10.0] {
                rounded(
                    painter,
                    Rect::from_min_max(at(3.0, top), at(15.0, top + 5.0)),
                    2,
                    Color32::TRANSPARENT,
                    stroke,
                );
                painter.circle_filled(at(6.0, top + 2.5), 0.9, line);
            }
        }
        Glyph::Sites => {
            // A globe: a circle, a line across, and an ellipse down.
            painter.circle_stroke(at(9.0, 9.0), 7.0, stroke);
            painter.line_segment([at(2.0, 9.0), at(16.0, 9.0)], stroke);
            let ellipse: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let angle = i as f32 / 24.0 * std::f32::consts::TAU;
                    at(9.0 + 3.2 * angle.cos(), 9.0 + 7.0 * angle.sin())
                })
                .collect();
            painter.add(Shape::line(ellipse, stroke));
        }
        Glyph::Packages => {
            // A box seen from the side.
            let outline = vec![at(2.5, 5.5), at(9.0, 2.0), at(15.5, 5.5), at(15.5, 12.5), at(9.0, 16.0), at(2.5, 12.5)];
            painter.add(Shape::closed_line(outline, stroke));
            painter.line_segment([at(2.5, 5.5), at(9.0, 9.0)], stroke);
            painter.line_segment([at(15.5, 5.5), at(9.0, 9.0)], stroke);
            painter.line_segment([at(9.0, 9.0), at(9.0, 16.0)], stroke);
        }
        Glyph::Mail => {
            rounded(painter, Rect::from_min_max(at(2.0, 4.0), at(16.0, 14.0)), 2, Color32::TRANSPARENT, stroke);
            painter.add(Shape::line(vec![at(2.5, 5.0), at(9.0, 10.0), at(15.5, 5.0)], stroke));
        }
        Glyph::Backups => {
            // A clock with an arrow going back.
            painter.circle_stroke(at(9.0, 9.0), 6.5, stroke);
            painter.add(Shape::line(vec![at(9.0, 5.5), at(9.0, 9.0), at(11.5, 10.5)], stroke));
        }
        Glyph::Folder => {
            // A yellow folder with a tab, with a dark brown line, as in the design.
            let (fill, edge) =
                (Color32::from_rgb(0xFF, 0xC6, 0x3D), Stroke::new(1.3, Color32::from_rgb(0x8A, 0x61, 0x00)));
            rounded(painter, Rect::from_min_max(at(1.5, 3.0), at(7.5, 6.5)), 1, fill, edge);
            rounded(painter, Rect::from_min_max(at(1.5, 5.0), at(16.5, 15.0)), 2, fill, edge);
        }
        Glyph::Home => {
            // A house: a roof and a body.
            painter.add(Shape::line(vec![at(2.0, 9.0), at(9.0, 2.5), at(16.0, 9.0)], stroke));
            painter.add(Shape::line(vec![at(4.0, 8.0), at(4.0, 15.5), at(14.0, 15.5), at(14.0, 8.0)], stroke));
            painter.line_segment([at(7.5, 15.5), at(7.5, 11.0)], stroke);
            painter.line_segment([at(10.5, 15.5), at(10.5, 11.0)], stroke);
            painter.line_segment([at(7.5, 11.0), at(10.5, 11.0)], stroke);
        }
        Glyph::Settings => {
            // Two sliders.
            painter.line_segment([at(2.0, 5.0), at(16.0, 5.0)], stroke);
            painter.line_segment([at(2.0, 13.0), at(16.0, 13.0)], stroke);
            painter.circle(at(11.0, 5.0), 2.2, Color32::TRANSPARENT, stroke);
            painter.circle(at(6.5, 13.0), 2.2, Color32::TRANSPARENT, stroke);
        }
        Glyph::File => {
            // A page with a folded corner.
            let page = vec![at(4.0, 1.8), at(10.2, 1.8), at(14.0, 5.6), at(14.0, 16.2), at(4.0, 16.2)];
            painter.add(Shape::convex_polygon(page, Color32::WHITE, Stroke::new(1.3, line)));
            painter.add(Shape::line(vec![at(10.0, 1.8), at(10.0, 5.8), at(14.0, 5.8)], Stroke::new(1.3, line)));
        }
    }
}
