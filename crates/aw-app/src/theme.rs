use rune::Color;

pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AwTheme {
    pub text: Color,
    pub text_muted: Color,
    pub background: Color,
    pub surface: Color,
    pub surface_muted: Color,
    pub border: Color,
    pub border_light: Color,
    pub primary: Color,
    pub primary_soft: Color,
    pub success: Color,
    pub danger: Color,
    pub warning: Color,
    pub info: Color,
    pub category_green: Color,
    pub category_cyan: Color,
    pub uncategorized: Color,
    pub nav_active_bg: Color,
}

impl AwTheme {
    pub const LIGHT: Self = Self {
        text: rgb(60, 66, 87),
        text_muted: rgb(108, 117, 125),
        background: rgb(247, 250, 252),
        surface: rgb(255, 255, 255),
        surface_muted: rgb(248, 249, 250),
        border: rgb(224, 224, 224),
        border_light: rgb(234, 236, 239),
        primary: rgb(10, 120, 255),
        primary_soft: rgb(222, 241, 255),
        success: rgb(40, 167, 69),
        danger: rgb(220, 53, 69),
        warning: rgb(255, 193, 7),
        info: rgb(209, 236, 241),
        category_green: rgb(45, 211, 111),
        category_cyan: rgb(84, 209, 234),
        uncategorized: rgb(204, 204, 204),
        nav_active_bg: rgb(238, 244, 252),
    };

    pub const DARK: Self = Self {
        text: rgb(222, 226, 230),
        text_muted: rgb(173, 181, 189),
        background: rgb(22, 25, 30),
        surface: rgb(32, 36, 43),
        surface_muted: rgb(39, 44, 52),
        border: rgb(66, 72, 82),
        border_light: rgb(55, 61, 70),
        primary: rgb(77, 156, 255),
        primary_soft: rgb(31, 64, 104),
        success: rgb(63, 185, 80),
        danger: rgb(240, 92, 108),
        warning: rgb(227, 179, 65),
        info: rgb(27, 74, 82),
        category_green: rgb(45, 211, 111),
        category_cyan: rgb(84, 209, 234),
        uncategorized: rgb(104, 110, 118),
        nav_active_bg: rgb(42, 55, 72),
    };
}

pub fn theme(dark: bool) -> AwTheme {
    if dark { AwTheme::DARK } else { AwTheme::LIGHT }
}
