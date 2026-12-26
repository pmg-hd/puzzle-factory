//! Colours and sizes shared by all widgets.

use pf_scene::Color;

/// Look of the interface: smoked glass, dark enamel and brass.
#[derive(Clone, Debug)]
pub struct Theme {
    /// Glass panel gradient.
    pub panel_top: Color,
    pub panel_bottom: Color,
    pub panel_border: Color,
    /// Recessed areas: text fields, slider grooves, thumbnails.
    pub well_top: Color,
    pub well_bottom: Color,
    pub well_border: Color,
    /// Raised neutral controls.
    pub raised_top: Color,
    pub raised_bottom: Color,
    pub raised_lip: Color,
    /// Brass, from highlight to shade.
    pub accent_light: Color,
    pub accent: Color,
    pub accent_dark: Color,
    pub accent_lip: Color,
    pub on_accent: Color,
    pub danger_light: Color,
    pub danger: Color,
    pub danger_dark: Color,
    pub danger_lip: Color,
    pub success: Color,
    pub warning: Color,
    pub info: Color,
    pub text: Color,
    pub text_dim: Color,
    pub text_faint: Color,
    pub shadow: Color,
    /// Dimming behind modal dialogs.
    pub backdrop: Color,
    pub selection: Color,

    pub radius_panel: f32,
    pub radius_control: f32,
    pub radius_small: f32,
    /// Default control height; also the smallest comfortable touch target.
    pub control: f32,
    pub gap: f32,
    pub padding: f32,
    pub text_small: f32,
    pub text_body: f32,
    pub text_title: f32,
    pub text_display: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            panel_top: Color::hex(0x2a2d32).alpha(0.90),
            panel_bottom: Color::hex(0x15171a).alpha(0.94),
            panel_border: Color::hex(0xffffff).alpha(0.09),
            well_top: Color::hex(0x08090a).alpha(0.78),
            well_bottom: Color::hex(0x121417).alpha(0.70),
            well_border: Color::hex(0x000000).alpha(0.55),
            raised_top: Color::hex(0x484d55),
            raised_bottom: Color::hex(0x32363c),
            raised_lip: Color::hex(0x17191c),
            accent_light: Color::hex(0xffd685),
            accent: Color::hex(0xeeb04a),
            accent_dark: Color::hex(0xc98526),
            accent_lip: Color::hex(0x7a4a0e),
            on_accent: Color::hex(0x2a1a04),
            danger_light: Color::hex(0xf58a76),
            danger: Color::hex(0xdb5742),
            danger_dark: Color::hex(0xb03a28),
            danger_lip: Color::hex(0x5f1a10),
            success: Color::hex(0x86c97a),
            warning: Color::hex(0xf0b545),
            info: Color::hex(0x7cb7dd),
            text: Color::hex(0xf4f0e7),
            text_dim: Color::hex(0xb3afa5),
            text_faint: Color::hex(0x85827a),
            shadow: Color::hex(0x000000).alpha(0.5),
            backdrop: Color::hex(0x050607).alpha(0.62),
            selection: Color::hex(0xeeb04a).alpha(0.38),
            radius_panel: 16.0,
            radius_control: 10.0,
            radius_small: 6.0,
            control: 44.0,
            gap: 10.0,
            padding: 16.0,
            text_small: 13.0,
            text_body: 16.0,
            text_title: 22.0,
            text_display: 40.0,
        }
    }
}
