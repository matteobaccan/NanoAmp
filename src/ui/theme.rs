// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use crate::config::Theme;
use eframe::egui::{self, Color32, Stroke};

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub outer_bg: Color32,
    pub outer_border: Color32,
    pub chassis_bg: Color32,
    pub panel_bg: Color32,
    pub titlebar_bg: Color32,
    pub titlebar_stripe_hi: Color32,
    pub titlebar_stripe_lo: Color32,
    pub title_text: Color32,
    pub bevel_light: Color32,
    pub bevel_dark: Color32,
    pub btn_bg: Color32,
    pub btn_bg_hover: Color32,
    pub btn_bg_active: Color32,
    pub lcd_bg: Color32,
    pub lcd_green: Color32,
    pub lcd_green_dim: Color32,
    pub lcd_amber: Color32,
    pub lcd_cyan: Color32,
    pub lcd_red: Color32,
    pub text_main: Color32,
    pub text_muted: Color32,
    pub pl_active_bg: Color32,
    pub pl_selected_bg: Color32,
    pub seek_fill: Color32,
    pub thumb_fill: Color32,
    pub spec_low: Color32,
    pub spec_mid: Color32,
    pub spec_high: Color32,
    pub spec_peak: Color32,
    pub spec_unlit: Color32,
    pub hardware_chrome: bool,
}

impl ThemePalette {
    pub fn for_theme(theme: Theme) -> Self {
        match theme {
            Theme::NanoAmp => Self::nanoamp(),
            Theme::NanoAmpClassic => Self::nanoamp_classic(),
        }
    }

    /// Scales background alpha (0% to 100%) for frameless window transparency
    /// while keeping glowing LCD text, spectrum bars, and borders crisp and readable.
    pub fn with_opacity(mut self, opacity: f32) -> Self {
        let a = opacity.clamp(0.0, 1.0);
        if a >= 0.995 {
            return self;
        }
        let scale = |c: Color32, factor: f32| -> Color32 {
            let alpha = ((c.a() as f32) * factor).round().clamp(0.0, 255.0) as u8;
            Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
        };
        let lcd_a = (a * 0.92).clamp(0.0, 1.0);
        self.outer_bg = scale(self.outer_bg, a);
        self.chassis_bg = scale(self.chassis_bg, a);
        self.panel_bg = scale(self.panel_bg, a);
        self.titlebar_bg = scale(self.titlebar_bg, a);
        self.btn_bg = scale(self.btn_bg, a);
        self.btn_bg_hover = scale(self.btn_bg_hover, (a + 0.15).min(1.0));
        self.btn_bg_active = scale(self.btn_bg_active, (a + 0.10).min(1.0));
        self.lcd_bg = scale(self.lcd_bg, lcd_a);
        self.pl_active_bg = scale(self.pl_active_bg, a);
        self.pl_selected_bg = scale(self.pl_selected_bg, a);
        self
    }

    /// Signature brushed dark-metal hardware rackmount palette (matching social-preview):
    /// gunmetal steel plates, corner rivets/screws, dark-glass phosphor LCD & LED matrix.
    pub fn nanoamp() -> Self {
        Self {
            outer_bg: Color32::from_rgb(13, 16, 23),
            outer_border: Color32::from_rgb(104, 115, 138),
            chassis_bg: Color32::from_rgb(38, 43, 55),
            panel_bg: Color32::from_rgb(26, 30, 40),
            titlebar_bg: Color32::from_rgb(29, 35, 48),
            titlebar_stripe_hi: Color32::from_rgb(90, 102, 126),
            titlebar_stripe_lo: Color32::from_rgb(16, 19, 27),
            title_text: Color32::from_rgb(228, 236, 248),
            bevel_light: Color32::from_rgb(102, 113, 136),
            bevel_dark: Color32::from_rgb(10, 12, 18),
            btn_bg: Color32::from_rgb(52, 58, 74),
            btn_bg_hover: Color32::from_rgb(70, 78, 98),
            btn_bg_active: Color32::from_rgb(26, 30, 40),
            lcd_bg: Color32::from_rgb(6, 12, 14),
            lcd_green: Color32::from_rgb(0, 238, 108),
            lcd_green_dim: Color32::from_rgb(24, 96, 62),
            lcd_amber: Color32::from_rgb(255, 198, 66),
            lcd_cyan: Color32::from_rgb(80, 222, 255),
            lcd_red: Color32::from_rgb(255, 76, 68),
            text_main: Color32::from_rgb(228, 234, 244),
            text_muted: Color32::from_rgb(144, 154, 176),
            pl_active_bg: Color32::from_rgb(14, 58, 92),
            pl_selected_bg: Color32::from_rgb(20, 38, 56),
            seek_fill: Color32::from_rgb(0, 184, 92),
            thumb_fill: Color32::from_rgb(112, 122, 146),
            spec_low: Color32::from_rgb(0, 236, 106),
            spec_mid: Color32::from_rgb(255, 204, 52),
            spec_high: Color32::from_rgb(255, 68, 56),
            spec_peak: Color32::from_rgb(255, 92, 74),
            spec_unlit: Color32::from_rgb(17, 30, 28),
            hardware_chrome: true,
        }
    }

    /// Classic Winamp 2.x tribute skin: metallic blue-grey chassis, golden-brass
    /// titlebar stripes, pure black LCD with electric lime matrix text, royal-blue
    /// active playlist highlight, and classic fire-gradient spectrum analyzer.
    pub fn nanoamp_classic() -> Self {
        Self {
            outer_bg: Color32::from_rgb(18, 20, 30),
            outer_border: Color32::from_rgb(112, 120, 152),
            chassis_bg: Color32::from_rgb(44, 48, 66),
            panel_bg: Color32::from_rgb(34, 38, 54),
            titlebar_bg: Color32::from_rgb(26, 42, 86),
            titlebar_stripe_hi: Color32::from_rgb(232, 192, 62),
            titlebar_stripe_lo: Color32::from_rgb(108, 84, 16),
            title_text: Color32::from_rgb(255, 234, 122),
            bevel_light: Color32::from_rgb(118, 126, 158),
            bevel_dark: Color32::from_rgb(10, 12, 18),
            btn_bg: Color32::from_rgb(76, 82, 106),
            btn_bg_hover: Color32::from_rgb(98, 106, 136),
            btn_bg_active: Color32::from_rgb(42, 46, 64),
            lcd_bg: Color32::from_rgb(0, 0, 0),
            lcd_green: Color32::from_rgb(0, 255, 36),
            lcd_green_dim: Color32::from_rgb(20, 110, 30),
            lcd_amber: Color32::from_rgb(255, 214, 46),
            lcd_cyan: Color32::from_rgb(104, 212, 255),
            lcd_red: Color32::from_rgb(255, 56, 48),
            text_main: Color32::from_rgb(236, 240, 248),
            text_muted: Color32::from_rgb(164, 174, 198),
            pl_active_bg: Color32::from_rgb(0, 0, 196),
            pl_selected_bg: Color32::from_rgb(16, 28, 96),
            seek_fill: Color32::from_rgb(220, 176, 42),
            thumb_fill: Color32::from_rgb(154, 162, 190),
            spec_low: Color32::from_rgb(0, 242, 0),
            spec_mid: Color32::from_rgb(232, 248, 0),
            spec_high: Color32::from_rgb(255, 34, 24),
            spec_peak: Color32::from_rgb(255, 255, 255),
            spec_unlit: Color32::from_rgb(10, 18, 12),
            hardware_chrome: false,
        }
    }

    pub fn apply_to_ctx(self, ctx: &egui::Context) {
        let mut visuals = egui::Visuals::dark();
        visuals.window_fill = self.chassis_bg;
        visuals.panel_fill = self.chassis_bg;
        visuals.window_stroke = Stroke::new(1.0_f32, self.bevel_light);
        visuals.extreme_bg_color = self.lcd_bg;
        visuals.faint_bg_color = Color32::from_rgb(12, 16, 24);
        visuals.override_text_color = Some(self.text_main);
        visuals.widgets.noninteractive.bg_fill = self.panel_bg;
        visuals.widgets.noninteractive.weak_bg_fill = self.panel_bg;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.bevel_dark);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.text_main);
        visuals.widgets.inactive.bg_fill = self.btn_bg;
        visuals.widgets.inactive.weak_bg_fill = self.btn_bg;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, self.bevel_dark);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, self.text_main);
        visuals.widgets.hovered.bg_fill = self.btn_bg_hover;
        visuals.widgets.hovered.weak_bg_fill = self.btn_bg_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, self.bevel_light);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.active.bg_fill = self.btn_bg_active;
        visuals.widgets.active.weak_bg_fill = self.btn_bg_active;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, self.lcd_green);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, self.lcd_green);
        visuals.widgets.open.bg_fill = self.panel_bg;
        visuals.widgets.open.weak_bg_fill = self.panel_bg;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, self.bevel_light);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, self.title_text);
        visuals.selection.bg_fill = self.pl_active_bg;
        visuals.selection.stroke = Stroke::new(1.0_f32, self.lcd_green);
        ctx.set_theme(egui::Theme::Dark);
        ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
        ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
        ctx.set_visuals(visuals);
    }
}
