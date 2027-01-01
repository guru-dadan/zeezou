//! The look of the app: the colors and sizes of the design, applied to egui.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke, TextStyle, Theme, Ui,
    Visuals, vec2,
};

pub struct Palette {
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
/// The dark side panel, in both themes.
pub const SIDE_BG: Color32 = rgb(0x0E1428);

/// The color of the tile of a program, with white text on it.
pub fn service_color(name: &str) -> Color32 {
    match name.to_ascii_lowercase().as_str() {
        "nginx" => rgb(0x0B7A3B),
        "php" => rgb(0x5B5FA3),
        "mysql" => rgb(0x00657F),
        "postgresql" => rgb(0x2F5D9E),
        "redis" => rgb(0xB3261E),
        "mailpit" => rgb(0xB5520C),
        "phpmyadmin" => rgb(0x9A5B00),
        _ => rgb(0x55607F),
    }
}

/// The background of an error message. White text on it has enough contrast in both themes.
pub const ERROR_BG: Color32 = rgb(0xA31D1D);
/// Smallest height of a button that a person must be able to hit.
pub const TARGET: f32 = 44.0;

pub const LIGHT: Palette = Palette {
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

/// The family of bold text. It always exists: without a bold font on this system it is the normal one.
pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Text in bold, for titles and names.
pub fn bold(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).family(bold_family())
}

/// The first file in the list that can be read.
fn first_font(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|path| std::fs::read(path).ok())
}

/// Uses the fonts that the system already has, so that nothing is downloaded or shipped: the fonts that come
/// with egui are light and have no bold. When the system has none of these, the fonts of egui stay.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let regular = first_font(&[
        r"C:\Windows\Fonts\segoeui.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    ]);
    let strong = first_font(&[
        r"C:\Windows\Fonts\seguisb.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/google-noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
    ]);
    let mono = first_font(&[
        r"C:\Windows\Fonts\consola.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/dejavu/DejaVuSansMono.ttf",
    ]);
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: Vec<u8>, family: FontFamily| {
        fonts.font_data.insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(family).or_default().insert(0, name.to_string());
    };
    if let Some(bytes) = regular {
        add(&mut fonts, "system-regular", bytes, FontFamily::Proportional);
    }
    if let Some(bytes) = mono {
        add(&mut fonts, "system-mono", bytes, FontFamily::Monospace);
    }
    // The bold family falls back to the normal one for any sign that the bold font does not have.
    let mut bold_list = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some(bytes) = strong {
        fonts.font_data.insert("system-bold".to_string(), Arc::new(FontData::from_owned(bytes)));
        bold_list.insert(0, "system-bold".to_string());
    }
    fonts.families.insert(bold_family(), bold_list);
    ctx.set_fonts(fonts);
}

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
    install_fonts(ctx);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(28.0, bold_family())),
            (TextStyle::Body, FontId::new(16.0, FontFamily::Proportional)),
            // Buttons are bold, as in the design, so that they are easy to tell from text.
            (TextStyle::Button, FontId::new(16.0, bold_family())),
            (TextStyle::Small, FontId::new(13.5, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(14.5, FontFamily::Monospace)),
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
