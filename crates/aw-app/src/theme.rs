use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Anim, Color, CubicBezier, Curve, Easing, Shadow};

pub fn rgb(r: u8, g: u8, b: u8) -> Color {
    // Rune colors are linear-light internally; CSS hex colors are sRGB-encoded.
    // Decode here so authored sRGB tokens render at their specified intensity.
    Color {
        r: rune::color::srgb_decode(r as f32 / 255.0),
        g: rune::color::srgb_decode(g as f32 / 255.0),
        b: rune::color::srgb_decode(b as f32 / 255.0),
        a: 1.0,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AwTheme {
    pub dark: bool,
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
    /// Ledger role tokens. `quiet` is tertiary ink, `recess` is pressed and
    /// recessed surface, `on_selection` is ink over petrol selection.
    pub quiet: Color,
    pub recess: Color,
    pub rule_strong: Color,
    pub on_selection: Color,
    pub stipple: Color,
    pub pos: Color,
    pub neg: Color,
    pub chart: [Color; 5],
    pub scrim: Color,
    pub shadow: Color,
    pub toast_bg: Color,
    pub toast_ink: Color,
}

impl AwTheme {
    fn light() -> Self {
        let rule = rgb(27, 26, 22).alpha(0.16);
        let rule_soft = rgb(27, 26, 22).alpha(0.085);
        let petrol = rgb(13, 86, 96);
        Self {
            dark: false,
            text: rgb(27, 26, 22),
            text_muted: rgb(79, 74, 63),
            background: rgb(242, 237, 225),
            surface: rgb(248, 244, 234),
            surface_muted: rgb(237, 231, 218),
            border: rule,
            border_light: rule_soft,
            primary: petrol,
            primary_soft: petrol.alpha(0.10),
            success: rgb(29, 94, 67),
            danger: rgb(140, 59, 40),
            warning: rgb(122, 84, 16),
            info: petrol.alpha(0.10),
            category_green: rgb(46, 117, 86),
            category_cyan: rgb(42, 106, 148),
            uncategorized: rgb(111, 104, 90),
            nav_active_bg: petrol,
            nav_text: rgb(79, 74, 63),
            nav_hover: rgb(226, 218, 201),
            brand_text: rgb(27, 26, 22),
            footer_text: rgb(79, 74, 63),
            footer_muted: rgb(108, 101, 87),
            footer_heart: rgb(140, 59, 40),
            active_highlight: petrol,
            quiet: rgb(108, 101, 87),
            recess: rgb(226, 218, 201),
            rule_strong: rgb(27, 26, 22).alpha(0.32),
            on_selection: rgb(248, 244, 234),
            stipple: rgb(95, 89, 76),
            pos: rgb(29, 94, 67),
            neg: rgb(140, 59, 40),
            chart: [
                rgb(46, 117, 86),
                rgb(111, 104, 90),
                rgb(42, 106, 148),
                rgb(92, 112, 24),
                rgb(167, 78, 56),
            ],
            scrim: rgb(27, 26, 22).alpha(0.30),
            shadow: rgb(27, 26, 22).alpha(0.16),
            toast_bg: rgb(27, 26, 22),
            toast_ink: rgb(248, 244, 234),
        }
    }

    fn dark() -> Self {
        let rule = rgb(237, 230, 215).alpha(0.14);
        let rule_soft = rgb(237, 230, 215).alpha(0.075);
        let petrol = rgb(124, 194, 200);
        Self {
            dark: true,
            text: rgb(237, 230, 215),
            text_muted: rgb(181, 173, 156),
            background: rgb(17, 20, 19),
            surface: rgb(22, 27, 24),
            surface_muted: rgb(28, 34, 31),
            border: rule,
            border_light: rule_soft,
            primary: petrol,
            primary_soft: petrol.alpha(0.12),
            success: rgb(138, 208, 180),
            danger: rgb(229, 160, 140),
            warning: rgb(232, 194, 122),
            info: petrol.alpha(0.12),
            category_green: rgb(95, 191, 142),
            category_cyan: rgb(111, 174, 219),
            uncategorized: rgb(154, 148, 132),
            nav_active_bg: petrol,
            nav_text: rgb(181, 173, 156),
            nav_hover: rgb(37, 45, 41),
            brand_text: rgb(237, 230, 215),
            footer_text: rgb(181, 173, 156),
            footer_muted: rgb(147, 139, 122),
            footer_heart: rgb(229, 160, 140),
            active_highlight: petrol,
            quiet: rgb(147, 139, 122),
            recess: rgb(37, 45, 41),
            rule_strong: rgb(237, 230, 215).alpha(0.30),
            on_selection: rgb(14, 30, 31),
            stipple: rgb(175, 167, 148),
            pos: rgb(138, 208, 180),
            neg: rgb(229, 160, 140),
            chart: [
                rgb(95, 191, 142),
                rgb(154, 148, 132),
                rgb(111, 174, 219),
                rgb(167, 194, 90),
                rgb(217, 134, 112),
            ],
            scrim: Color::BLACK.alpha(0.55),
            shadow: Color::BLACK.alpha(0.55),
            toast_bg: rgb(237, 230, 215),
            toast_ink: rgb(22, 27, 24),
        }
    }

    /// Stable categorical slot color independent of current rank.
    pub fn category_slot(&self, slot: usize) -> Color {
        self.chart[slot % self.chart.len()]
    }

    pub fn on_category(&self) -> Color {
        if self.dark {
            rgb(13, 20, 18)
        } else {
            rgb(251, 247, 238)
        }
    }
}

fn approx_color(color: Color, expected: Color) -> bool {
    (color.r - expected.r).abs() < 0.0005
        && (color.g - expected.g).abs() < 0.0005
        && (color.b - expected.b).abs() < 0.0005
        && (color.a - expected.a).abs() < 0.0005
}

/// Upstream install-default category colors stored in settings are bright web
/// pastels. Analytics and Timeline render those known defaults in the active
/// Ledger chart palette so charts sit on the paper/dark surfaces; any custom
/// user-assigned category color passes through untouched.
pub fn ledger_category_fill(color: Color, t: &AwTheme) -> Color {
    if approx_color(color, rgb(74, 222, 128)) {
        return t.category_green;
    }
    if approx_color(color, rgb(103, 232, 249)) {
        return t.category_cyan;
    }
    if approx_color(color, rgb(248, 113, 113)) {
        return t.chart[4];
    }
    if approx_color(color, rgb(251, 146, 60)) {
        return if t.dark {
            rgb(214, 153, 95)
        } else {
            rgb(158, 104, 54)
        };
    }
    if approx_color(color, rgb(250, 204, 21)) {
        return if t.dark {
            rgb(214, 185, 104)
        } else {
            rgb(146, 116, 31)
        };
    }
    if approx_color(color, rgb(163, 230, 53)) {
        return t.chart[3];
    }
    if approx_color(color, rgb(204, 204, 204)) {
        return t.uncategorized;
    }
    color
}

/// Pick near-black or warm-white ink for text drawn over an arbitrary stored
/// category fill. Rune colour channels are linear-light, matching WCAG luminance.
pub fn ink_on(fill: Color) -> Color {
    let luminance =
        |c: Color| 0.2126 * c.r.max(0.0) + 0.7152 * c.g.max(0.0) + 0.0722 * c.b.max(0.0);
    let contrast = |a: Color, b: Color| {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    };
    let dark_ink = rgb(17, 20, 19);
    let light_ink = rgb(248, 244, 234);
    if contrast(dark_ink, fill) >= contrast(light_ink, fill) {
        dark_ink
    } else {
        light_ink
    }
}

pub fn theme(dark: bool) -> AwTheme {
    if dark {
        AwTheme::dark()
    } else {
        AwTheme::light()
    }
}

/// Ledger-styled tooltip look for Rune's native `.help` tooltips.
pub(crate) fn help_look(t: AwTheme) -> rune::HelpLook {
    rune::HelpLook::system(t.dark)
        .fill(t.surface)
        .ink(t.text)
        .ring(1.0, t.rule_strong)
        .radius(4.0)
        .padding(8.0, 5.0)
        .font(crate::theme::awtype::small())
        .max_width(Some(300.0))
        .gap(6.0)
        .fade(0.08, 0.06, 0.98)
}

static ACTIVE_DARK: AtomicBool = AtomicBool::new(false);
static ACTIVE_REDUCED_MOTION: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_active_dark(dark: bool) {
    ACTIVE_DARK.store(dark, Ordering::Relaxed);
}

pub(crate) fn active_dark() -> bool {
    ACTIVE_DARK.load(Ordering::Relaxed)
}

pub(crate) fn set_active_reduced_motion(reduced: bool) {
    ACTIVE_REDUCED_MOTION.store(reduced, Ordering::Relaxed);
}

pub(crate) fn active_reduced_motion() -> bool {
    ACTIVE_REDUCED_MOTION.load(Ordering::Relaxed)
}

pub(crate) fn ease_out() -> Easing {
    Easing::CubicBezier(CubicBezier::new(0.23, 1.0, 0.32, 1.0))
}

pub(crate) fn tween(duration: f32) -> Anim {
    Anim::new(Curve::tween(duration, ease_out()))
}

/// Build the shared rune-kit control theme from the resolved Ledger palette so
/// menus, selects, date fields and spinners follow light and dark together.
pub(crate) fn control_kit_for_theme(t: AwTheme, scale: f32) -> rune_kit::Kit {
    control_kit_for_theme_motion(t, scale, active_reduced_motion())
}

fn control_kit_for_theme_motion(t: AwTheme, scale: f32, reduced_motion: bool) -> rune_kit::Kit {
    let mut k = rune_kit::Kit::neutral(t.dark);
    let state = |accent: Color, bg: Color| rune_kit::StateColors {
        bg,
        fg: accent,
        border: accent.alpha(0.35),
        icon: accent,
    };
    k.dark = t.dark;
    k.c = rune_kit::Palette {
        page: t.background,
        bg_base: t.surface,
        bg_deep: t.background,
        layer_01: t.surface_muted,
        layer_02: t.surface_muted,
        layer_03: t.recess,
        layer_04: t.primary,
        bg_inverse: t.text,
        bg_contrast: t.primary,
        bg_button_neutral: t.surface,
        bg_icon_button_contrast: t.primary,
        bg_accent: t.primary,
        submit_highlight: Color::WHITE.alpha(0.14),
        submit_hover: Color::WHITE.alpha(0.08),
        submit_fg: t.on_selection,
        submit_icon: t.on_selection,
        text_base: t.text,
        text_muted: t.text_muted,
        text_faint: t.quiet,
        text_inverse: t.surface,
        text_contrast: t.on_selection,
        text_accent: t.primary,
        icon_base: t.text,
        icon_muted: t.text_muted,
        icon_faint: t.quiet,
        icon_inverse: t.surface,
        icon_contrast: t.on_selection,
        icon_accent: t.primary,
        border_muted: t.border_light,
        border_base: t.border,
        border_strong: t.rule_strong,
        border_focus: t.primary,
        hover: t.surface_muted,
        pressed: t.recess,
        contrast_hover: Color::WHITE.alpha(0.10),
        contrast_pressed: Color::WHITE.alpha(0.18),
        scrim: t.scrim,
        depth_top: Color::WHITE.alpha(0.10),
        depth_bottom: Color::TRANSPARENT,
        white: Color::WHITE,
        black: Color::BLACK,
        knob: t.surface,
        knob_on: t.on_selection,
        success: state(t.success, t.success.alpha(0.12)),
        warning: state(t.warning, t.warning.alpha(0.12)),
        danger: state(t.danger, t.danger.alpha(0.12)),
        info: state(t.primary, t.primary.alpha(0.10)),
        surface_base: t.surface_muted,
        surface_weak: t.surface_muted,
        surface_hover: t.surface_muted,
        surface_raised: t.surface,
        surface_raised_base: t.surface,
        surface_raised_hover: t.surface_muted,
        surface_float: t.surface,
        surface_disabled: t.surface_muted,
        border_weak: t.border_light,
        border_hover: t.rule_strong,
        border_active: t.primary,
        border_disabled: t.border_light,
        text_strong: t.text,
        text_weak: t.text_muted,
        text_invert_strong: t.surface,
        icon_weaker: t.quiet,
        std_border: t.border,
        std_icon: t.text_muted,
        std_icon_invert: t.surface,
        std_icon_strong: t.text,
        std_text: t.text,
    };
    let mut elevation = rune_kit::Elevation::default();
    let drop = |y: f32, blur: f32| Shadow {
        y,
        blur,
        spread: 0.0,
        color: t.shadow,
        ..Shadow::default()
    };
    elevation.raised = vec![drop(1.0, 2.0)];
    elevation.floating = vec![drop(8.0, 24.0)];
    elevation.overlay = vec![drop(8.0, 24.0)];
    elevation.button_neutral = Vec::new();
    elevation.button_contrast = Vec::new();
    elevation.elements = Vec::new();
    elevation = elevation.with_input(vec![Shadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 1.0,
        color: t.border,
        inset: false,
    }]);
    elevation.switch_off = Vec::new();
    elevation.switch_on = Vec::new();
    elevation.md = vec![drop(4.0, 12.0)];
    elevation.knob = Vec::new();
    k.elevation = elevation;
    k.radius = rune_kit::Radius {
        xs: 2.0,
        sm: 2.0,
        md: 2.0,
        lg: 4.0,
        xl: 4.0,
    };
    let ui = rune::tok::TextStyle::new(14.0, 400.0).lh(20.0);
    k.ty = rune_kit::Type {
        ui,
        ui_medium: rune::tok::TextStyle {
            weight: 500.0,
            ..ui
        },
        ui_compact: ui.lh(18.0),
        small: rune::tok::TextStyle::new(12.0, 400.0).lh(16.0),
        small_medium: rune::tok::TextStyle::new(12.0, 500.0).lh(16.0),
        body: ui,
        body_medium: rune::tok::TextStyle {
            weight: 500.0,
            ..ui
        },
        text_small: rune::tok::TextStyle::new(13.0, 400.0).lh(18.0),
        text_small_medium: rune::tok::TextStyle::new(13.0, 500.0).lh(18.0),
        text_xsmall: rune::tok::TextStyle::new(12.0, 400.0).lh(16.0),
        text_xsmall_medium: rune::tok::TextStyle::new(12.0, 500.0).lh(16.0),
        mono: rune::tok::TextStyle::new(13.0, 400.0).mono().lh(18.0),
    };
    k.motion = if reduced_motion {
        rune_kit::Motion {
            control: rune::Spring::NONE,
            overlay: rune::Spring::NONE,
            disclosure: rune::Spring::NONE,
            hover: Some((Anim::INSTANT, Anim::INSTANT)),
            press: Some((Anim::INSTANT, Anim::INSTANT)),
        }
    } else {
        rune_kit::Motion {
            control: rune::Spring::new(0.16, 0.0),
            overlay: rune::Spring::new(0.14, 0.0),
            disclosure: rune::Spring::new(0.16, 0.0),
            hover: Some((tween(0.10), tween(0.16))),
            press: Some((tween(0.10), tween(0.16))),
        }
    };
    k.with_text_scale(scale)
}

pub(crate) fn control_kit_for_scale(scale: f32) -> rune_kit::Kit {
    control_kit_for_theme(theme(active_dark()), scale)
}

pub(crate) fn control_kit() -> rune_kit::Kit {
    control_kit_for_scale(awtype::root_text_scale())
}

/// Ledger typography: Newsreader Medium for titles and prominent durations, IBM
/// Plex Sans for sections, controls, rows and metadata. Sizes are logical
/// pixels and scale through the app-local text-size preference.
pub mod awtype {
    use std::sync::atomic::{AtomicU32, Ordering};

    use rune::tok::{Family, TextStyle};

    const SERIF: Family =
        Family::Named("Newsreader 16pt 16pt, Newsreader, Georgia, Times New Roman, serif");
    const SANS: Family = Family::Named(
        "IBM Plex Sans, -apple-system, BlinkMacSystemFont, Segoe UI, Roboto, Helvetica Neue, Ubuntu, Noto Sans, sans-serif",
    );
    pub const HEADING_FAMILY: Family = SERIF;
    pub const SECTION_FAMILY: Family = SANS;

    static ROOT_TEXT_SCALE: AtomicU32 = AtomicU32::new(1.0f32.to_bits());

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

    const BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0).family(SANS);
    const FORM_LABEL: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0).family(SANS);
    const LABEL: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0).family(SANS);
    const SMALL: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0).family(SANS);
    const MICRO: TextStyle = TextStyle::new(11.0, 400.0).lh(15.0).family(SANS);
    const FOOTER: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0).family(SANS);
    const FOOTER_LINK: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0).family(SANS);
    const FOOTER_META: TextStyle = TextStyle::new(11.5, 400.0).lh(16.0).family(SANS);
    const FOOTER_META_BOLD: TextStyle = TextStyle::new(11.5, 600.0).lh(16.0).family(SANS);
    const SECTION: TextStyle = TextStyle::new(16.0, 600.0).lh(22.0).family(SANS);
    const CONTROL: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0).family(SANS);
    const STRONG: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0).family(SANS);
    const TAB: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0).family(SANS);
    const TITLE: TextStyle = TextStyle::new(24.0, 500.0).lh(30.0).family(SERIF);
    const SUBTITLE: TextStyle = TextStyle::new(15.0, 400.0).lh(20.0).family(SERIF).italic();
    const DISPLAY: TextStyle = TextStyle::new(28.0, 500.0).lh(34.0).family(SERIF);
    const FIGURE: TextStyle = TextStyle::new(24.0, 500.0).lh(30.0).family(SERIF);
    const FIGURE_SMALL: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0).family(SERIF);
    const MONO: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0).mono();
    const CODE: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0).mono();
    const MONO_SMALL: TextStyle = TextStyle::new(11.5, 400.0).lh(16.0).mono();
    const MONO_CAPTION: TextStyle = MONO_SMALL;
    const NAV: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0).family(SANS);
    const BRAND: TextStyle = TextStyle::new(25.0, 500.0).lh(28.0).family(SERIF);
    const H1: TextStyle = TextStyle::new(32.0, 500.0).lh(38.0).family(SERIF);
    const H2: TextStyle = TextStyle::new(28.0, 500.0).lh(34.0).family(SERIF);
    const H3: TextStyle = TextStyle::new(28.0, 500.0).lh(34.0).family(SERIF);
    const H4: TextStyle = TextStyle::new(20.0, 500.0).lh(26.0).family(SERIF);
    const H5: TextStyle = TextStyle::new(16.0, 600.0).lh(22.0).family(SANS);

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
    pub fn micro() -> TextStyle {
        scaled(MICRO)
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
    pub fn control() -> TextStyle {
        scaled(CONTROL)
    }
    pub fn strong() -> TextStyle {
        scaled(STRONG)
    }
    pub fn tab() -> TextStyle {
        scaled(TAB)
    }
    pub fn title() -> TextStyle {
        scaled(TITLE)
    }
    pub fn subtitle() -> TextStyle {
        scaled(SUBTITLE)
    }
    pub fn display() -> TextStyle {
        scaled(DISPLAY)
    }
    pub fn figure() -> TextStyle {
        scaled(FIGURE)
    }
    pub fn figure_small() -> TextStyle {
        scaled(FIGURE_SMALL)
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
            assert_eq!(scaled.size, 21.0);
            assert_eq!(scaled.line_height, 30.0);
            assert_eq!(scaled.weight, BODY.weight);

            let reduced = scaled_for(LABEL, 0.8);
            assert!((reduced.size - 9.6).abs() < 0.0001);
            assert!((reduced.line_height - 12.8).abs() < 0.0001);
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
mod ledger_tests {
    use super::*;

    fn relative_luminance(c: Color) -> f32 {
        // Rune colour channels are already linear-light.
        0.2126 * c.r.max(0.0) + 0.7152 * c.g.max(0.0) + 0.0722 * c.b.max(0.0)
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (la, lb) = (relative_luminance(a), relative_luminance(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    fn composite(fg: Color, bg: Color) -> Color {
        let mix = |f: f32, b: f32| f * fg.a + b * (1.0 - fg.a);
        Color {
            r: mix(fg.r, bg.r),
            g: mix(fg.g, bg.g),
            b: mix(fg.b, bg.b),
            a: 1.0,
        }
    }

    #[test]
    fn text_and_meaningful_marks_meet_contrast_in_both_themes() {
        for dark in [false, true] {
            let t = theme(dark);
            for bg in [t.background, t.surface, t.surface_muted] {
                assert!(contrast(t.text, bg) >= 4.5, "text on {bg:?}");
                assert!(
                    contrast(t.text_muted, bg) >= 4.5,
                    "secondary text on {bg:?}"
                );
                assert!(contrast(t.quiet, bg) >= 4.5, "quiet text on {bg:?}");
                assert!(contrast(t.primary, bg) >= 4.5, "petrol on {bg:?}");
                assert!(contrast(t.success, bg) >= 4.5, "success on {bg:?}");
                assert!(contrast(t.danger, bg) >= 4.5, "error on {bg:?}");
                assert!(contrast(t.warning, bg) >= 4.5, "warning on {bg:?}");
            }
            for slot in t.chart {
                assert!(contrast(slot, t.surface) >= 3.0, "chart slot on surface");
                assert!(contrast(slot, t.background) >= 3.0, "chart slot on window");
                assert!(
                    contrast(t.on_category(), slot) >= 4.5,
                    "label on category fill"
                );
            }
            assert!(contrast(t.stipple, t.surface) >= 3.0);
            assert!(contrast(t.on_selection, t.primary) >= 4.5);
            assert!(contrast(t.primary, t.surface) >= 3.0, "focus ring edge");
            let rule_on_surface = composite(t.border, t.surface);
            // On dark paper the approved 14% warm ink rule necessarily carries
            // more contrast than the 16% ink rule on light paper; both stay
            // below the 3:1 floor reserved for meaningful marks and focus.
            let rule_limit = if t.dark { 3.0 } else { 1.6 };
            assert!(
                contrast(rule_on_surface, t.surface) < rule_limit,
                "decorative rule stays restrained"
            );
        }
    }

    #[test]
    fn palette_matches_approved_ledger_roles() {
        let light = theme(false);
        let dark = theme(true);
        let close = |a: Color, b: Color| {
            (a.r - b.r).abs() < 1e-4 && (a.g - b.g).abs() < 1e-4 && (a.b - b.b).abs() < 1e-4
        };
        assert!(close(light.surface, rgb(248, 244, 234)));
        assert!(close(light.background, rgb(242, 237, 225)));
        assert!(close(light.text, rgb(27, 26, 22)));
        assert!(close(light.primary, rgb(13, 86, 96)));
        assert!(close(light.stipple, rgb(95, 89, 76)));
        assert!(close(dark.surface, rgb(22, 27, 24)));
        assert!(close(dark.background, rgb(17, 20, 19)));
        assert!(close(dark.text, rgb(237, 230, 215)));
        assert!(close(dark.primary, rgb(124, 194, 200)));
        assert!(close(dark.stipple, rgb(175, 167, 148)));
        assert_eq!(light.chart.len(), 5);
        assert_ne!(light.category_slot(1), dark.category_slot(1));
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

    #[test]
    fn control_kit_follows_ledger_dark_palette() {
        let light = super::control_kit_for_theme(super::theme(false), 1.0);
        let dark = super::control_kit_for_theme(super::theme(true), 1.0);
        assert!(!light.dark);
        assert!(dark.dark);
        assert_eq!(dark.c.text_base.r, super::theme(true).text.r);
        assert_eq!(dark.c.bg_base.g, super::theme(true).surface.g);
        assert_eq!(dark.c.border_focus.b, super::theme(true).primary.b);
        assert_eq!(dark.c.border_focus.r, super::theme(true).primary.r);
        assert_eq!(dark.c.border_focus.g, super::theme(true).primary.g);
        assert_eq!(dark.c.border_focus.a, super::theme(true).primary.a);
        assert_eq!(dark.c.text_accent.r, super::theme(true).primary.r);
        assert_eq!(dark.c.text_accent.g, super::theme(true).primary.g);
        assert_eq!(dark.c.text_accent.b, super::theme(true).primary.b);
        assert_eq!(dark.c.bg_accent.r, super::theme(true).primary.r);
        assert_eq!(dark.c.bg_accent.g, super::theme(true).primary.g);
        assert_eq!(dark.c.bg_accent.b, super::theme(true).primary.b);
        assert_eq!(dark.radius.md, 2.0);
        assert_eq!(light.radius.lg, 4.0);
    }

    #[test]
    fn reduced_motion_zeroes_kit_motion() {
        let reduced = super::control_kit_for_theme_motion(super::theme(false), 1.0, true);
        assert_eq!(reduced.motion.control, rune::Spring::NONE);
        assert_eq!(reduced.motion.overlay, rune::Spring::NONE);
        assert_eq!(reduced.motion.disclosure, rune::Spring::NONE);
        assert_eq!(
            reduced.motion.hover,
            Some((rune::Anim::INSTANT, rune::Anim::INSTANT))
        );
        assert_eq!(
            reduced.motion.press,
            Some((rune::Anim::INSTANT, rune::Anim::INSTANT))
        );
        let normal = super::control_kit_for_theme_motion(super::theme(false), 1.0, false);
        assert_ne!(normal.motion.control, rune::Spring::NONE);
    }

    #[test]
    fn ledger_category_fill_maps_stock_defaults_and_keeps_custom_colors() {
        let light = super::theme(false);
        let dark = super::theme(true);
        assert_eq!(
            super::ledger_category_fill(super::rgb(74, 222, 128), &light),
            light.category_green
        );
        assert_eq!(
            super::ledger_category_fill(super::rgb(103, 232, 249), &dark),
            dark.category_cyan
        );
        assert_eq!(
            super::ledger_category_fill(super::rgb(248, 113, 113), &light),
            light.chart[4]
        );
        assert_eq!(
            super::ledger_category_fill(super::rgb(17, 34, 51), &light),
            super::rgb(17, 34, 51)
        );
    }
}
