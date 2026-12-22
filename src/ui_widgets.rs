use crate::model::{AppTheme, ThemeMode};
use crate::theme::{paint_icon, with_alpha, Icon, Palette};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Mesh, Pos2, Rect, Response, Sense,
    Stroke, TextureHandle, Ui, Vec2,
};

/// Clean 40x40 touch-friendly icon button with hover/press circular highlight.
pub fn icon_button(ui: &mut Ui, icon: Icon, color: Color32, size: f32, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.is_pointer_button_down_on() {
            ui.painter()
                .circle_filled(rect.center(), size * 0.48, with_alpha(color, 36));
        } else if resp.hovered() {
            ui.painter()
                .circle_filled(rect.center(), size * 0.48, with_alpha(color, 20));
        }
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size * 0.56));
        paint_icon(ui.painter(), icon_rect, icon, color, 1.85);
    }
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

/// Filled or outlined Material 3 pill action button with optional leading vector icon.
pub fn pill_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    bg: Color32,
    fg: Color32,
    border: Option<Color32>,
    height: f32,
) -> Response {
    let font = FontId::proportional(13.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), fg);
    let icon_space = if icon.is_some() { 22.0 } else { 0.0 };
    let width = (galley.size().x + icon_space + 28.0).max(64.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    if ui.is_rect_visible(rect) {
        let mut fill = bg;
        if resp.is_pointer_button_down_on() {
            fill = with_alpha(fg, 44);
            ui.painter().rect_filled(rect, height * 0.5, bg);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, height * 0.5, bg);
            fill = with_alpha(fg, 22);
        }
        ui.painter().rect_filled(rect, height * 0.5, fill);
        if let Some(bc) = border {
            ui.painter().rect_stroke(
                rect,
                height * 0.5,
                Stroke::new(1.0_f32, bc),
                egui::StrokeKind::Inside,
            );
        }
        let content_w = galley.size().x + icon_space;
        let start_x = rect.center().x - content_w * 0.5;
        let text_x = if let Some(ic) = icon {
            let ic_rect = Rect::from_center_size(
                Pos2::new(start_x + 8.0, rect.center().y),
                Vec2::splat(16.0),
            );
            paint_icon(ui.painter(), ic_rect, ic, fg, 1.75);
            start_x + 22.0
        } else {
            start_x
        };
        ui.painter().galley(
            Pos2::new(text_x, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }
    resp
}

/// Material 3 container card matching `Widget.Tachiyomi.CardView.Container` (`12dp` radius).
pub fn container_card(p: Palette, padding: f32) -> egui::Frame {
    egui::Frame::new()
        .fill(p.card_container)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(padding as i8))
}

/// Draw a texture filling `rect` with true aspect-preserving `centerCrop` + rounded corners.
pub fn paint_cover_cropped(
    painter: &egui::Painter,
    rect: Rect,
    tex: Option<&TextureHandle>,
    p: Palette,
    rounding: f32,
    fallback_title: &str,
) {
    let cr = CornerRadius::same(rounding.round().clamp(0.0, 255.0) as u8);
    painter.rect_filled(rect, cr, p.card_container);

    if let Some(tex) = tex {
        let img_size = tex.size_vec2();
        let uv = center_crop_uv(img_size, rect.size());
        painter.image(tex.id(), rect, uv, Color32::WHITE);
    } else if !fallback_title.is_empty() {
        let truncated = truncate_chars(fallback_title, 28);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            truncated,
            FontId::proportional(11.5),
            p.text_muted,
        );
    }
}

/// Compute UV sub-rect for `centerCrop` aspect fill.
pub fn center_crop_uv(img: Vec2, target: Vec2) -> Rect {
    if img.x <= 0.0 || img.y <= 0.0 || target.x <= 0.0 || target.y <= 0.0 {
        return Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
    }
    let img_aspect = img.x / img.y;
    let dst_aspect = target.x / target.y;
    if img_aspect > dst_aspect {
        // Image is wider than target; crop left/right
        let w = dst_aspect / img_aspect;
        let x0 = (1.0 - w) * 0.5;
        Rect::from_min_max(Pos2::new(x0, 0.0), Pos2::new(x0 + w, 1.0))
    } else {
        // Image is taller than target; crop top/bottom
        let h = img_aspect / dst_aspect;
        let y0 = (1.0 - h) * 0.5;
        Rect::from_min_max(Pos2::new(0.0, y0), Pos2::new(1.0, y0 + h))
    }
}

/// Vertical linear gradient rectangle (used on compact manga cards and details backdrop).
pub fn paint_vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    top_color: Color32,
    bottom_color: Color32,
) {
    let mut mesh = Mesh::default();
    let idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), top_color);
    mesh.colored_vertex(rect.right_top(), top_color);
    mesh.colored_vertex(rect.right_bottom(), bottom_color);
    mesh.colored_vertex(rect.left_bottom(), bottom_color);
    mesh.add_triangle(idx, idx + 1, idx + 2);
    mesh.add_triangle(idx, idx + 2, idx + 3);
    painter.add(egui::Shape::mesh(mesh));
}

pub struct MangaCardAction {
    pub open_details: bool,
    pub quick_resume: bool,
}

/// Render a TachiyomiJ2K-style manga cover card (`manga_grid_item.xml`).
#[allow(clippy::too_many_arguments)]
pub fn manga_grid_card(
    ui: &mut Ui,
    p: Palette,
    width: f32,
    compact: bool,
    title: &str,
    subtitle: &str,
    badge: Option<&str>,
    show_play: bool,
    tex: Option<&TextureHandle>,
) -> MangaCardAction {
    let cover_h = (width * 1.44).round();
    let text_h = if compact { 0.0 } else { 36.0 };
    let total_h = cover_h + text_h;

    let (outer, resp) = ui.allocate_exact_size(Vec2::new(width, total_h), Sense::click());
    let cover_rect = Rect::from_min_size(outer.min, Vec2::new(width, cover_h));

    let mut quick_resume = false;
    let play_rect = Rect::from_center_size(
        Pos2::new(cover_rect.right() - 20.0, cover_rect.top() + 20.0),
        Vec2::splat(28.0),
    );
    if show_play {
        let play_resp = ui.interact(
            play_rect.expand(4.0),
            ui.id().with(("play", title, outer.left() as i32, outer.top() as i32)),
            Sense::click(),
        );
        if play_resp.clicked() {
            quick_resume = true;
        }
    }

    if ui.is_rect_visible(outer) {
        let painter = ui.painter();
        let rounding = 10.0;

        // Cover image clipped visually via rounded card border framing
        paint_cover_cropped(painter, cover_rect, tex, p, rounding, title);

        if compact {
            // Soft bottom gradient for crisp white title legibility (`gradient_shape`)
            let grad_rect = Rect::from_min_max(
                Pos2::new(cover_rect.left(), cover_rect.bottom() - cover_h * 0.52),
                cover_rect.max,
            );
            paint_vertical_gradient(
                painter,
                grad_rect,
                Color32::TRANSPARENT,
                Color32::from_rgba_unmultiplied(0, 0, 0, 215),
            );
            let title_text = wrap_two_lines(title, ((width - 14.0) / 6.8).max(8.0) as usize);
            painter.text(
                Pos2::new(cover_rect.left() + 7.0, cover_rect.bottom() - 6.0),
                Align2::LEFT_BOTTOM,
                title_text,
                FontId::proportional(12.2),
                Color32::WHITE,
            );
        } else {
            // Title + subtitle below card (Comfortable Grid)
            let title_line = truncate_chars(title, ((width - 4.0) / 6.8).max(10.0) as usize);
            painter.text(
                Pos2::new(cover_rect.left() + 2.0, cover_rect.bottom() + 5.0),
                Align2::LEFT_TOP,
                title_line,
                FontId::proportional(12.2),
                p.on_background,
            );
            if !subtitle.is_empty() {
                let sub_line = truncate_chars(subtitle, ((width - 4.0) / 6.0).max(10.0) as usize);
                painter.text(
                    Pos2::new(cover_rect.left() + 2.0, cover_rect.bottom() + 21.0),
                    Align2::LEFT_TOP,
                    sub_line,
                    FontId::proportional(10.5),
                    p.text_muted,
                );
            }
        }

        // Top-left unread / status / lang pill badge (`unread_download_badge`)
        if let Some(badge_text) = badge {
            let font = FontId::proportional(10.5);
            let galley = painter.layout_no_wrap(badge_text.to_string(), font, p.unread_badge_text);
            let bw = (galley.size().x + 10.0).max(18.0);
            let br = Rect::from_min_size(
                Pos2::new(cover_rect.left() + 5.0, cover_rect.top() + 5.0),
                Vec2::new(bw, 17.5),
            );
            painter.rect_filled(br, 5.0, p.unread_badge);
            painter.galley(
                Pos2::new(br.center().x - galley.size().x * 0.5, br.center().y - galley.size().y * 0.5),
                galley,
                p.unread_badge_text,
            );
        }

        // Top-right quick play / resume button (`round_play_background`)
        if show_play {
            painter.circle_filled(
                play_rect.center(),
                13.5,
                Color32::from_rgba_unmultiplied(0, 0, 0, 148),
            );
            paint_icon(
                painter,
                Rect::from_center_size(play_rect.center() + Vec2::new(1.0, 0.0), Vec2::splat(13.0)),
                Icon::Play,
                Color32::WHITE,
                1.6,
            );
        }

        // Hover/press outline matching `library_stroke_selector`
        let stroke = if resp.is_pointer_button_down_on() {
            Stroke::new(2.0_f32, p.secondary)
        } else if resp.hovered() {
            Stroke::new(1.5_f32, with_alpha(p.secondary, 180))
        } else {
            Stroke::new(1.0_f32, p.divider)
        };
        painter.rect_stroke(cover_rect, rounding, stroke, egui::StrokeKind::Inside);
    }

    MangaCardAction {
        open_details: resp.clicked() && !quick_resume,
        quick_resume,
    }
}

/// Highlighted pill tab switcher (`Theme.Widget.Tabs.Highlight`).
pub fn segmented_pill_tabs<T: Copy + PartialEq>(
    ui: &mut Ui,
    p: Palette,
    selected: &mut T,
    items: &[(T, &str)],
) -> bool {
    let mut changed = false;
    let total_w = ui.available_width();
    let h = 36.0;
    let pad = 3.0;
    let count = items.len().max(1) as f32;
    let tab_w = ((total_w - pad * 2.0) / count).max(48.0);

    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, h), Sense::hover());
    ui.painter().rect_filled(bar_rect, h * 0.5, p.card_container);

    for (idx, (val, label)) in items.iter().enumerate() {
        let r = Rect::from_min_size(
            Pos2::new(bar_rect.left() + pad + idx as f32 * tab_w, bar_rect.top() + pad),
            Vec2::new(tab_w, h - pad * 2.0),
        );
        let resp = ui.interact(r, ui.id().with(("pill_tab", idx, *label)), Sense::click());
        let is_sel = *selected == *val;
        if is_sel {
            ui.painter()
                .rect_filled(r, (h - pad * 2.0) * 0.5, p.secondary_container);
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(r, (h - pad * 2.0) * 0.5, with_alpha(p.on_background, 16));
        }
        let fg = if is_sel { p.secondary } else { p.text_secondary };
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(13.0),
            fg,
        );
        if resp.clicked() && !is_sel {
            *selected = *val;
            changed = true;
        }
    }
    changed
}

/// Underline scrollable category tabs (`Theme.Widget.Tabs`).
pub fn underline_tab(ui: &mut Ui, p: Palette, label: &str, selected: bool) -> Response {
    let font = FontId::proportional(13.5);
    let color = if selected {
        p.secondary
    } else {
        p.text_secondary
    };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, color);
    let w = (galley.size().x + 22.0).max(52.0);
    let h = 36.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            ui.painter()
                .rect_filled(rect, 8.0, with_alpha(p.secondary, 18));
        }
        ui.painter().galley(
            Pos2::new(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5 - 1.5,
            ),
            galley,
            color,
        );
        if selected {
            let ind_w = (w - 18.0).max(24.0);
            let ind = Rect::from_center_size(
                Pos2::new(rect.center().x, rect.bottom() - 2.0),
                Vec2::new(ind_w, 3.0),
            );
            ui.painter().rect_filled(ind, 1.5, p.secondary);
        }
    }
    resp
}

/// Mini TachiyomiJ2K theme swatch preview card (inspired by `res/values/dimens.xml` theme previews).
pub fn theme_swatch_card(
    ui: &mut Ui,
    theme: AppTheme,
    mode: ThemeMode,
    selected: bool,
    active_p: Palette,
) -> Response {
    let preview_p = Palette::from(theme, mode);
    let size = Vec2::new(92.0, 118.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let card = Rect::from_min_size(rect.min, Vec2::new(size.x, size.y - 20.0));
        painter.rect_filled(card, 12.0, preview_p.background);

        // Mini top bar
        let appbar = Rect::from_min_size(
            card.min + Vec2::new(8.0, 8.0),
            Vec2::new(card.width() - 34.0, 9.0),
        );
        painter.rect_filled(appbar, 4.0, preview_p.card_container);

        // Mini primary & secondary bars
        let bar1 = Rect::from_min_size(
            card.min + Vec2::new(8.0, 24.0),
            Vec2::new(card.width() - 22.0, 18.0),
        );
        painter.rect_filled(bar1, 6.0, preview_p.primary);

        let bar2 = Rect::from_min_size(
            card.min + Vec2::new(8.0, 48.0),
            Vec2::new(card.width() * 0.52, 12.0),
        );
        painter.rect_filled(bar2, 5.0, preview_p.secondary);

        // Mini bottom nav bar + active pill
        let nav = Rect::from_min_max(
            Pos2::new(card.left(), card.bottom() - 22.0),
            card.max,
        );
        painter.rect_filled(
            nav,
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: 12,
                se: 12,
            },
            preview_p.nav_bar_bg,
        );
        let pill = Rect::from_center_size(
            Pos2::new(nav.left() + 20.0, nav.center().y),
            Vec2::new(20.0, 9.0),
        );
        painter.rect_filled(pill, 4.5, preview_p.nav_pill);
        painter.circle_filled(Pos2::new(nav.center().x, nav.center().y), 3.0, preview_p.text_muted);
        painter.circle_filled(Pos2::new(nav.right() - 18.0, nav.center().y), 3.0, preview_p.text_muted);

        // Selection ring + checkmark badge
        let border = if selected {
            Stroke::new(2.2_f32, active_p.secondary)
        } else if resp.hovered() {
            Stroke::new(1.2_f32, with_alpha(active_p.secondary, 130))
        } else {
            Stroke::new(1.0_f32, active_p.divider)
        };
        painter.rect_stroke(card, 12.0, border, egui::StrokeKind::Inside);

        if selected {
            let badge = Pos2::new(card.right() - 12.0, card.top() + 12.0);
            painter.circle_filled(badge, 8.5, active_p.secondary);
            paint_icon(
                painter,
                Rect::from_center_size(badge, Vec2::splat(11.0)),
                Icon::Check,
                active_p.on_secondary,
                1.8,
            );
        }

        // Theme label beneath preview
        painter.text(
            Pos2::new(rect.center().x, rect.bottom() - 9.0),
            Align2::CENTER_CENTER,
            theme.label(),
            FontId::proportional(11.0),
            if selected {
                active_p.secondary
            } else {
                active_p.text_secondary
            },
        );
    }

    resp
}

/// Modal bottom sheet frame matching `bottom_menu_sheet.xml` (dimmed backdrop + rounded top drawer).
pub fn show_bottom_sheet(
    ctx: &egui::Context,
    p: Palette,
    id: &str,
    title: &str,
    add_contents: impl FnOnce(&mut Ui, &mut bool),
) -> bool {
    let mut keep_open = true;
    let screen = ctx.screen_rect();

    // Dimmed backdrop
    egui::Area::new(egui::Id::new(format!("{id}_backdrop")))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                rect,
                0.0,
                Color32::from_rgba_unmultiplied(0, 0, 0, 145),
            );
            if resp.clicked() {
                keep_open = false;
            }
        });

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        keep_open = false;
    }

    let sheet_w = screen.width().min(540.0);

    egui::Area::new(egui::Id::new(format!("{id}_sheet")))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_BOTTOM, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_width(sheet_w);
            egui::Frame::new()
                .fill(p.surface)
                .stroke(Stroke::new(1.0_f32, p.divider))
                .corner_radius(CornerRadius {
                    nw: 22,
                    ne: 22,
                    sw: 0,
                    se: 0,
                })
                .inner_margin(Margin {
                    left: 16,
                    right: 16,
                    top: 10,
                    bottom: 20,
                })
                .show(ui, |ui| {
                    ui.set_width(sheet_w - 32.0);
                    // Handle pill
                    ui.vertical_centered(|ui| {
                        let (pill_r, _) = ui.allocate_exact_size(Vec2::new(36.0, 4.0), Sense::hover());
                        ui.painter().rect_filled(pill_r, 2.0, p.text_muted);
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(title)
                                .size(17.0)
                                .strong()
                                .color(p.on_background),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, Icon::Close, p.text_secondary, 30.0, "Close").clicked() {
                                keep_open = false;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(6.0);
                    add_contents(ui, &mut keep_open);
                });
        });

    keep_open
}

/// Clean full-width row item inside a bottom sheet (`menu_sheet_item.xml`).
pub fn sheet_row(ui: &mut Ui, p: Palette, icon: Icon, title: &str, subtitle: Option<&str>) -> Response {
    let h = if subtitle.is_some() { 54.0 } else { 46.0 };
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 12.0, p.secondary_container);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 12.0, p.card_container);
        }
        let ic_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 22.0, rect.center().y),
            Vec2::splat(20.0),
        );
        paint_icon(ui.painter(), ic_rect, icon, p.secondary, 1.8);
        if let Some(sub) = subtitle {
            ui.painter().text(
                Pos2::new(rect.left() + 48.0, rect.center().y - 8.0),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(14.5),
                p.on_background,
            );
            ui.painter().text(
                Pos2::new(rect.left() + 48.0, rect.center().y + 10.0),
                Align2::LEFT_CENTER,
                sub,
                FontId::proportional(12.0),
                p.text_muted,
            );
        } else {
            ui.painter().text(
                Pos2::new(rect.left() + 48.0, rect.center().y),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(14.5),
                p.on_background,
            );
        }
    }
    resp
}

/// Centered empty view (`common_view_empty.xml`).
pub fn empty_state(
    ui: &mut Ui,
    p: Palette,
    icon: Icon,
    title: &str,
    subtitle: &str,
    action_label: Option<&str>,
) -> bool {
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space(48.0);
        let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(54.0), Sense::hover());
        ui.painter()
            .circle_filled(ic_r.center(), 27.0, p.card_container);
        paint_icon(
            ui.painter(),
            Rect::from_center_size(ic_r.center(), Vec2::splat(26.0)),
            icon,
            p.secondary,
            1.9,
        );
        ui.add_space(12.0);
        ui.label(egui::RichText::new(title).size(16.0).strong().color(p.on_background));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(subtitle).size(13.0).color(p.text_muted));
        if let Some(lbl) = action_label {
            ui.add_space(14.0);
            if pill_button(ui, lbl, None, p.secondary, p.on_secondary, None, 38.0).clicked() {
                clicked = true;
            }
        }
    });
    clicked
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}

pub fn wrap_two_lines(text: &str, max_per_line: usize) -> String {
    let max_per_line = max_per_line.max(6);
    if text.chars().count() <= max_per_line {
        return text.to_string();
    }
    let mut line1 = String::new();
    let mut line2 = String::new();
    for word in text.split_whitespace() {
        let cur1 = line1.chars().count();
        let wl = word.chars().count();
        if line2.is_empty() && (cur1 == 0 || cur1 + 1 + wl <= max_per_line) {
            if !line1.is_empty() {
                line1.push(' ');
            }
            line1.push_str(word);
        } else {
            if !line2.is_empty() {
                line2.push(' ');
            }
            line2.push_str(word);
        }
    }
    if line2.is_empty() {
        return truncate_chars(&line1, max_per_line * 2);
    }
    format!("{line1}\n{}", truncate_chars(&line2, max_per_line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_crop_uv_keeps_centered_subrect() {
        let uv_wide = center_crop_uv(Vec2::new(200.0, 100.0), Vec2::new(100.0, 100.0));
        assert!((uv_wide.min.x - 0.25).abs() < 0.001);
        assert!((uv_wide.max.x - 0.75).abs() < 0.001);
        assert!((uv_wide.min.y - 0.0).abs() < 0.001);
        assert!((uv_wide.max.y - 1.0).abs() < 0.001);

        let uv_tall = center_crop_uv(Vec2::new(100.0, 200.0), Vec2::new(100.0, 100.0));
        assert!((uv_tall.min.y - 0.25).abs() < 0.001);
        assert!((uv_tall.max.y - 0.75).abs() < 0.001);
    }

    #[test]
    fn wrap_two_lines_splits_and_truncates() {
        let out = wrap_two_lines("The Greatest Estate Developer Ever Written", 16);
        assert!(out.contains('\n'));
        assert!(out.ends_with('…'));
    }
}
