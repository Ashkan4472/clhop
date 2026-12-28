//! Colors, type and spacing. Follows the system's light or dark setting.

use eframe::egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    TextStyle, Theme, Ui, Visuals, vec2,
};
use std::sync::Arc;

pub struct Palette {
    pub page: Color32,
    pub sidebar: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub control: Color32,
    pub control_line: Color32,
    pub text: Color32,
    pub quiet: Color32,
    pub error: Color32,
    /// One per account, in order. The same color marks an account everywhere, so
    /// that it is hard to act on the wrong one.
    pub accounts: [Color32; 6],
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const LIGHT: Palette = Palette {
    page: rgb(0xFFFFFF),
    sidebar: rgb(0xF3F4F7),
    hover: rgb(0xE8EAEF),
    line: rgb(0xE0E3E9),
    control: rgb(0xFFFFFF),
    control_line: rgb(0xC3C9D4),
    text: rgb(0x191D26),
    quiet: rgb(0x545D6D),
    error: rgb(0xB3261E),
    accounts: [
        rgb(0x245FCB),
        rgb(0xA84A05),
        rgb(0x1A7046),
        rgb(0x7443CC),
        rgb(0xAF2F70),
        rgb(0x0B6E77),
    ],
};

const DARK: Palette = Palette {
    page: rgb(0x171A20),
    sidebar: rgb(0x111318),
    hover: rgb(0x242932),
    line: rgb(0x2A2F39),
    control: rgb(0x20242C),
    control_line: rgb(0x444C5A),
    text: rgb(0xE7E9EE),
    quiet: rgb(0x9FA8B7),
    error: rgb(0xFF9A90),
    accounts: [
        rgb(0x7FAEFF),
        rgb(0xF2A35E),
        rgb(0x67CB96),
        rgb(0xBBA1FF),
        rgb(0xF28FBC),
        rgb(0x5FCAD4),
    ],
};

pub fn palette(ui: &Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

impl Palette {
    pub fn account(&self, index: usize) -> Color32 {
        self.accounts[index % self.accounts.len()]
    }
}

pub fn strong() -> FontFamily {
    FontFamily::Name("strong".into())
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let faces: [(&str, &'static [u8]); 2] = [
        (
            "plex",
            include_bytes!("../../assets/fonts/IBMPlexSans-Regular.ttf"),
        ),
        (
            "plex-strong",
            include_bytes!("../../assets/fonts/IBMPlexSans-SemiBold.ttf"),
        ),
    ];
    for (name, bytes) in faces {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    // The built-in fonts stay behind Plex, for the characters it lacks.
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let with = |face: &str| [vec![face.to_string()], fallback.clone()].concat();
    fonts
        .families
        .insert(FontFamily::Proportional, with("plex"));
    fonts.families.insert(strong(), with("plex-strong"));
    ctx.set_fonts(fonts);

    for (theme, p) in [(Theme::Light, &LIGHT), (Theme::Dark, &DARK)] {
        ctx.set_visuals_of(theme, visuals(theme, p));
        ctx.style_mut_of(theme, |style| {
            style.text_styles = [
                (TextStyle::Small, FontId::proportional(12.5)),
                (TextStyle::Body, FontId::proportional(14.0)),
                (TextStyle::Button, FontId::proportional(14.0)),
                (TextStyle::Heading, FontId::new(22.0, strong())),
                (TextStyle::Monospace, FontId::monospace(12.5)),
            ]
            .into();
            style.spacing.item_spacing = vec2(8.0, 6.0);
            style.spacing.button_padding = vec2(12.0, 5.0);
            style.spacing.interact_size.y = 30.0;
            style.spacing.menu_margin = Margin::same(6);
            style.interaction.selectable_labels = false;
        });
    }
}

fn visuals(theme: Theme, p: &Palette) -> Visuals {
    let mut v = theme.default_visuals();
    v.panel_fill = p.page;
    v.window_fill = p.page;
    v.window_stroke = Stroke::new(1.0, p.line);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = p.control;
    v.faint_bg_color = p.sidebar;
    v.weak_text_color = Some(p.quiet);
    v.error_fg_color = p.error;
    // Neutral, as colors stand for accounts. The stroke is also the ring around
    // the control that has the keyboard.
    v.selection.bg_fill = p.line;
    v.selection.stroke = Stroke::new(1.5, p.text);
    let states = [
        (&mut v.widgets.noninteractive, p.page, p.line, p.text),
        (&mut v.widgets.inactive, p.control, p.control_line, p.text),
        (&mut v.widgets.hovered, p.hover, p.quiet, p.text),
        (&mut v.widgets.active, p.line, p.text, p.text),
        (&mut v.widgets.open, p.hover, p.quiet, p.text),
    ];
    for (state, fill, line, text) in states {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, line);
        state.fg_stroke = Stroke::new(1.0, text);
        state.corner_radius = CornerRadius::same(6);
        state.expansion = 0.0;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let [r, g, b, _] = eframe::egui::Rgba::from(c).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn text_is_readable_on_every_ground() {
        for p in [&LIGHT, &DARK] {
            for ground in [p.page, p.sidebar, p.hover, p.control] {
                for text in [&[p.text, p.quiet, p.error][..], &p.accounts].concat() {
                    let c = contrast(text, ground);
                    assert!(c >= 4.5, "{text:?} on {ground:?}: {c}");
                }
            }
        }
    }
}
