//! Widgets that egui does not have: a row of a menu or a tree, a switch, and a colored tile with a letter.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Painter, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2,
};

use crate::glyph::{self, Glyph};
use crate::theme::{self, Palette};

/// The color of a switch that is on. White on it has enough contrast.
const SWITCH_ON: Color32 = Color32::from_rgb(0x15, 0x8F, 0x5E);
const SWITCH_OFF: Color32 = Color32::from_rgb(0x6E, 0x7A, 0x9C);

/// A clickable row. `tag` is a short note on the right.
pub fn row(
    ui: &mut Ui,
    p: &Palette,
    text: &str,
    selected: bool,
    size: egui::Vec2,
    icon: Option<Glyph>,
    tag: Option<(&str, Color32)>,
) -> Response {
    row_ex(ui, p, text, selected, size, icon, tag, None, 0.0)
}

/// A row that can also have a small arrow on the right (`chevron`: open or closed) and an indent on the left.
#[allow(clippy::too_many_arguments)]
pub fn row_ex(
    ui: &mut Ui,
    p: &Palette,
    text: &str,
    selected: bool,
    size: egui::Vec2,
    icon: Option<Glyph>,
    tag: Option<(&str, Color32)>,
    chevron: Option<bool>,
    indent_extra: f32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        let fill = if selected {
            p.selected
        } else if response.hovered() {
            p.hover
        } else {
            Color32::TRANSPARENT
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 8, fill);
        if selected {
            // A bar in the yellow of the app, so that the open page is easy to find.
            let bar = Rect::from_min_size(rect.left_top() + vec2(0.0, 7.0), vec2(3.0, rect.height() - 14.0));
            painter.rect_filled(bar, 2, theme::AMBER);
        }
        if response.has_focus() {
            painter.rect_stroke(rect, 8, Stroke::new(3.0, p.link), StrokeKind::Inside);
        }
        // The page that is open is in bold, as in the design.
        let mut font = egui::TextStyle::Body.resolve(ui.style());
        if selected {
            font.family = theme::bold_family();
        }
        let accent = icon.and_then(Glyph::accent);
        let indent = indent_extra
            + if accent.is_some() {
                54.0
            } else if icon.is_some() {
                38.0
            } else {
                12.0
            };
        if let Some(icon) = icon {
            if let Some(color) = accent {
                // A rounded square in the color of the page, with the picture in white.
                let square =
                    Rect::from_center_size(rect.left_center() + vec2(indent_extra + 28.0, 0.0), vec2(30.0, 30.0));
                painter.rect_filled(square, 9, color);
                glyph::paint(painter, square.center(), icon, Color32::WHITE);
            } else {
                glyph::paint(painter, rect.left_center() + vec2(indent_extra + 21.0, 0.0), icon, p.text);
            }
        }
        let tag_width = tag.map_or(0.0, |(t, _)| {
            painter.layout_no_wrap(t.to_string(), egui::FontId::proportional(13.0), Color32::WHITE).size().x + 8.0
        });
        let arrow_width = if chevron.is_some() { 26.0 } else { 0.0 };
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, p.text);
        job.wrap.max_width = (rect.width() - indent - 10.0 - tag_width - arrow_width).max(20.0);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        job.wrap.overflow_character = Some('…');
        let galley = painter.layout_job(job);
        let at = rect.left_center() + vec2(indent, -galley.size().y / 2.0);
        painter.galley(at, galley, p.text);
        if let Some((tag, color)) = tag {
            painter.text(
                rect.right_center() - vec2(10.0 + arrow_width, 0.0),
                Align2::RIGHT_CENTER,
                tag,
                egui::FontId::proportional(13.0),
                color,
            );
        }
        if let Some(open) = chevron {
            let c = rect.right_center() - vec2(16.0, 0.0);
            let line = Stroke::new(1.8, p.muted);
            let points = if open {
                [c + vec2(-4.0, -2.0), c + vec2(0.0, 2.5), c + vec2(4.0, -2.0)]
            } else {
                [c + vec2(-2.0, -4.0), c + vec2(2.5, 0.0), c + vec2(-2.0, 4.0)]
            };
            painter.line_segment([points[0], points[1]], line);
            painter.line_segment([points[1], points[2]], line);
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// The track and the knob of a switch.
fn paint_switch(painter: &Painter, rect: Rect, on: bool, enabled: bool, focused: bool) {
    let fade = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
    let track = if on { SWITCH_ON } else { SWITCH_OFF };
    painter.rect_filled(rect, rect.height() / 2.0, fade(track));
    let radius = rect.height() / 2.0 - 3.0;
    let x = if on { rect.right() - radius - 3.0 } else { rect.left() + radius + 3.0 };
    painter.circle_filled(egui::pos2(x, rect.center().y), radius, fade(Color32::WHITE));
    if focused {
        painter.rect_stroke(
            rect.expand(2.0),
            rect.height() / 2.0 + 2.0,
            Stroke::new(2.5, theme::AMBER),
            StrokeKind::Outside,
        );
    }
}

/// A switch that is on or off. The caller decides what a click does, and `label` is what a screen reader says.
pub fn switch(ui: &mut Ui, on: bool, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(48.0, 28.0), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, on, label));
    if ui.is_rect_visible(rect) {
        paint_switch(ui.painter(), rect, on, enabled, response.has_focus());
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// The letters on the square of a program or a site: the first one, and "Pg" for PostgreSQL so that it is not PHP.
pub fn letters(name: &str) -> String {
    if name.starts_with("PostgreSQL") {
        return "Pg".into();
    }
    name.chars().next().map_or_else(String::new, |c| c.to_uppercase().to_string())
}

/// A square with a letter in it, in the color of a program.
pub fn tile(ui: &mut Ui, letter: &str, color: Color32, side: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, side * 0.28, color);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        egui::FontId::new(side * 0.5, theme::bold_family()),
        Color32::WHITE,
    );
}

/// A row of the menu for one service: a dot, its name, and a small switch. It returns the row, and whether the
/// switch was clicked.
#[allow(clippy::too_many_arguments)]
pub fn service_row(
    ui: &mut Ui,
    p: &Palette,
    name_key: &str,
    name: &str,
    selected: bool,
    dot: Color32,
    on: bool,
    enabled: bool,
) -> (Response, bool) {
    let letter = letters(name);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
    // The switch sits on top of the row, so a click on it is not a click on the row.
    let switch_rect = Rect::from_center_size(rect.right_center() - vec2(32.0, 0.0), vec2(40.0, 24.0));
    let toggle = ui.interact(switch_rect, response.id.with("switch"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    toggle.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, on, name));
    if ui.is_rect_visible(rect) {
        let fill = if selected {
            p.selected
        } else if response.hovered() && !toggle.hovered() {
            p.hover
        } else {
            Color32::TRANSPARENT
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 8, fill);
        if selected {
            let bar = Rect::from_min_size(rect.left_top() + vec2(0.0, 7.0), vec2(3.0, rect.height() - 14.0));
            painter.rect_filled(bar, 2, theme::AMBER);
        }
        if response.has_focus() {
            painter.rect_stroke(rect, 8, Stroke::new(3.0, p.link), StrokeKind::Inside);
        }
        let square = Rect::from_center_size(rect.left_center() + vec2(42.0, 0.0), vec2(28.0, 28.0));
        painter.rect_filled(square, 8, theme::service_color(name_key));
        painter.text(
            square.center(),
            Align2::CENTER_CENTER,
            letter,
            egui::FontId::new(15.0, theme::bold_family()),
            Color32::WHITE,
        );
        // The state is a dot on the corner of the square, with a ring in the color of the panel.
        let corner = square.right_bottom() - vec2(1.0, 1.0);
        painter.circle_filled(corner, 6.5, theme::SIDE_BG);
        painter.circle_filled(corner, 4.5, dot);
        let mut font = egui::TextStyle::Body.resolve(ui.style());
        if selected {
            font.family = theme::bold_family();
        }
        painter.text(rect.left_center() + vec2(66.0, 0.0), Align2::LEFT_CENTER, name, font, p.text);
        paint_switch(painter, switch_rect, on, enabled, toggle.has_focus());
    }
    let clicked = toggle.clicked() && enabled;
    (response.on_hover_cursor(CursorIcon::PointingHand), clicked)
}

/// A row of the menu for one site: a square with its first letter, and its name.
pub fn site_row(ui: &mut Ui, p: &Palette, name: &str, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if ui.is_rect_visible(rect) {
        let fill = if selected {
            p.selected
        } else if response.hovered() {
            p.hover
        } else {
            Color32::TRANSPARENT
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 8, fill);
        if selected {
            let bar = Rect::from_min_size(rect.left_top() + vec2(0.0, 7.0), vec2(3.0, rect.height() - 14.0));
            painter.rect_filled(bar, 2, theme::AMBER);
        }
        if response.has_focus() {
            painter.rect_stroke(rect, 8, Stroke::new(3.0, p.link), StrokeKind::Inside);
        }
        // The color comes from the name, so that a site keeps its color.
        let colors = [
            (0x0E, 0x7C, 0x86),
            (0x3A, 0x66, 0xD8),
            (0x6A, 0x4F, 0xC1),
            (0xB5, 0x52, 0x0C),
            (0xB8, 0x32, 0x80),
            (0x0B, 0x7A, 0x3B),
        ];
        let (r, g, b) =
            colors[name.bytes().fold(0usize, |sum, byte| sum.wrapping_add(usize::from(byte))) % colors.len()];
        let square = Rect::from_center_size(rect.left_center() + vec2(42.0, 0.0), vec2(26.0, 26.0));
        painter.rect_filled(square, 8, Color32::from_rgb(r, g, b));
        let letter = letters(name);
        painter.text(
            square.center(),
            Align2::CENTER_CENTER,
            letter,
            egui::FontId::new(14.0, theme::bold_family()),
            Color32::WHITE,
        );
        let mut font = egui::TextStyle::Body.resolve(ui.style());
        if selected {
            font.family = theme::bold_family();
        }
        let galley = painter.layout_no_wrap(name.to_string(), font, p.text);
        painter.galley(rect.left_center() + vec2(66.0, -galley.size().y / 2.0), galley, p.text);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}
