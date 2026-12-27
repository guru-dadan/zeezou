//! The look of the app: the colors and sizes of the design, applied to egui.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Theme, Ui, Visuals, vec2};

pub struct Palette {
    pub header: Color32,
    pub header_soft: Color32,
    pub page: Color32,
    pub sidebar: Color32,
    pub selected: Color32,
    pub hover: Color32,
    pub faint: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub link: Color32,
    pub good: Color32,
    pub bad: Color32,
    pub note: Color32,
    pub note_text: Color32,
    pub code_bg: Color32,
    pub code_text: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The main button. Dark text on amber has enough contrast in both themes.
pub const AMBER: Color32 = rgb(0xFFC63D);
pub const ON_AMBER: Color32 = rgb(0x141C33);
pub const ON_HEADER: Color32 = Color32::WHITE;
/// The dot in the footer when only some of the services run. It is a mark beside text, not text.
pub const WARN: Color32 = rgb(0xC77700);
/// The background of an error message. White text on it has enough contrast in both themes.
pub const ERROR_BG: Color32 = rgb(0xA31D1D);
/// Smallest height of a button that a person must be able to hit.
pub const TARGET: f32 = 44.0;

pub const LIGHT: Palette = Palette {
    header: rgb(0x141C33),
    header_soft: rgb(0x27314F),
    page: Color32::WHITE,
    sidebar: rgb(0xE8EDF5),
    selected: rgb(0xC5D2EA),
    hover: rgb(0xD9E0EC),
    faint: rgb(0xF1F4F9),
    border: rgb(0xC3CDDF),
    text: rgb(0x141C33),
    muted: rgb(0x55607F),
    link: rgb(0x2440B8),
    good: rgb(0x0B5F43),
    bad: rgb(0xA31D1D),
    note: rgb(0xFFE7A8),
    note_text: rgb(0x141C33),
    code_bg: rgb(0x141C33),
    code_text: rgb(0xE8EDF5),
};

pub const DARK: Palette = Palette {
    header: rgb(0x0B1020),
    header_soft: rgb(0x1E2845),
    page: rgb(0x0F1424),
    sidebar: rgb(0x171E33),
    selected: rgb(0x2E3A5F),
    hover: rgb(0x232C48),
    faint: rgb(0x1B2238),
    border: rgb(0x34405F),
    text: rgb(0xE8EDF5),
    muted: rgb(0xA3AECB),
    link: rgb(0x8FA8FF),
    good: rgb(0x5FD3A0),
    bad: rgb(0xFF8A8A),
    note: rgb(0x5A4A14),
    note_text: rgb(0xFFF3D1),
    code_bg: rgb(0x0A0E1B),
    code_text: rgb(0xD6DEEE),
};

pub fn palette(ui: &Ui) -> &'static Palette {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

fn colors(v: &mut Visuals, p: &Palette) {
    v.panel_fill = p.page;
    v.window_fill = p.page;
    v.extreme_bg_color = p.page;
    v.faint_bg_color = p.faint;
    v.hyperlink_color = p.link;
    v.selection.bg_fill = p.selected;
    // The ring around the control that has the keyboard focus.
    v.selection.stroke = Stroke::new(3.0, p.link);
    v.override_text_color = Some(p.text);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.noninteractive.fg_stroke.color = p.text;
    v.widgets.inactive.fg_stroke.color = p.text;
    v.widgets.inactive.bg_fill = p.page;
    v.widgets.inactive.weak_bg_fill = p.page;
    v.widgets.inactive.bg_stroke = Stroke::new(1.5, p.muted);
    v.widgets.hovered.fg_stroke.color = p.text;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.5, p.text);
    v.widgets.active.fg_stroke.color = p.text;
    v.widgets.active.weak_bg_fill = p.selected;
    v.widgets.active.bg_fill = p.selected;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.corner_radius = CornerRadius::same(8);
    }
}

/// `system`, `dark`, or anything else for light, which is the design.
pub fn preference(text: &str) -> egui::ThemePreference {
    match text {
        "system" => egui::ThemePreference::System,
        "dark" => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::Light,
    }
}

pub fn apply(ctx: &egui::Context, theme: &str) {
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(26.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(15.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(13.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(14.0, FontFamily::Monospace)),
        ]
        .into();
        style.spacing.item_spacing = vec2(10.0, 10.0);
        style.spacing.button_padding = vec2(16.0, 8.0);
        style.spacing.interact_size.y = 34.0;
    });
    ctx.style_mut_of(Theme::Light, |style| colors(&mut style.visuals, &LIGHT));
    ctx.style_mut_of(Theme::Dark, |style| colors(&mut style.visuals, &DARK));
    ctx.set_theme(preference(theme));
}
