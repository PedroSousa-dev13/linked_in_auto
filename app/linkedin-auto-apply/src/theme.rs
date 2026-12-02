//! Design tokens, tema global e primitivos visuais.
//!
//! Todos os valores de cor/tamanho vivem em [`tokens`]. O resto do código
//! consome estes tokens — nunca hex soltos nos ecrãs.

use crate::{queue, templates};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Margin, Response, RichText, Rounding, Sense,
    Stroke, Ui, Vec2,
};

pub mod tokens {
    use eframe::egui::Color32;

    pub const BG: Color32 = Color32::from_rgb(0x0B, 0x12, 0x20);
    pub const SURFACE: Color32 = Color32::from_rgb(0x0F, 0x17, 0x2A);
    pub const CARD: Color32 = Color32::from_rgb(0x11, 0x1C, 0x2E);
    pub const BORDER: Color32 = Color32::from_rgb(0x1E, 0x29, 0x3B);

    pub const TEXT: Color32 = Color32::from_rgb(0xE2, 0xE8, 0xF0);
    pub const MUTED: Color32 = Color32::from_rgb(0x94, 0xA3, 0xB8);

    pub const PRIMARY: Color32 = Color32::from_rgb(0x0A, 0x66, 0xC2);
    pub const PRIMARY_HOVER: Color32 = Color32::from_rgb(0x0B, 0x7B, 0xE0);
    pub const SUCCESS: Color32 = Color32::from_rgb(0x22, 0xC5, 0x5E);
    pub const WARNING: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
    pub const DANGER: Color32 = Color32::from_rgb(0xEF, 0x44, 0x44);

    /// Texto sobre preenchimento primário (necessário para AA no hover).
    pub const ON_PRIMARY: Color32 = Color32::WHITE;
    pub const FOCUS: Color32 = TEXT;
    pub const SHADOW: Color32 = Color32::from_black_alpha(120);

    pub const RADIUS_CARD: f32 = 12.0;
    pub const RADIUS_CONTROL: f32 = 8.0;

    pub const SPACE_1: f32 = 8.0;
    pub const SPACE_2: f32 = 16.0;
    pub const SPACE_3: f32 = 24.0;

    pub const FONT_HERO: f32 = 34.0;
    pub const FONT_TITLE: f32 = 26.0;
    pub const FONT_SECTION: f32 = 16.0;
    pub const FONT_BODY: f32 = 14.0;
    pub const FONT_CAPTION: f32 = 12.0;
    pub const FONT_STAT: f32 = 26.0;

    pub const CONTROL_H: f32 = 38.0;

    // ── Densidade do workspace (3 painéis) ──────────────────────────────────
    /// Largura fixa da barra lateral esquerda.
    pub const SIDEBAR_W: f32 = 220.0;
    /// Largura do inspetor à direita.
    pub const INSPECTOR_W: f32 = 340.0;
    /// Altura da barra superior.
    pub const TOPBAR_H: f32 = 52.0;
    /// Altura de uma linha da fila.
    pub const ROW_H: f32 = 30.0;
    /// Texto denso (tabelas, linhas de fila).
    pub const FONT_DENSE: f32 = 12.0;
    /// Texto micro (etiquetas de coluna, versões, atalhos).
    pub const FONT_MICRO: f32 = 10.5;
    /// Números grandes (contador de ritmo).
    pub const FONT_NUM: f32 = 22.0;
    /// Raio pequeno para linhas e pastilhas.
    pub const RADIUS_ROW: f32 = 6.0;
}

use tokens as t;

/// Cor do token com transparência (para fundos/estados derivados).
pub fn tint(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn apply_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();

    style.animation_time = 0.12;
    style.spacing.item_spacing = egui::vec2(t::SPACE_1, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.interact_size = egui::vec2(40.0, 36.0);
    style.spacing.window_margin = Margin::same(20.0);
    style.spacing.menu_margin = Margin::same(8.0);
    style.spacing.combo_width = 220.0;
    style.spacing.text_edit_width = 260.0;
    style.spacing.indent = 16.0;
    style.text_styles = [
        (
            egui::TextStyle::Heading,
            FontId::new(t::FONT_TITLE, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Body,
            FontId::new(t::FONT_BODY, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Button,
            FontId::new(t::FONT_BODY, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Small,
            FontId::new(t::FONT_CAPTION, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Monospace,
            FontId::new(t::FONT_CAPTION, egui::FontFamily::Monospace),
        ),
    ]
    .into();

    let v = &mut style.visuals;
    v.dark_mode = true;
    v.panel_fill = t::BG;
    v.window_fill = t::CARD;
    v.extreme_bg_color = t::SURFACE;
    v.faint_bg_color = t::CARD;
    v.code_bg_color = t::SURFACE;
    v.window_stroke = Stroke::new(1.0_f32, t::BORDER);
    v.window_rounding = Rounding::same(t::RADIUS_CARD);
    v.menu_rounding = Rounding::same(t::RADIUS_CONTROL);
    v.window_shadow = egui::Shadow {
        offset: egui::vec2(0.0, 10.0),
        blur: 28.0,
        spread: 0.0,
        color: t::SHADOW,
    };
    v.popup_shadow = egui::Shadow {
        offset: egui::vec2(0.0, 6.0),
        blur: 18.0,
        spread: 0.0,
        color: t::SHADOW,
    };
    v.selection = egui::style::Selection {
        bg_fill: tint(t::PRIMARY, 90),
        stroke: Stroke::new(2.0_f32, t::PRIMARY),
    };
    v.hyperlink_color = t::PRIMARY_HOVER;
    v.warn_fg_color = t::WARNING;
    v.error_fg_color = t::DANGER;
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    v.button_frame = true;
    v.collapsing_header_frame = false;
    v.striped = false;
    v.indent_has_left_vline = false;
    v.override_text_color = None;

    v.widgets.noninteractive = widget(t::SURFACE, t::TEXT, t::BORDER);
    v.widgets.inactive = widget(t::SURFACE, t::TEXT, t::BORDER);
    v.widgets.hovered = widget(t::CARD, t::TEXT, tint(t::PRIMARY, 170));
    v.widgets.active = widget(t::CARD, t::TEXT, t::PRIMARY);
    v.widgets.open = widget(t::CARD, t::TEXT, t::PRIMARY);

    ctx.set_style(style);
}

fn widget(bg: Color32, fg: Color32, border: Color32) -> egui::style::WidgetVisuals {
    egui::style::WidgetVisuals {
        bg_fill: bg,
        weak_bg_fill: bg,
        bg_stroke: Stroke::new(1.0_f32, border),
        rounding: Rounding::same(t::RADIUS_CONTROL),
        fg_stroke: Stroke::new(1.0_f32, fg),
        expansion: 0.0,
    }
}

pub fn card() -> egui::Frame {
    egui::Frame::none()
        .fill(t::CARD)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(t::RADIUS_CARD))
        .inner_margin(Margin::same(t::SPACE_2))
}

/// Cartão que ocupa toda a largura disponível.
pub fn card_ui<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    card()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn section_title(ui: &mut Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .size(t::FONT_SECTION)
            .strong()
            .color(t::TEXT),
    );
}

pub fn caption(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(t::FONT_CAPTION).color(t::MUTED));
}

pub fn notice(ui: &mut Ui, text: impl Into<String>, color: Color32) {
    egui::Frame::none()
        .fill(tint(color, 22))
        .stroke(Stroke::new(1.0_f32, tint(color, 90)))
        .rounding(Rounding::same(t::RADIUS_CONTROL))
        .inner_margin(Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(t::FONT_CAPTION).color(color));
        });
}

/// Coluna horizontalmente centrada com largura máxima.
pub fn centered<R>(ui: &mut Ui, max_width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let available = ui.available_width();
    let width = available.min(max_width);
    let pad = ((available - width) * 0.5).max(0.0);

    ui.horizontal(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_width(width);
            add(ui)
        })
        .inner
    })
    .inner
}

pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::ZERO, t::BORDER);
}

pub fn brand_mark(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(size * 0.28), t::PRIMARY);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "LA",
        FontId::proportional((size * 0.4).max(10.0)),
        t::ON_PRIMARY,
    );
}

pub fn chip(ui: &mut Ui, text: &str, dot: Option<Color32>) {
    let color = dot.unwrap_or(t::MUTED);
    let fill_alpha = if dot.is_some() { 22 } else { 12 };
    let border_alpha = if dot.is_some() { 90 } else { 55 };

    egui::Frame::none()
        .fill(tint(color, fill_alpha))
        .stroke(Stroke::new(1.0_f32, tint(color, border_alpha)))
        .rounding(Rounding::same(999.0))
        .inner_margin(Margin::symmetric(10.0, 5.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(c) = dot {
                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 3.0, c);
                }
                ui.label(
                    RichText::new(text)
                        .size(t::FONT_CAPTION)
                        .color(if dot.is_some() { t::TEXT } else { t::MUTED }),
                );
            });
        });
}

pub fn status_badge(ui: &mut Ui, label: &str, color: Color32, spinner: bool) {
    egui::Frame::none()
        .fill(tint(color, 22))
        .stroke(Stroke::new(1.0_f32, tint(color, 90)))
        .rounding(Rounding::same(999.0))
        .inner_margin(Margin::symmetric(10.0, 5.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if spinner {
                    ui.add(egui::Spinner::new().size(12.0).color(color));
                } else {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.0, color);
                }
                ui.label(RichText::new(label).size(t::FONT_CAPTION).color(t::TEXT));
            });
        });
}

pub fn stat_card(ui: &mut Ui, label: &str, value: &str, accent: Color32, sub: &str) {
    card_ui(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new(label).size(t::FONT_CAPTION).color(t::MUTED));
        ui.label(
            RichText::new(value)
                .size(t::FONT_STAT)
                .strong()
                .color(accent),
        );
        ui.label(RichText::new(sub).size(t::FONT_CAPTION).color(t::MUTED));
    });
}

pub fn progress(ui: &mut Ui, fraction: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(4.0), t::SURFACE);

    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let filled =
            egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height()));
        let color = if fraction >= 1.0 {
            t::SUCCESS
        } else {
            t::PRIMARY_HOVER
        };
        painter.rect_filled(filled, Rounding::same(4.0), color);
    }
}

pub fn input(ui: &mut Ui, value: &mut String, hint: &str, error: Option<&str>) -> Response {
    input_sized(ui, value, hint, error, ui.available_width())
}

pub fn input_sized(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    error: Option<&str>,
    width: f32,
) -> Response {
    text_input_sized(ui, value, hint, error, width, true)
}

/// Campo só de leitura (ex.: caminho do PDF escolhido no seletor nativo).
pub fn readonly_sized(
    ui: &mut Ui,
    value: &str,
    hint: &str,
    error: Option<&str>,
    width: f32,
) -> Response {
    let mut text = value.to_string();
    text_input_sized(ui, &mut text, hint, error, width, false)
}

fn text_input_sized(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    error: Option<&str>,
    width: f32,
    editable: bool,
) -> Response {
    let danger = error.is_some();
    let border = if danger {
        Stroke::new(2.0_f32, t::DANGER)
    } else {
        Stroke::new(1.0_f32, t::BORDER)
    };

    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.extreme_bg_color = t::SURFACE;
        v.selection.bg_fill = tint(t::PRIMARY, 90);
        v.selection.stroke = Stroke::new(2.0_f32, if danger { t::DANGER } else { t::PRIMARY });
        v.widgets.inactive.bg_stroke = border;
        v.widgets.hovered.bg_stroke = if danger {
            Stroke::new(2.0_f32, t::DANGER)
        } else {
            Stroke::new(1.0_f32, tint(t::PRIMARY, 180))
        };
        v.widgets.active.bg_stroke = v.selection.stroke;
        v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, t::TEXT);

        ui.add(
            egui::TextEdit::singleline(value)
                .hint_text(RichText::new(hint).size(t::FONT_BODY).color(t::MUTED))
                .desired_width(width.max(60.0))
                .margin(Margin::symmetric(10.0, 9.0))
                .interactive(editable),
        )
    })
    .inner
}

pub fn text_area(
    ui: &mut Ui,
    value: &mut String,
    rows: usize,
    hint: &str,
    error: Option<&str>,
) -> Response {
    let danger = error.is_some();

    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.extreme_bg_color = t::SURFACE;
        v.selection.bg_fill = tint(t::PRIMARY, 90);
        v.selection.stroke = Stroke::new(2.0_f32, if danger { t::DANGER } else { t::PRIMARY });
        v.widgets.inactive.bg_stroke = if danger {
            Stroke::new(2.0_f32, t::DANGER)
        } else {
            Stroke::new(1.0_f32, t::BORDER)
        };
        v.widgets.hovered.bg_stroke = if danger {
            Stroke::new(2.0_f32, t::DANGER)
        } else {
            Stroke::new(1.0_f32, tint(t::PRIMARY, 180))
        };
        v.widgets.active.bg_stroke = v.selection.stroke;

        ui.add(
            egui::TextEdit::multiline(value)
                .desired_rows(rows)
                .desired_width(f32::INFINITY)
                .hint_text(RichText::new(hint).size(t::FONT_BODY).color(t::MUTED))
                .margin(Margin::symmetric(10.0, 9.0)),
        )
    })
    .inner
}

pub fn field(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    placeholder: &str,
    error: Option<&str>,
    required: bool,
) {
    field_sized(
        ui,
        label,
        value,
        placeholder,
        error,
        required,
        ui.available_width(),
    );
}

pub fn field_sized(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    placeholder: &str,
    error: Option<&str>,
    required: bool,
    width: f32,
) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.label(RichText::new(label).size(t::FONT_CAPTION).color(t::MUTED));
            if required {
                ui.label(RichText::new("*").size(t::FONT_CAPTION).color(t::DANGER));
            }
        });
        let _ = input_sized(ui, value, placeholder, error, width);
        if let Some(err) = error {
            ui.label(RichText::new(err).size(t::FONT_CAPTION).color(t::DANGER));
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    button(ui, text, Kind::Primary, enabled, t::CONTROL_H, 104.0)
}

pub fn secondary_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    button(ui, text, Kind::Secondary, enabled, t::CONTROL_H, 104.0)
}

pub fn danger_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    button(ui, text, Kind::Danger, enabled, t::CONTROL_H, 104.0)
}

pub fn ghost_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    button(ui, text, Kind::Ghost, enabled, t::CONTROL_H, 88.0)
}

pub fn ghost_button_small(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    button(ui, text, Kind::Ghost, enabled, 36.0, 64.0)
}

fn button(
    ui: &mut Ui,
    text: &str,
    kind: Kind,
    enabled: bool,
    height: f32,
    min_width: f32,
) -> Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::proportional(t::FONT_BODY),
        Color32::PLACEHOLDER,
    );
    let width = (galley.size().x + 32.0).max(min_width);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );

    let (bg, border, fg) = if !enabled {
        (t::SURFACE, t::BORDER, tint(t::MUTED, 160))
    } else {
        let base = match kind {
            Kind::Primary => (t::PRIMARY, t::PRIMARY, t::ON_PRIMARY),
            Kind::Secondary => (t::CARD, t::BORDER, t::TEXT),
            Kind::Danger => (tint(t::DANGER, 22), tint(t::DANGER, 140), t::DANGER),
            Kind::Ghost => (Color32::TRANSPARENT, Color32::TRANSPARENT, t::MUTED),
        };
        let hover = match kind {
            Kind::Primary => (t::PRIMARY_HOVER, t::PRIMARY_HOVER, t::ON_PRIMARY),
            Kind::Secondary => (t::SURFACE, tint(t::PRIMARY, 170), t::TEXT),
            Kind::Danger => (tint(t::DANGER, 42), t::DANGER, t::DANGER),
            Kind::Ghost => (t::CARD, t::BORDER, t::TEXT),
        };
        let active = match kind {
            Kind::Primary => (t::PRIMARY, t::PRIMARY, t::ON_PRIMARY),
            Kind::Secondary => (t::SURFACE, t::PRIMARY, t::TEXT),
            Kind::Danger => (tint(t::DANGER, 58), t::DANGER, t::DANGER),
            Kind::Ghost => (t::CARD, t::BORDER, t::TEXT),
        };

        if resp.is_pointer_button_down_on() {
            active
        } else if resp.hovered() {
            hover
        } else {
            base
        }
    };

    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, Rounding::same(t::RADIUS_CONTROL), bg);
    }
    if border != Color32::TRANSPARENT {
        painter.rect_stroke(
            rect.shrink(0.5),
            Rounding::same(t::RADIUS_CONTROL),
            Stroke::new(1.0_f32, border),
        );
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            Rounding::same(t::RADIUS_CONTROL + 2.0),
            Stroke::new(2.0_f32, t::FOCUS),
        );
    }
    painter.galley(rect.center() - galley.size() * 0.5, galley, fg);

    if enabled {
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    } else if resp.contains_pointer() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
    }

    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, text));
    resp
}

/// Interruptor com label; devolve a resposta (clique ou Espaço/Enter com foco).
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::proportional(t::FONT_BODY),
        Color32::PLACEHOLDER,
    );
    let width = 44.0 + 10.0 + galley.size().x;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::click());

    if resp.clicked() {
        *on = !*on;
    }

    let on_t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let track = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 1.0, rect.center().y - 11.0),
        Vec2::new(42.0, 22.0),
    );
    let painter = ui.painter();
    painter.rect(
        track,
        Rounding::same(11.0),
        if *on { t::PRIMARY } else { t::SURFACE },
        Stroke::new(1.0_f32, if *on { t::PRIMARY } else { t::BORDER }),
    );
    let knob_x = egui::lerp((track.left() + 11.0)..=(track.right() - 11.0), on_t);
    painter.circle_filled(
        egui::pos2(knob_x, track.center().y),
        7.5,
        if *on { t::ON_PRIMARY } else { t::MUTED },
    );
    painter.galley(
        egui::pos2(
            track.right() + 10.0,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        t::TEXT,
    );

    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            Rounding::same(8.0),
            Stroke::new(2.0_f32, t::FOCUS),
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *on, label));
    resp
}

// ── Workspace: frames densos ────────────────────────────────────────────────

/// Frame da barra superior.
pub fn top_bar_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(t::SURFACE)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .inner_margin(Margin::symmetric(14.0, 9.0))
}

/// Frame dos painéis laterais (barra lateral e inspetor).
pub fn side_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(t::SURFACE)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .inner_margin(Margin::symmetric(12.0, 10.0))
}

/// Etiqueta de grupo em maiúsculas, micro e cinzento.
pub fn group_label(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .size(t::FONT_MICRO)
            .strong()
            .color(t::MUTED),
    );
    ui.add_space(4.0);
}

/// Item de navegação da barra lateral, com badge opcional à direita.
pub fn nav_item(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    badge: Option<usize>,
    badge_color: Color32,
) -> Response {
    let height = 30.0;
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovering = resp.hovered();

    let fill = if selected {
        tint(t::PRIMARY, 36)
    } else if hovering {
        tint(t::PRIMARY, 16)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, Rounding::same(t::RADIUS_ROW), fill);
    }
    if selected {
        let accent = egui::Rect::from_min_size(rect.min, Vec2::new(3.0, height));
        painter.rect_filled(accent, Rounding::ZERO, t::PRIMARY);
    }

    let text_color = if selected || hovering {
        t::TEXT
    } else {
        t::MUTED
    };
    painter.text(
        egui::pos2(rect.min.x + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(t::FONT_DENSE),
        text_color,
    );

    if let Some(count) = badge {
        let badge_text = count.to_string();
        let galley = painter.layout_no_wrap(
            badge_text.clone(),
            FontId::proportional(t::FONT_MICRO),
            text_color,
        );
        let badge_rect = egui::Rect::from_center_size(
            egui::pos2(rect.max.x - 16.0, rect.center().y),
            galley.size() + egui::vec2(12.0, 6.0),
        );
        painter.rect_filled(
            badge_rect,
            Rounding::same(999.0),
            if selected {
                tint(badge_color, 60)
            } else {
                tint(badge_color, 26)
            },
        );
        painter.galley(
            badge_rect.center() - galley.size() * 0.5,
            galley,
            if selected {
                t::TEXT
            } else {
                tint(text_color, 220)
            },
        );
    }

    if hovering {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, selected, label));
    resp
}

/// Item de filtro: ponto de cor, etiqueta e contagem.
pub fn filter_item(
    ui: &mut Ui,
    label: &str,
    count: usize,
    dot: Color32,
    selected: bool,
) -> Response {
    let height = 26.0;
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovering = resp.hovered();

    let fill = if selected {
        tint(t::PRIMARY, 30)
    } else if hovering {
        tint(t::PRIMARY, 14)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, Rounding::same(t::RADIUS_ROW), fill);
    }
    painter.circle_filled(
        egui::pos2(rect.min.x + 12.0, rect.center().y),
        3.5,
        if selected { dot } else { tint(dot, 180) },
    );
    painter.text(
        egui::pos2(rect.min.x + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(t::FONT_DENSE),
        if selected { t::TEXT } else { t::MUTED },
    );
    painter.text(
        egui::pos2(rect.max.x - 12.0, rect.center().y),
        Align2::RIGHT_CENTER,
        count.to_string(),
        FontId::proportional(t::FONT_MICRO),
        t::MUTED,
    );

    if hovering {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

// Colunas fixas da fila (a linha do título absorve o resto).
const COL_COMPANY: f32 = 148.0;
const COL_LOCATION: f32 = 118.0;
const COL_BADGE: f32 = 108.0;
const COL_DURATION: f32 = 62.0;

/// Linha densa da fila: título | empresa | local | badges de estado | duração.
pub fn queue_row(
    ui: &mut Ui,
    selected: bool,
    title: &str,
    company: &str,
    location: &str,
    status: &str,
    status_color: Color32,
    duration: &str,
) -> Response {
    let height = t::ROW_H;
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovering = resp.hovered();

    let fill = if selected {
        tint(t::PRIMARY, 30)
    } else if hovering {
        tint(t::PRIMARY, 14)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, Rounding::same(t::RADIUS_ROW), fill);
    }
    if selected {
        let accent = egui::Rect::from_min_size(rect.min, Vec2::new(3.0, height));
        painter.rect_filled(accent, Rounding::ZERO, t::PRIMARY);
    }
    // Linha separadora, muito subtil.
    painter.rect_filled(
        egui::Rect::from_min_size(
            egui::pos2(rect.min.x, rect.max.y - 1.0),
            Vec2::new(width, 1.0),
        ),
        Rounding::ZERO,
        tint(t::BORDER, 160),
    );

    let pad = 10.0;
    let title_w =
        (width - pad * 2.0 - COL_COMPANY - COL_LOCATION - COL_BADGE - COL_DURATION).max(40.0);
    let x = rect.min.x + pad;
    let y = rect.center().y;

    let font = FontId::proportional(t::FONT_DENSE);
    painter.text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        templates::truncate(title, (title_w / 6.2) as usize),
        font.clone(),
        t::TEXT,
    );
    let mut cx = x + title_w + 12.0;
    painter.text(
        egui::pos2(cx, y),
        Align2::LEFT_CENTER,
        templates::truncate(company, (COL_COMPANY / 6.2) as usize),
        font.clone(),
        t::MUTED,
    );
    cx += COL_COMPANY;
    painter.text(
        egui::pos2(cx, y),
        Align2::LEFT_CENTER,
        templates::truncate(location, (COL_LOCATION / 6.2) as usize),
        font.clone(),
        t::MUTED,
    );
    cx += COL_LOCATION + 8.0;

    // Badge de estado: ponto + texto dentro de pastilha tingida.
    let galley = painter.layout_no_wrap(
        status.to_string(),
        FontId::proportional(t::FONT_MICRO),
        t::TEXT,
    );
    let badge_w = (galley.size().x + 22.0).min(COL_BADGE);
    let badge_rect = egui::Rect::from_min_size(
        egui::pos2(cx, rect.min.y + (height - 20.0) / 2.0),
        Vec2::new(badge_w, 20.0),
    );
    painter.rect_filled(badge_rect, Rounding::same(999.0), tint(status_color, 24));
    painter.circle_filled(
        egui::pos2(badge_rect.min.x + 10.0, badge_rect.center().y),
        3.0,
        status_color,
    );
    painter.galley(
        egui::pos2(
            badge_rect.min.x + 17.0,
            badge_rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        t::TEXT,
    );

    painter.text(
        egui::pos2(rect.max.x - pad, y),
        Align2::RIGHT_CENTER,
        duration,
        FontId::proportional(t::FONT_MICRO),
        t::MUTED,
    );

    if hovering {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, selected, title));
    resp
}

/// Cabeçalho de colunas da fila (alinhado com [`queue_row`]).
pub fn queue_header(ui: &mut Ui) {
    let width = ui.available_width();
    let height = 24.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    let pad = 10.0;
    let title_w =
        (width - pad * 2.0 - COL_COMPANY - COL_LOCATION - COL_BADGE - COL_DURATION).max(40.0);
    let y = rect.center().y;
    let font = FontId::proportional(t::FONT_MICRO);
    let color = tint(t::MUTED, 200);

    painter.text(
        egui::pos2(rect.min.x + pad, y),
        Align2::LEFT_CENTER,
        "VAGA",
        font.clone(),
        color,
    );
    painter.text(
        egui::pos2(rect.min.x + pad + title_w + 12.0, y),
        Align2::LEFT_CENTER,
        "EMPRESA",
        font.clone(),
        color,
    );
    painter.text(
        egui::pos2(rect.min.x + pad + title_w + COL_COMPANY + 12.0, y),
        Align2::LEFT_CENTER,
        "LOCAL",
        font.clone(),
        color,
    );
    painter.text(
        egui::pos2(
            rect.min.x + pad + title_w + COL_COMPANY + COL_LOCATION + 20.0,
            y,
        ),
        Align2::LEFT_CENTER,
        "ESTADO",
        font.clone(),
        color,
    );
    painter.text(
        egui::pos2(rect.max.x - pad, y),
        Align2::RIGHT_CENTER,
        "DURAÇÃO",
        font,
        color,
    );
}

/// Pastilha de atalho de teclado (ex.: `J/K`).
pub fn kbd(ui: &mut Ui, text: &str) {
    egui::Frame::none()
        .fill(t::CARD)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(4.0))
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .monospace()
                    .size(t::FONT_MICRO)
                    .color(t::MUTED),
            );
        });
}

/// Pastilha clicável de variável de template (ex.: `{{first_name}}`).
pub fn pill(ui: &mut Ui, text: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        FontId::proportional(t::FONT_MICRO),
        t::TEXT,
    );
    let size = galley.size() + egui::vec2(16.0, 8.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovering = resp.hovered();
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        Rounding::same(999.0),
        if hovering {
            tint(t::PRIMARY, 46)
        } else {
            tint(t::PRIMARY, 22)
        },
    );
    painter.rect_stroke(
        rect,
        Rounding::same(999.0),
        Stroke::new(1.0_f32, tint(t::PRIMARY, if hovering { 170 } else { 110 })),
    );
    painter.galley(rect.center() - galley.size() * 0.5, galley, t::TEXT);
    if hovering {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Contador de ritmo: usado / limite + barra fina.
pub fn rate_counter(ui: &mut Ui, used: u32, limit: u32) {
    let rate = queue::RateLimit::new(used, limit);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(crate::i18n::l("Enviadas hoje", "Sent today"))
                .size(t::FONT_MICRO)
                .color(t::MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("/ {}", rate.limit))
                    .size(t::FONT_MICRO)
                    .color(t::MUTED),
            );
            ui.label(
                RichText::new(rate.used.to_string())
                    .size(t::FONT_NUM)
                    .strong()
                    .color(rate.color()),
            );
        });
    });
    ui.add_space(4.0);
    progress_h(ui, rate.fraction(), 6.0);
}

/// Barra de progresso fina (altura configurável).
pub fn progress_h(ui: &mut Ui, fraction: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(height / 2.0), t::SURFACE);
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let filled =
            egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, height));
        let color = if fraction >= 1.0 {
            t::SUCCESS
        } else {
            t::PRIMARY_HOVER
        };
        painter.rect_filled(filled, Rounding::same(height / 2.0), color);
    }
}

/// Campo numérico compacto (altura de linha densa).
pub fn num_input(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.extreme_bg_color = t::SURFACE;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, t::BORDER);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, tint(t::PRIMARY, 170));
        v.widgets.active.bg_stroke = Stroke::new(1.0_f32, t::PRIMARY);
        v.selection.bg_fill = tint(t::PRIMARY, 90);
        ui.add(
            egui::TextEdit::singleline(value)
                .hint_text(RichText::new(hint).size(t::FONT_DENSE).color(t::MUTED))
                .desired_width(width.max(40.0))
                .margin(Margin::symmetric(8.0, 5.0)),
        )
    })
    .inner
}
