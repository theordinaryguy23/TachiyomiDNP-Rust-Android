use crate::model::{AppTheme, ThemeMode};
use eframe::egui::{self, Color32, CornerRadius, Painter, Pos2, Rect, Stroke, Vec2};

/// Exact Material 3 palette tokens derived from TachiyomiDNP vanilla resources
/// (`res/values/colors.xml`, `res/values-night/colors.xml`, `res/values*/color_lavender.xml`).
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub background: Color32,
    pub surface: Color32,
    pub card_container: Color32,
    pub surface_variant: Color32,
    pub primary: Color32,
    pub on_primary: Color32,
    pub secondary: Color32,
    pub on_secondary: Color32,
    pub secondary_container: Color32,
    pub on_background: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub divider: Color32,
    pub error: Color32,
    pub unread_badge: Color32,
    pub unread_badge_text: Color32,
    pub download_badge: Color32,
    pub read_green: Color32,
    pub nav_bar_bg: Color32,
    pub nav_pill: Color32,
    pub reader_bg: Color32,
}

impl Palette {
    pub fn from(theme: AppTheme, mode: ThemeMode) -> Self {
        let is_dark = !matches!(mode, ThemeMode::Light);
        let amoled = matches!(mode, ThemeMode::Amoled);

        let mut p = if is_dark {
            Self::dark_palette(theme)
        } else {
            Self::light_palette(theme)
        };

        if amoled {
            p.background = Color32::BLACK;
            p.surface = Color32::BLACK;
            p.nav_bar_bg = Color32::from_rgb(8, 8, 10);
            p.card_container = Color32::from_rgb(16, 16, 20);
            p.surface_variant = Color32::from_rgb(26, 26, 32);
            p.reader_bg = Color32::BLACK;
        }
        p
    }

    fn dark_palette(theme: AppTheme) -> Self {
        let base_err = Color32::from_rgb(0xCC, 0x44, 0x44);
        let base_green = Color32::from_rgb(0x1A, 0x9C, 0x48);
        let white = Color32::WHITE;
        let muted = Color32::from_rgba_unmultiplied(255, 255, 255, 118);
        let secondary_txt = Color32::from_rgba_unmultiplied(255, 255, 255, 178);
        let divider = Color32::from_rgba_unmultiplied(255, 255, 255, 24);

        let (bg, card, primary, on_primary, secondary, on_secondary) = match theme {
            AppTheme::Default => (
                rgb(0x1C1C1D),
                rgb(0x28282E),
                rgb(0x78BCFF),
                rgb(0x071D39),
                rgb(0x3399FF),
                white,
            ),
            AppTheme::MidnightDusk => (
                rgb(0x16151D),
                rgb(0x272026),
                rgb(0xE570A0),
                rgb(0x370318),
                rgb(0xF02475),
                white,
            ),
            AppTheme::Tako => (
                rgb(0x21212E),
                rgb(0x342F40),
                rgb(0xFCCD9F),
                rgb(0x3C2004),
                rgb(0xF3B375),
                rgb(0x242431),
            ),
            AppTheme::SapphireDusk => (
                rgb(0x14191B),
                rgb(0x1D2528),
                rgb(0x80B8D1),
                rgb(0x02212C),
                rgb(0x589AB8),
                white,
            ),
            AppTheme::FlatLime => (
                rgb(0x202125),
                rgb(0x1A261E),
                rgb(0x7CF7A5),
                rgb(0x043314),
                rgb(0x4AF88A),
                rgb(0x043314),
            ),
            AppTheme::Strawberries => (
                rgb(0x1A1716),
                rgb(0x2B2320),
                rgb(0xE14E4E),
                rgb(0x330303),
                rgb(0xCC4444),
                white,
            ),
            AppTheme::Lavender => (
                rgb(0x111129),
                rgb(0x201042),
                rgb(0xA177FF),
                rgb(0x111129),
                rgb(0xC3A8FD),
                rgb(0x111129),
            ),
            AppTheme::YinYang => (
                rgb(0x1C1C1D),
                rgb(0x2C2C2C),
                rgb(0xDCDCDC),
                rgb(0x191919),
                rgb(0xFFFFFF),
                rgb(0x000000),
            ),
        };

        let nav_pill = with_alpha(secondary, 46);
        let secondary_container = with_alpha(secondary, 40);
        let surface = mix(bg, card, 0.25);
        let nav_bar_bg = mix(bg, card, 0.65);

        Self {
            is_dark: true,
            background: bg,
            surface,
            card_container: card,
            surface_variant: mix(card, white, 0.08),
            primary,
            on_primary,
            secondary,
            on_secondary,
            secondary_container,
            on_background: Color32::from_rgb(0xE8, 0xE8, 0xEE),
            text_secondary: secondary_txt,
            text_muted: muted,
            divider,
            error: base_err,
            unread_badge: secondary,
            unread_badge_text: on_secondary,
            download_badge: rgb(0x106010),
            read_green: base_green,
            nav_bar_bg,
            nav_pill,
            reader_bg: Color32::from_rgb(10, 10, 12),
        }
    }

    fn light_palette(theme: AppTheme) -> Self {
        let on_bg = rgb(0x1B1B1E);
        let secondary_txt = Color32::from_rgba_unmultiplied(27, 27, 30, 175);
        let muted = Color32::from_rgba_unmultiplied(27, 27, 30, 118);
        let divider = Color32::from_rgba_unmultiplied(0, 0, 0, 26);

        let (bg, card, primary, on_primary, secondary, on_secondary) = match theme {
            AppTheme::Default => (
                rgb(0xFAFAFA),
                rgb(0xE5ECF4),
                rgb(0x54759E),
                Color32::WHITE,
                rgb(0x2979FF),
                Color32::WHITE,
            ),
            AppTheme::MidnightDusk => (
                rgb(0xF7F4F8),
                rgb(0xEFE3F3),
                rgb(0xA149BF),
                Color32::WHITE,
                rgb(0xC43C97),
                Color32::WHITE,
            ),
            AppTheme::Tako => (
                rgb(0xF2EDF7),
                rgb(0xE5DCF4),
                rgb(0x463561),
                Color32::WHITE,
                rgb(0x66577E),
                Color32::WHITE,
            ),
            AppTheme::SapphireDusk => (
                rgb(0xF0F7F7),
                rgb(0xD4F1E6),
                rgb(0x5F9C96),
                Color32::WHITE,
                rgb(0x05B1A4),
                Color32::WHITE,
            ),
            AppTheme::FlatLime => (
                rgb(0xE9EFEB),
                rgb(0xD9ECE0),
                rgb(0x57BD79),
                Color32::WHITE,
                rgb(0x1DA750),
                Color32::WHITE,
            ),
            AppTheme::Strawberries => (
                rgb(0xFAFAFA),
                rgb(0xF3E7E7),
                rgb(0xD31D3B),
                Color32::WHITE,
                rgb(0xED4A65),
                Color32::WHITE,
            ),
            AppTheme::Lavender => (
                rgb(0xEDE2FF),
                rgb(0xDED3F3),
                rgb(0x9C64D3),
                rgb(0xF7F2F8),
                rgb(0x7B46AF),
                rgb(0xEDE2FF),
            ),
            AppTheme::YinYang => (
                rgb(0xFAFAFA),
                rgb(0xECECEC),
                rgb(0x333333),
                Color32::WHITE,
                rgb(0x000000),
                Color32::WHITE,
            ),
        };

        let nav_pill = with_alpha(secondary, 36);
        let secondary_container = with_alpha(secondary, 30);
        let nav_bar_bg = mix(bg, card, 0.55);

        Self {
            is_dark: false,
            background: bg,
            surface: bg,
            card_container: card,
            surface_variant: mix(card, Color32::BLACK, 0.05),
            primary,
            on_primary,
            secondary,
            on_secondary,
            secondary_container,
            on_background: on_bg,
            text_secondary: secondary_txt,
            text_muted: muted,
            divider,
            error: rgb(0xAA2200),
            unread_badge: secondary,
            unread_badge_text: on_secondary,
            download_badge: rgb(0x106010),
            read_green: rgb(0x056F00),
            nav_bar_bg,
            nav_pill,
            reader_bg: Color32::from_rgb(16, 16, 18),
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, p: Palette) {
    let mut visuals = if p.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = p.background;
    visuals.window_fill = p.card_container;
    visuals.extreme_bg_color = p.surface_variant;
    visuals.faint_bg_color = p.card_container;
    visuals.code_bg_color = p.surface_variant;
    visuals.override_text_color = Some(p.on_background);
    visuals.hyperlink_color = p.secondary;
    visuals.error_fg_color = p.error;
    visuals.selection.bg_fill = p.secondary_container;
    visuals.selection.stroke = Stroke::new(1.2_f32, p.secondary);

    visuals.window_corner_radius = CornerRadius::same(16);
    visuals.menu_corner_radius = CornerRadius::same(14);

    let r12 = CornerRadius::same(12);
    let r_pill = CornerRadius::same(20);

    visuals.widgets.noninteractive.bg_fill = p.background;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.divider);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.on_background);
    visuals.widgets.noninteractive.corner_radius = r12;

    visuals.widgets.inactive.bg_fill = p.card_container;
    visuals.widgets.inactive.weak_bg_fill = p.card_container;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.on_background);
    visuals.widgets.inactive.corner_radius = r_pill;

    visuals.widgets.hovered.bg_fill = p.surface_variant;
    visuals.widgets.hovered.weak_bg_fill = p.surface_variant;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, with_alpha(p.secondary, 120));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, p.on_background);
    visuals.widgets.hovered.corner_radius = r_pill;

    visuals.widgets.active.bg_fill = p.secondary_container;
    visuals.widgets.active.weak_bg_fill = p.secondary_container;
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, p.secondary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.4_f32, p.secondary);
    visuals.widgets.active.corner_radius = r_pill;

    visuals.widgets.open.bg_fill = p.surface_variant;
    visuals.widgets.open.weak_bg_fill = p.surface_variant;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.secondary);
    visuals.widgets.open.fg_stroke = Stroke::new(1.2_f32, p.on_background);
    visuals.widgets.open.corner_radius = r12;

    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, if p.is_dark { 110 } else { 42 }),
    };
    visuals.popup_shadow = visuals.window_shadow;

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.interact_size = Vec2::new(36.0, 34.0);
    style.spacing.scroll.bar_width = 5.0;
    style.spacing.scroll.floating = true;
    style.interaction.selectable_labels = false;
    ctx.set_style(style);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Library,
    Recents,
    Browse,
    MoreVert,
    Search,
    Filter,
    Close,
    Back,
    Heart,
    HeartFilled,
    Play,
    Refresh,
    Sort,
    Check,
    Trash,
    Category,
    Settings,
    Extension,
    SkipPrev,
    SkipNext,
    ScrollMode,
    SinglePageMode,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    Info,
    Palette,
    Plus,
    DisplayGrid,
}

/// Draw crisp Material-style geometric vector icons directly with egui Painter.
/// This avoids missing Unicode glyphs / tofu squares in Android system builds.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32, stroke_w: f32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.42;
    let stroke = Stroke::new(stroke_w, color);

    match icon {
        Icon::Library => {
            // 3-book shelf icon (Tachiyomi Library)
            let b1 = Rect::from_min_max(Pos2::new(c.x - s * 0.95, c.y - s * 0.72), Pos2::new(c.x - s * 0.42, c.y + s * 0.8));
            let b2 = Rect::from_min_max(Pos2::new(c.x - s * 0.22, c.y - s * 0.88), Pos2::new(c.x + s * 0.28, c.y + s * 0.8));
            let b3_pts = vec![
                Pos2::new(c.x + s * 0.42, c.y - s * 0.65),
                Pos2::new(c.x + s * 0.86, c.y - s * 0.50),
                Pos2::new(c.x + s * 0.56, c.y + s * 0.82),
                Pos2::new(c.x + s * 0.14, c.y + s * 0.68),
            ];
            painter.rect_stroke(b1, 1.5, stroke, egui::StrokeKind::Inside);
            painter.rect_stroke(b2, 1.5, stroke, egui::StrokeKind::Inside);
            painter.add(egui::Shape::closed_line(b3_pts, stroke));
            painter.line_segment([Pos2::new(c.x - s * 0.95, c.y + s * 0.88), Pos2::new(c.x + s * 0.95, c.y + s * 0.88)], Stroke::new(stroke_w * 0.95, color));
        }
        Icon::Recents => {
            // Clock / history circle with hands
            painter.circle_stroke(c, s * 0.86, stroke);
            painter.line_segment([c, Pos2::new(c.x, c.y - s * 0.48)], stroke);
            painter.line_segment([c, Pos2::new(c.x + s * 0.36, c.y + s * 0.24)], stroke);
        }
        Icon::Browse => {
            // Compass circle + diamond needle
            painter.circle_stroke(c, s * 0.86, stroke);
            let n = Pos2::new(c.x + s * 0.38, c.y - s * 0.38);
            let so = Pos2::new(c.x - s * 0.38, c.y + s * 0.38);
            let e = Pos2::new(c.x + s * 0.16, c.y + s * 0.16);
            let w = Pos2::new(c.x - s * 0.16, c.y - s * 0.16);
            painter.add(egui::Shape::convex_polygon(vec![n, e, so, w], color, Stroke::NONE));
        }
        Icon::MoreVert => {
            let r = (s * 0.17).max(1.8);
            painter.circle_filled(Pos2::new(c.x, c.y - s * 0.58), r, color);
            painter.circle_filled(c, r, color);
            painter.circle_filled(Pos2::new(c.x, c.y + s * 0.58), r, color);
        }
        Icon::Search => {
            let cc = Pos2::new(c.x - s * 0.16, c.y - s * 0.16);
            painter.circle_stroke(cc, s * 0.58, stroke);
            painter.line_segment(
                [
                    Pos2::new(cc.x + s * 0.42, cc.y + s * 0.42),
                    Pos2::new(c.x + s * 0.84, c.y + s * 0.84),
                ],
                stroke,
            );
        }
        Icon::Filter => {
            painter.line_segment([Pos2::new(c.x - s * 0.9, c.y - s * 0.46), Pos2::new(c.x + s * 0.9, c.y - s * 0.46)], stroke);
            painter.line_segment([Pos2::new(c.x - s * 0.56, c.y), Pos2::new(c.x + s * 0.56, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x - s * 0.24, c.y + s * 0.46), Pos2::new(c.x + s * 0.24, c.y + s * 0.46)], stroke);
        }
        Icon::Close => {
            painter.line_segment([Pos2::new(c.x - s * 0.65, c.y - s * 0.65), Pos2::new(c.x + s * 0.65, c.y + s * 0.65)], stroke);
            painter.line_segment([Pos2::new(c.x + s * 0.65, c.y - s * 0.65), Pos2::new(c.x - s * 0.65, c.y + s * 0.65)], stroke);
        }
        Icon::Back => {
            let tip = Pos2::new(c.x - s * 0.72, c.y);
            painter.line_segment([tip, Pos2::new(c.x + s * 0.02, c.y - s * 0.66)], stroke);
            painter.line_segment([tip, Pos2::new(c.x + s * 0.02, c.y + s * 0.66)], stroke);
            painter.line_segment([tip, Pos2::new(c.x + s * 0.82, c.y)], stroke);
        }
        Icon::Heart => {
            let pts = heart_points(c, s * 0.88);
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        Icon::HeartFilled => {
            let r = s * 0.44;
            let ly = c.y - s * 0.24;
            painter.circle_filled(Pos2::new(c.x - r * 0.86, ly), r, color);
            painter.circle_filled(Pos2::new(c.x + r * 0.86, ly), r, color);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - r * 1.72, ly + r * 0.28),
                    Pos2::new(c.x + r * 1.72, ly + r * 0.28),
                    Pos2::new(c.x, c.y + s * 0.86),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Play => {
            let pts = vec![
                Pos2::new(c.x - s * 0.42, c.y - s * 0.62),
                Pos2::new(c.x + s * 0.68, c.y),
                Pos2::new(c.x - s * 0.42, c.y + s * 0.62),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Refresh => {
            let r = s * 0.74;
            let segs = 16;
            let start = -0.3_f32;
            let end = std::f32::consts::TAU * 0.78;
            let mut pts = Vec::with_capacity(segs + 1);
            for i in 0..=segs {
                let a = start + (end - start) * (i as f32 / segs as f32);
                pts.push(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            painter.add(egui::Shape::line(pts.clone(), stroke));
            if let Some(&tip) = pts.last() {
                painter.line_segment([tip, Pos2::new(tip.x - s * 0.42, tip.y - s * 0.05)], stroke);
                painter.line_segment([tip, Pos2::new(tip.x - s * 0.06, tip.y + s * 0.42)], stroke);
            }
        }
        Icon::Sort => {
            // Up + Down arrows
            let lx = c.x - s * 0.36;
            let rx = c.x + s * 0.36;
            painter.line_segment([Pos2::new(lx, c.y + s * 0.68), Pos2::new(lx, c.y - s * 0.62)], stroke);
            painter.line_segment([Pos2::new(lx, c.y - s * 0.66), Pos2::new(lx - s * 0.32, c.y - s * 0.3)], stroke);
            painter.line_segment([Pos2::new(lx, c.y - s * 0.66), Pos2::new(lx + s * 0.32, c.y - s * 0.3)], stroke);
            painter.line_segment([Pos2::new(rx, c.y - s * 0.68), Pos2::new(rx, c.y + s * 0.62)], stroke);
            painter.line_segment([Pos2::new(rx, c.y + s * 0.66), Pos2::new(rx - s * 0.32, c.y + s * 0.3)], stroke);
            painter.line_segment([Pos2::new(rx, c.y + s * 0.66), Pos2::new(rx + s * 0.32, c.y + s * 0.3)], stroke);
        }
        Icon::Check => {
            painter.line_segment([Pos2::new(c.x - s * 0.65, c.y + s * 0.06), Pos2::new(c.x - s * 0.16, c.y + s * 0.56)], stroke);
            painter.line_segment([Pos2::new(c.x - s * 0.16, c.y + s * 0.56), Pos2::new(c.x + s * 0.72, c.y - s * 0.5)], stroke);
        }
        Icon::Trash => {
            let body = Rect::from_min_max(Pos2::new(c.x - s * 0.56, c.y - s * 0.32), Pos2::new(c.x + s * 0.56, c.y + s * 0.8));
            painter.rect_stroke(body, 2.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(c.x - s * 0.78, c.y - s * 0.36), Pos2::new(c.x + s * 0.78, c.y - s * 0.36)], stroke);
            painter.line_segment([Pos2::new(c.x - s * 0.28, c.y - s * 0.66), Pos2::new(c.x + s * 0.28, c.y - s * 0.66)], stroke);
        }
        Icon::Category => {
            let r1 = Rect::from_min_max(Pos2::new(c.x - s * 0.82, c.y - s * 0.72), Pos2::new(c.x + s * 0.82, c.y - s * 0.18));
            let r2 = Rect::from_min_max(Pos2::new(c.x - s * 0.82, c.y + s * 0.14), Pos2::new(c.x + s * 0.82, c.y + s * 0.68));
            painter.rect_stroke(r1, 2.5, stroke, egui::StrokeKind::Inside);
            painter.rect_stroke(r2, 2.5, stroke, egui::StrokeKind::Inside);
        }
        Icon::Settings => {
            // Sliders / settings gear outline
            painter.circle_stroke(c, s * 0.44, stroke);
            painter.circle_stroke(c, s * 0.82, Stroke::new(stroke_w * 0.65, with_alpha(color, 180)));
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let p0 = Pos2::new(c.x + a.cos() * s * 0.56, c.y + a.sin() * s * 0.56);
                let p1 = Pos2::new(c.x + a.cos() * s * 0.96, c.y + a.sin() * s * 0.96);
                painter.line_segment([p0, p1], Stroke::new(stroke_w * 1.15, color));
            }
        }
        Icon::Extension => {
            let box_r = Rect::from_min_max(Pos2::new(c.x - s * 0.72, c.y - s * 0.72), Pos2::new(c.x + s * 0.72, c.y + s * 0.72));
            painter.rect_stroke(box_r, 3.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(c.x, c.y - s * 0.35), Pos2::new(c.x, c.y + s * 0.35)], stroke);
            painter.line_segment([Pos2::new(c.x - s * 0.35, c.y), Pos2::new(c.x + s * 0.35, c.y)], stroke);
        }
        Icon::SkipPrev => {
            painter.line_segment([Pos2::new(c.x - s * 0.58, c.y - s * 0.58), Pos2::new(c.x - s * 0.58, c.y + s * 0.58)], stroke);
            let pts = vec![
                Pos2::new(c.x + s * 0.6, c.y - s * 0.58),
                Pos2::new(c.x - s * 0.35, c.y),
                Pos2::new(c.x + s * 0.6, c.y + s * 0.58),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::SkipNext => {
            painter.line_segment([Pos2::new(c.x + s * 0.58, c.y - s * 0.58), Pos2::new(c.x + s * 0.58, c.y + s * 0.58)], stroke);
            let pts = vec![
                Pos2::new(c.x - s * 0.6, c.y - s * 0.58),
                Pos2::new(c.x + s * 0.35, c.y),
                Pos2::new(c.x - s * 0.6, c.y + s * 0.58),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::ScrollMode => {
            let page = Rect::from_min_max(Pos2::new(c.x - s * 0.52, c.y - s * 0.85), Pos2::new(c.x + s * 0.52, c.y + s * 0.85));
            painter.rect_stroke(page, 2.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(c.x, c.y - s * 0.45), Pos2::new(c.x, c.y + s * 0.45)], stroke);
            painter.line_segment([Pos2::new(c.x - s * 0.25, c.y + s * 0.22), Pos2::new(c.x, c.y + s * 0.48)], stroke);
            painter.line_segment([Pos2::new(c.x + s * 0.25, c.y + s * 0.22), Pos2::new(c.x, c.y + s * 0.48)], stroke);
        }
        Icon::SinglePageMode => {
            let page = Rect::from_min_max(Pos2::new(c.x - s * 0.72, c.y - s * 0.65), Pos2::new(c.x + s * 0.72, c.y + s * 0.65));
            painter.rect_stroke(page, 2.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(c.x, c.y - s * 0.65), Pos2::new(c.x, c.y + s * 0.65)], stroke);
        }
        Icon::ChevronRight => {
            painter.line_segment([Pos2::new(c.x - s * 0.28, c.y - s * 0.56), Pos2::new(c.x + s * 0.34, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x + s * 0.34, c.y), Pos2::new(c.x - s * 0.28, c.y + s * 0.56)], stroke);
        }
        Icon::ChevronDown => {
            painter.line_segment([Pos2::new(c.x - s * 0.56, c.y - s * 0.24), Pos2::new(c.x, c.y + s * 0.36)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y + s * 0.36), Pos2::new(c.x + s * 0.56, c.y - s * 0.24)], stroke);
        }
        Icon::ChevronUp => {
            painter.line_segment([Pos2::new(c.x - s * 0.56, c.y + s * 0.28), Pos2::new(c.x, c.y - s * 0.34)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - s * 0.34), Pos2::new(c.x + s * 0.56, c.y + s * 0.28)], stroke);
        }
        Icon::Info => {
            painter.circle_stroke(c, s * 0.84, stroke);
            painter.circle_filled(Pos2::new(c.x, c.y - s * 0.36), (s * 0.12).max(1.2), color);
            painter.line_segment([Pos2::new(c.x, c.y - s * 0.04), Pos2::new(c.x, c.y + s * 0.46)], stroke);
        }
        Icon::Palette => {
            painter.circle_stroke(c, s * 0.84, stroke);
            painter.circle_filled(Pos2::new(c.x - s * 0.32, c.y - s * 0.2), s * 0.18, color);
            painter.circle_filled(Pos2::new(c.x + s * 0.16, c.y - s * 0.36), s * 0.18, color);
            painter.circle_filled(Pos2::new(c.x + s * 0.36, c.y + s * 0.14), s * 0.18, color);
        }
        Icon::Plus => {
            painter.line_segment([Pos2::new(c.x - s * 0.62, c.y), Pos2::new(c.x + s * 0.62, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - s * 0.62), Pos2::new(c.x, c.y + s * 0.62)], stroke);
        }
        Icon::DisplayGrid => {
            let g = s * 0.16;
            let sz = s * 0.64;
            let r_tl = Rect::from_min_size(Pos2::new(c.x - sz - g * 0.5, c.y - sz - g * 0.5), Vec2::splat(sz));
            let r_tr = Rect::from_min_size(Pos2::new(c.x + g * 0.5, c.y - sz - g * 0.5), Vec2::splat(sz));
            let r_bl = Rect::from_min_size(Pos2::new(c.x - sz - g * 0.5, c.y + g * 0.5), Vec2::splat(sz));
            let r_br = Rect::from_min_size(Pos2::new(c.x + g * 0.5, c.y + g * 0.5), Vec2::splat(sz));
            for r in [r_tl, r_tr, r_bl, r_br] {
                painter.rect_stroke(r, 2.0, stroke, egui::StrokeKind::Inside);
            }
        }
    }
}

fn heart_points(c: Pos2, s: f32) -> Vec<Pos2> {
    vec![
        Pos2::new(c.x, c.y + s * 0.85),
        Pos2::new(c.x - s * 0.88, c.y + s * 0.02),
        Pos2::new(c.x - s * 0.92, c.y - s * 0.42),
        Pos2::new(c.x - s * 0.54, c.y - s * 0.78),
        Pos2::new(c.x - s * 0.12, c.y - s * 0.68),
        Pos2::new(c.x, c.y - s * 0.42),
        Pos2::new(c.x + s * 0.12, c.y - s * 0.68),
        Pos2::new(c.x + s * 0.54, c.y - s * 0.78),
        Pos2::new(c.x + s * 0.92, c.y - s * 0.42),
        Pos2::new(c.x + s * 0.88, c.y + s * 0.02),
    ]
}

pub const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgb(
        (a.r() as f32 * inv + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * inv + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * inv + b.b() as f32 * t).round() as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_themes_produce_distinct_dark_and_light_palettes() {
        for &theme in AppTheme::all() {
            let dark = Palette::from(theme, ThemeMode::Dark);
            let amoled = Palette::from(theme, ThemeMode::Amoled);
            let light = Palette::from(theme, ThemeMode::Light);
            assert!(dark.is_dark);
            assert!(amoled.is_dark);
            assert!(!light.is_dark);
            assert_eq!(amoled.background, Color32::BLACK);
            assert_ne!(dark.background, light.background);
        }
    }
}
