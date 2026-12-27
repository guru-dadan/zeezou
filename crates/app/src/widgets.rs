//! Widgets that egui does not have: a row of a menu or a tree, with its text on the left.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2,
};

use crate::theme::Palette;

/// A clickable row. `tag` is a short note on the right.
pub fn row(
    ui: &mut Ui,
    p: &Palette,
    text: &str,
    selected: bool,
    size: egui::Vec2,
    tag: Option<(&str, Color32)>,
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
        painter.rect_filled(rect, 6, fill);
        if response.has_focus() {
            painter.rect_stroke(rect, 6, Stroke::new(3.0, p.link), StrokeKind::Inside);
        }
        let font = egui::TextStyle::Body.resolve(ui.style());
        let tag_width = tag.map_or(0.0, |(t, _)| {
            painter.layout_no_wrap(t.to_string(), egui::FontId::proportional(13.0), Color32::WHITE).size().x + 8.0
        });
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, p.text);
        job.wrap.max_width = (rect.width() - 20.0 - tag_width).max(20.0);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        job.wrap.overflow_character = Some('…');
        let galley = painter.layout_job(job);
        let at = rect.left_center() + vec2(10.0, -galley.size().y / 2.0);
        painter.galley(at, galley, p.text);
        if let Some((tag, color)) = tag {
            painter.text(
                rect.right_center() - vec2(10.0, 0.0),
                Align2::RIGHT_CENTER,
                tag,
                egui::FontId::proportional(13.0),
                color,
            );
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}
