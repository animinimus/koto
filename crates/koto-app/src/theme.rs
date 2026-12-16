use rune::Color;

/// Converts an 8-bit sRGB hex triplet (`0xRRGGBB`) and straight alpha into Rune's linear sRGB `Color`.
#[inline]
pub fn srgb_hex(hex: u32, alpha: f32) -> Color {
    let r = srgb_u8_to_linear(((hex >> 16) & 0xFF) as u8);
    let g = srgb_u8_to_linear(((hex >> 8) & 0xFF) as u8);
    let b = srgb_u8_to_linear((hex & 0xFF) as u8);
    Color {
        r,
        g,
        b,
        a: alpha.clamp(0.0, 1.0),
    }
}

#[inline]
fn srgb_u8_to_linear(channel: u8) -> f32 {
    let c = channel as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Semantic color & glass tokens for Koto (Dark Mode first, structured for Light Mode inversion).
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub dark: bool,
    pub bg_canvas: Color,
    pub bg_glass_elevated: Color,
    pub bg_blurred_glass: Color,
    pub bg_cutout: Color,
    pub bg_surface: Color,
    pub bg_surface_hover: Color,
    pub border_subtle: Color,
    pub border_strong: Color,
    pub glass_highlight: Color,
    pub switch_on_track: Color,
    pub switch_off_track: Color,
    pub switch_thumb: Color,
    pub close_hover_bg: Color,
    pub close_hover_fg: Color,
    pub text_primary: Color,
    pub text_muted: Color,
    pub text_dim: Color,
    pub accent_primary: Color,
    pub accent_soft: Color,
    pub accent_green: Color,
    pub accent_green_soft: Color,
    pub accent_amber: Color,
    pub accent_amber_soft: Color,
    pub accent_red_soft: Color,
    pub dither_cool: Color,
    pub dither_highlight: Color,
    pub dither_yell: Color,
    pub chladni_palette: [Color; 5],
}

impl ThemeTokens {
    /// Default obsidian Dark Mode palette with slate-silver two-tone accents and Chladni mode hues.
    pub fn dark() -> Self {
        Self {
            dark: true,
            bg_canvas: srgb_hex(0x0A0A0B, 1.0),
            bg_glass_elevated: srgb_hex(0x14141A, 0.50),
            bg_blurred_glass: srgb_hex(0x121216, 0.44),
            bg_cutout: srgb_hex(0x14141A, 0.85),
            bg_surface: srgb_hex(0xFFFFFF, 0.067),
            bg_surface_hover: srgb_hex(0xFFFFFF, 0.114),
            border_subtle: srgb_hex(0xFFFFFF, 0.086),
            border_strong: srgb_hex(0xFFFFFF, 0.165),
            glass_highlight: srgb_hex(0xFFFFFF, 0.11),
            switch_on_track: srgb_hex(0x5B7CB5, 1.0),
            switch_off_track: srgb_hex(0x14141A, 0.85),
            switch_thumb: Color::WHITE,
            close_hover_bg: srgb_hex(0xD93B3B, 0.90),
            close_hover_fg: Color::WHITE,
            text_primary: srgb_hex(0xF3F3F4, 1.0),
            text_muted: srgb_hex(0x94949E, 1.0),
            text_dim: srgb_hex(0x5A5A64, 1.0),
            accent_primary: srgb_hex(0x9FB4D9, 1.0),
            accent_soft: srgb_hex(0x9FB4D9, 0.16),
            accent_green: srgb_hex(0x5FD18B, 1.0),
            accent_green_soft: srgb_hex(0x5FD18B, 0.14),
            accent_amber: srgb_hex(0xE6A23C, 1.0),
            accent_amber_soft: srgb_hex(0xE6A23C, 0.16),
            accent_red_soft: srgb_hex(0xE86552, 0.14),
            dither_cool: srgb_hex(0x7C869B, 1.0),
            dither_highlight: srgb_hex(0xE8EDF7, 1.0),
            dither_yell: srgb_hex(0xE86552, 1.0),
            chladni_palette: [
                srgb_hex(0x8892CF, 1.0), // (2,3) low: indigo-slate
                srgb_hex(0x6AB8CC, 1.0), // (3,5) low-mid: ice-cyan
                srgb_hex(0x70CFA4, 1.0), // (2,5) mid: seafoam-sage
                srgb_hex(0xC9B47E, 1.0), // (4,7) upper-mid: warm sand
                srgb_hex(0xDC8492, 1.0), // (5,8) high: muted rose
            ],
        }
    }

    /// Cleanly inverted Light Mode palette preserving contrast and semantic roles.
    #[allow(dead_code)]
    pub fn light() -> Self {
        Self {
            dark: false,
            bg_canvas: srgb_hex(0xF5F5F7, 1.0),
            bg_glass_elevated: srgb_hex(0xFFFFFF, 0.88),
            bg_blurred_glass: srgb_hex(0xFAFAFC, 0.62),
            bg_cutout: srgb_hex(0x000000, 0.06),
            bg_surface: srgb_hex(0x000000, 0.05),
            bg_surface_hover: srgb_hex(0x000000, 0.09),
            border_subtle: srgb_hex(0x000000, 0.08),
            border_strong: srgb_hex(0x000000, 0.14),
            glass_highlight: srgb_hex(0xFFFFFF, 0.65),
            switch_on_track: srgb_hex(0x3F63A8, 1.0),
            switch_off_track: srgb_hex(0x000000, 0.14),
            switch_thumb: Color::WHITE,
            close_hover_bg: srgb_hex(0xD93B3B, 0.90),
            close_hover_fg: Color::WHITE,
            text_primary: srgb_hex(0x141418, 1.0),
            text_muted: srgb_hex(0x5C5C66, 1.0),
            text_dim: srgb_hex(0x8A8A96, 1.0),
            accent_primary: srgb_hex(0x3F63A8, 1.0),
            accent_soft: srgb_hex(0x3F63A8, 0.14),
            accent_green: srgb_hex(0x2EA665, 1.0),
            accent_green_soft: srgb_hex(0x2EA665, 0.14),
            accent_amber: srgb_hex(0xC97A16, 1.0),
            accent_amber_soft: srgb_hex(0xC97A16, 0.14),
            accent_red_soft: srgb_hex(0xD64F3D, 0.14),
            dither_cool: srgb_hex(0x5B667C, 1.0),
            dither_highlight: srgb_hex(0x1E2636, 1.0),
            dither_yell: srgb_hex(0xD64F3D, 1.0),
            chladni_palette: [
                srgb_hex(0x535FA8, 1.0),
                srgb_hex(0x358DA3, 1.0),
                srgb_hex(0x389E74, 1.0),
                srgb_hex(0xA68A4B, 1.0),
                srgb_hex(0xBA5768, 1.0),
            ],
        }
    }
}
