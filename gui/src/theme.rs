use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::style::{Selection, WidgetVisuals};
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    TextStyle, Theme, ThemePreference, Visuals,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    Light,
    Dark,
}

impl ThemeChoice {
    pub fn toggle(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub card: Color32,
    pub field: Color32,
    pub subtle: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_text: Color32,
    pub on_accent: Color32,
    pub border: Color32,
    pub track: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub error_soft: Color32,
    pub overlay: Color32,
}

impl ThemeChoice {
    pub fn palette(self) -> Palette {
        match self {
            Self::Light => Palette {
                bg: Color32::from_rgb(0xFA, 0xF9, 0xF5),
                card: Color32::from_rgb(0xFF, 0xFD, 0xF9),
                field: Color32::from_rgb(0xF4, 0xF0, 0xE8),
                subtle: Color32::from_rgb(0xF1, 0xEC, 0xE3),
                text: Color32::from_rgb(0x1F, 0x1E, 0x1D),
                muted: Color32::from_rgb(0x73, 0x6D, 0x63),
                accent: Color32::from_rgb(0xD9, 0x77, 0x57),
                accent_soft: Color32::from_rgb(0xFB, 0xED, 0xE7),
                accent_text: Color32::from_rgb(0xB9, 0x5C, 0x3C),
                on_accent: Color32::WHITE,
                border: Color32::from_rgb(0xE7, 0xE0, 0xD4),
                track: Color32::from_rgb(0xEC, 0xE6, 0xDB),
                success: Color32::from_rgb(0x4F, 0x8A, 0x5B),
                success_soft: Color32::from_rgb(0xE9, 0xF2, 0xEA),
                warning: Color32::from_rgb(0xA7, 0x6A, 0x1D),
                error: Color32::from_rgb(0xB2, 0x47, 0x36),
                error_soft: Color32::from_rgb(0xFA, 0xE9, 0xE5),
                overlay: Color32::from_rgba_premultiplied(0x1F, 0x1E, 0x1D, 0x88),
            },
            Self::Dark => Palette {
                bg: Color32::from_rgb(0x1E, 0x1D, 0x1B),
                card: Color32::from_rgb(0x26, 0x25, 0x22),
                field: Color32::from_rgb(0x20, 0x1F, 0x1D),
                subtle: Color32::from_rgb(0x2C, 0x2A, 0x27),
                text: Color32::from_rgb(0xF2, 0xEC, 0xE2),
                muted: Color32::from_rgb(0xA9, 0xA0, 0x94),
                accent: Color32::from_rgb(0xD9, 0x77, 0x57),
                accent_soft: Color32::from_rgb(0x3A, 0x2A, 0x24),
                accent_text: Color32::from_rgb(0xE9, 0xA1, 0x84),
                on_accent: Color32::WHITE,
                border: Color32::from_rgb(0x38, 0x35, 0x30),
                track: Color32::from_rgb(0x3A, 0x37, 0x32),
                success: Color32::from_rgb(0x7F, 0xB8, 0x8A),
                success_soft: Color32::from_rgb(0x24, 0x30, 0x26),
                warning: Color32::from_rgb(0xE0, 0xB3, 0x6A),
                error: Color32::from_rgb(0xE0, 0x8A, 0x7C),
                error_soft: Color32::from_rgb(0x3A, 0x24, 0x21),
                overlay: Color32::from_rgba_premultiplied(0, 0, 0, 0xAA),
            },
        }
    }

    pub fn visuals(self) -> Visuals {
        let p = self.palette();
        let mut visuals = if self.is_dark() {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.dark_mode = self.is_dark();
        visuals.override_text_color = Some(p.text);
        visuals.weak_text_color = Some(p.muted);
        visuals.panel_fill = p.bg;
        visuals.window_fill = p.card;
        visuals.window_stroke = Stroke::new(1.0, p.border);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.extreme_bg_color = p.field;
        visuals.text_edit_bg_color = Some(p.field);
        visuals.faint_bg_color = p.subtle;
        visuals.selection = Selection {
            bg_fill: p.accent.gamma_multiply(0.22),
            stroke: Stroke::new(1.0, p.accent),
        };
        visuals.hyperlink_color = p.accent_text;
        visuals.warn_fg_color = p.warning;
        visuals.error_fg_color = p.error;
        visuals.button_frame = true;
        visuals.slider_trailing_fill = true;

        visuals.widgets.noninteractive = WidgetVisuals {
            bg_fill: p.card,
            weak_bg_fill: p.card,
            bg_stroke: Stroke::new(1.0, p.border),
            fg_stroke: Stroke::new(1.0, p.text),
            corner_radius: CornerRadius::same(10),
            expansion: 0.0,
        };
        visuals.widgets.inactive = WidgetVisuals {
            bg_fill: p.subtle,
            weak_bg_fill: p.card,
            bg_stroke: Stroke::new(1.0, p.border),
            fg_stroke: Stroke::new(1.0, p.text),
            corner_radius: CornerRadius::same(10),
            expansion: 0.0,
        };
        visuals.widgets.hovered = WidgetVisuals {
            bg_fill: p.accent_soft,
            weak_bg_fill: p.accent_soft,
            bg_stroke: Stroke::new(1.0, p.accent),
            fg_stroke: Stroke::new(1.0, p.accent_text),
            corner_radius: CornerRadius::same(10),
            expansion: 0.0,
        };
        visuals.widgets.active = WidgetVisuals {
            bg_fill: p.accent,
            weak_bg_fill: p.accent,
            bg_stroke: Stroke::new(1.0, p.accent),
            fg_stroke: Stroke::new(1.0, p.on_accent),
            corner_radius: CornerRadius::same(10),
            expansion: 0.0,
        };
        visuals.widgets.open = WidgetVisuals {
            bg_fill: p.accent_soft,
            weak_bg_fill: p.card,
            bg_stroke: Stroke::new(1.0, p.accent),
            fg_stroke: Stroke::new(1.0, p.text),
            corner_radius: CornerRadius::same(10),
            expansion: 0.0,
        };
        visuals
    }
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    for theme in [Theme::Light, Theme::Dark] {
        let choice = if theme == Theme::Dark {
            ThemeChoice::Dark
        } else {
            ThemeChoice::Light
        };
        let mut style = theme.default_style();
        style.visuals = choice.visuals();
        style.spacing.item_spacing = egui::vec2(10.0, 12.0);
        style.spacing.button_padding = egui::vec2(14.0, 9.0);
        style.spacing.interact_size = egui::vec2(44.0, 36.0);
        style.spacing.window_margin = Margin::same(20);
        style.spacing.menu_margin = Margin::same(8);
        style.spacing.slider_width = 220.0;
        style.spacing.text_edit_width = 280.0;
        style.spacing.indent = 18.0;
        style.text_styles = BTreeMap::from([
            (
                TextStyle::Heading,
                FontId::new(26.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(15.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]);
        ctx.set_style_of(theme, style);
    }
}

pub fn apply(ctx: &egui::Context, choice: ThemeChoice) {
    let preference = match choice {
        ThemeChoice::Light => ThemePreference::Light,
        ThemeChoice::Dark => ThemePreference::Dark,
    };
    ctx.set_theme(preference);
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "noto_sans_cjk_sc".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/NotoSansCJKsc-Regular.otf"
        ))),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "noto_sans_cjk_sc".to_owned());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push("noto_sans_cjk_sc".to_owned());
    ctx.set_fonts(fonts);
}
