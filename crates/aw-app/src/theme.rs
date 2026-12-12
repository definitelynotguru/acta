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

/// Build the shared rune-kit control theme with ActivityWatch's app-local root
/// text-scale applied. Rune scales its control metrics as well as text, which is
/// the closest native analogue of Bootstrap's rem-derived control dimensions.
pub(crate) fn control_kit_for_scale(scale: f32) -> rune_kit::Kit {
    rune_kit::Kit::neutral(false).with_text_scale(scale)
}

pub(crate) fn control_kit() -> rune_kit::Kit {
    control_kit_for_scale(awtype::root_text_scale())
}

/// Bootstrap 4 typography in device-independent pixels, plus ActivityWatch's
/// Varela Round heading/nav face. Rune's stock 13px control tokens are tuned
/// for dense native tools; upstream aw-webui uses a 16px document root.
pub mod awtype {
    use std::sync::atomic::{AtomicU32, Ordering};

    use rune::tok::{Family, TextStyle};

    const HEADINGS: Family = Family::Named("Varela Round, -apple-system, sans-serif");
    pub const HEADING_FAMILY: Family = HEADINGS;

    static ROOT_TEXT_SCALE: AtomicU32 = AtomicU32::new(1.0f32.to_bits());

    /// Set the app-local analogue of upstream's `documentElement.style.fontSize`
    /// percentage. Unlike page zoom, this scales text metrics directly; Acta's
    /// explicit fixed layout dimensions keep their reference-pixel sizes, while
    /// shared rune-kit controls additionally scale their own rem-like metrics
    /// through [`crate::theme::control_kit`].
    pub fn set_root_text_scale(scale: f32) {
        ROOT_TEXT_SCALE.store(sanitize_scale(scale).to_bits(), Ordering::Relaxed);
    }

    pub fn root_text_scale() -> f32 {
        f32::from_bits(ROOT_TEXT_SCALE.load(Ordering::Relaxed))
    }

    fn sanitize_scale(scale: f32) -> f32 {
        if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        }
    }

    fn scaled_for(mut style: TextStyle, scale: f32) -> TextStyle {
        if scale != 1.0 {
            style.size *= scale;
            if style.line_height > 0.0 {
                style.line_height *= scale;
            }
            style.tracking *= scale;
        }
        style
    }

    fn scaled(style: TextStyle) -> TextStyle {
        scaled_for(style, root_text_scale())
    }

    const BODY: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0);
    /// Bootstrap form/control labels are body-sized unless a view explicitly
    /// applies Bootstrap's `small` class.
    const FORM_LABEL: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0);
    /// Compact labels used by chart axes, table captions and dense metadata.
    const LABEL: TextStyle = TextStyle::new(14.0, 400.0).lh(21.0);
    /// Bootstrap `.small`: 80% of the 16px root.
    const SMALL: TextStyle = TextStyle::new(12.8, 400.0).lh(19.2);
    /// The footer's 0.9em text, its nested 0.9em links, and its 0.8em host line.
    const FOOTER: TextStyle = TextStyle::new(14.4, 400.0).lh(21.6);
    const FOOTER_LINK: TextStyle = TextStyle::new(13.0, 400.0).lh(19.5);
    const FOOTER_META: TextStyle = TextStyle::new(11.5, 400.0).lh(17.3);
    const FOOTER_META_BOLD: TextStyle = TextStyle::new(11.5, 700.0).lh(17.3);
    const SECTION: TextStyle = TextStyle::new(16.0, 500.0).lh(24.0);
    const TITLE: TextStyle = TextStyle::new(20.0, 500.0).lh(24.0).family(HEADINGS);
    /// Monospace form text (the query editor) is body-sized; Bootstrap
    /// code/pre text is 87.5%; bucket identifiers marked `small` are 80%.
    const MONO: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0).mono();
    const CODE: TextStyle = TextStyle::new(14.0, 400.0).lh(21.0).mono();
    const MONO_SMALL: TextStyle = TextStyle::new(12.8, 400.0).lh(19.2).mono();
    const MONO_CAPTION: TextStyle = MONO_SMALL;
    const NAV: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0).family(HEADINGS);
    const BRAND: TextStyle = TextStyle::new(20.0, 400.0).lh(30.0).family(HEADINGS);
    const H1: TextStyle = TextStyle::new(40.0, 500.0).lh(48.0).family(HEADINGS);
    const H2: TextStyle = TextStyle::new(32.0, 500.0).lh(38.4).family(HEADINGS);
    const H3: TextStyle = TextStyle::new(28.0, 500.0).lh(33.6).family(HEADINGS);
    const H4: TextStyle = TextStyle::new(24.0, 500.0).lh(28.8).family(HEADINGS);
    const H5: TextStyle = TextStyle::new(20.0, 500.0).lh(24.0).family(HEADINGS);

    pub fn body() -> TextStyle {
        scaled(BODY)
    }
    pub fn form_label() -> TextStyle {
        scaled(FORM_LABEL)
    }
    pub fn label() -> TextStyle {
        scaled(LABEL)
    }
    pub fn small() -> TextStyle {
        scaled(SMALL)
    }
    pub fn footer() -> TextStyle {
        scaled(FOOTER)
    }
    pub fn footer_link() -> TextStyle {
        scaled(FOOTER_LINK)
    }
    pub fn footer_meta() -> TextStyle {
        scaled(FOOTER_META)
    }
    pub fn footer_meta_bold() -> TextStyle {
        scaled(FOOTER_META_BOLD)
    }
    pub fn section() -> TextStyle {
        scaled(SECTION)
    }
    pub fn title() -> TextStyle {
        scaled(TITLE)
    }
    pub fn mono() -> TextStyle {
        scaled(MONO)
    }
    pub fn code() -> TextStyle {
        scaled(CODE)
    }
    pub fn mono_small() -> TextStyle {
        scaled(MONO_SMALL)
    }
    pub fn mono_caption() -> TextStyle {
        scaled(MONO_CAPTION)
    }
    pub fn nav() -> TextStyle {
        scaled(NAV)
    }
    pub fn brand() -> TextStyle {
        scaled(BRAND)
    }
    pub fn h1() -> TextStyle {
        scaled(H1)
    }
    pub fn h2() -> TextStyle {
        scaled(H2)
    }
    pub fn h3() -> TextStyle {
        scaled(H3)
    }
    pub fn h4() -> TextStyle {
        scaled(H4)
    }
    pub fn h5() -> TextStyle {
        scaled(H5)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn root_text_scaling_scales_font_metrics_without_scaling_layout() {
            let scaled = scaled_for(BODY, 1.5);
            assert_eq!(scaled.size, 24.0);
            assert_eq!(scaled.line_height, 36.0);
            assert_eq!(scaled.weight, BODY.weight);

            let reduced = scaled_for(LABEL, 0.8);
            assert!((reduced.size - 11.2).abs() < 0.0001);
            assert!((reduced.line_height - 16.8).abs() < 0.0001);
        }

        #[test]
        fn root_text_scale_rejects_invalid_values() {
            assert_eq!(sanitize_scale(1.25), 1.25);
            assert_eq!(sanitize_scale(f32::NAN), 1.0);
            assert_eq!(sanitize_scale(0.0), 1.0);
        }
    }
}

#[cfg(test)]
mod control_kit_tests {
    #[test]
    fn control_kit_scales_rune_kit_text_and_metrics() {
        let base = super::control_kit_for_scale(1.0);
        let scaled = super::control_kit_for_scale(1.5);

        assert_eq!(scaled.text_scale(), 1.5);
        assert!(scaled.ty.ui.size > base.ty.ui.size);
    }
}
