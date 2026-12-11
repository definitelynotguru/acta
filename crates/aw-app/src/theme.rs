use rune::Color;

pub fn rgb(r: u8, g: u8, b: u8) -> Color {
    // Rune colors are linear-light internally; CSS hex colors are sRGB-encoded.
    // Decode here so aw-webui's authored colors render at the same intensity.
    Color {
        r: rune::color::srgb_decode(r as f32 / 255.0),
        g: rune::color::srgb_decode(g as f32 / 255.0),
        b: rune::color::srgb_decode(b as f32 / 255.0),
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
    pub nav_text: Color,
    pub nav_hover: Color,
    pub brand_text: Color,
    pub footer_text: Color,
    pub footer_muted: Color,
    pub footer_heart: Color,
    /// ActivityWatch's tab accent, distinct from Bootstrap's primary blue.
    pub active_highlight: Color,
}

impl AwTheme {
    fn light() -> Self {
        Self {
            text: rgb(60, 66, 87),
            text_muted: rgb(108, 117, 125),
            background: rgb(247, 250, 252),
            surface: rgb(255, 255, 255),
            surface_muted: rgb(248, 249, 250),
            border: rgb(224, 224, 224),
            border_light: rgb(234, 236, 239),
            primary: rgb(0, 123, 255),
            primary_soft: rgb(222, 241, 255),
            success: rgb(40, 167, 69),
            danger: rgb(220, 53, 69),
            warning: rgb(255, 193, 7),
            info: rgb(209, 236, 241),
            category_green: rgb(45, 211, 111),
            category_cyan: rgb(84, 209, 234),
            uncategorized: rgb(204, 204, 204),
            nav_active_bg: rgb(238, 244, 252),
            nav_text: rgb(85, 85, 85),
            nav_hover: rgb(221, 221, 221),
            brand_text: rgb(0, 0, 0),
            footer_text: rgb(85, 85, 85),
            footer_muted: rgb(136, 136, 136),
            footer_heart: rgb(238, 85, 85),
            active_highlight: rgb(10, 120, 255),
        }
    }

    fn dark() -> Self {
        Self {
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
            nav_text: rgb(210, 210, 210),
            nav_hover: rgb(68, 68, 68),
            brand_text: rgb(245, 245, 245),
            footer_text: rgb(190, 190, 190),
            footer_muted: rgb(150, 150, 150),
            footer_heart: rgb(238, 85, 85),
            active_highlight: rgb(10, 120, 255),
        }
    }
}

pub fn theme(dark: bool) -> AwTheme {
    if dark {
        AwTheme::dark()
    } else {
        AwTheme::light()
    }
}

/// Bootstrap 4 typography in device-independent pixels, plus ActivityWatch's
/// Varela Round heading/nav face. Rune's stock 13px control tokens are tuned
/// for dense native tools; upstream aw-webui uses a 16px document root.
pub mod awtype {
    use rune::tok::{Family, TextStyle};

    const HEADINGS: Family = Family::Named("Varela Round, -apple-system, sans-serif");

    pub const BODY: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0);
    /// Bootstrap form/control labels are body-sized unless a view explicitly
    /// applies Bootstrap's `small` class.
    pub const FORM_LABEL: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0);
    /// Compact labels used by chart axes, table captions and dense metadata.
    pub const LABEL: TextStyle = TextStyle::new(14.0, 400.0).lh(21.0);
    /// Bootstrap `.small`: 80% of the 16px root.
    pub const SMALL: TextStyle = TextStyle::new(12.8, 400.0).lh(19.2);
    /// The footer's 0.9em text, its nested 0.9em links, and its 0.8em host line.
    pub const FOOTER: TextStyle = TextStyle::new(14.4, 400.0).lh(21.6);
    pub const FOOTER_LINK: TextStyle = TextStyle::new(13.0, 400.0).lh(19.5);
    pub const FOOTER_META: TextStyle = TextStyle::new(11.5, 400.0).lh(17.3);
    pub const FOOTER_META_BOLD: TextStyle = TextStyle::new(11.5, 700.0).lh(17.3);
    pub const SECTION: TextStyle = TextStyle::new(16.0, 500.0).lh(24.0);
    pub const TITLE: TextStyle = TextStyle::new(20.0, 500.0).lh(24.0).family(HEADINGS);
    /// Monospace form text (the query editor) is body-sized; Bootstrap
    /// code/pre text is 87.5%; bucket identifiers marked `small` are 80%.
    pub const MONO: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0).mono();
    pub const CODE: TextStyle = TextStyle::new(14.0, 400.0).lh(21.0).mono();
    pub const MONO_SMALL: TextStyle = TextStyle::new(12.8, 400.0).lh(19.2).mono();
    pub const MONO_CAPTION: TextStyle = MONO_SMALL;
    pub const NAV: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0).family(HEADINGS);
    pub const BRAND: TextStyle = TextStyle::new(20.0, 400.0).lh(30.0).family(HEADINGS);
    pub const H1: TextStyle = TextStyle::new(40.0, 500.0).lh(48.0).family(HEADINGS);
    pub const H2: TextStyle = TextStyle::new(32.0, 500.0).lh(38.4).family(HEADINGS);
    pub const H3: TextStyle = TextStyle::new(28.0, 500.0).lh(33.6).family(HEADINGS);
    pub const H4: TextStyle = TextStyle::new(24.0, 500.0).lh(28.8).family(HEADINGS);
    pub const H5: TextStyle = TextStyle::new(20.0, 500.0).lh(24.0).family(HEADINGS);
}
