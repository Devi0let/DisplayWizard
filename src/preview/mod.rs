//! The monitor-arrangement drawing: a thumbnail on every profile row, and a bigger,
//! clickable version inside the editor.
//!
//! Both views show displays enabled in the profile. Saved or cached geometry lets us
//! position those displays even when Windows is not currently driving them.

use egui::{pos2, vec2, Align, Align2, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};

use crate::config::{Config, Profile};
use crate::display::Monitor;
use crate::i18n::tr;
use crate::theme::Theme;

mod coordinates;
#[cfg(test)]
mod tests;

pub(crate) use coordinates::coordinate_fields_width;
use coordinates::pixel_coordinates;
pub use coordinates::{coordinate_fields, CoordinateFields};

#[derive(Clone, Copy)]
struct Projection {
    scale: f32,
    offset: egui::Vec2,
}

impl Projection {
    fn fit(area: Rect, boxes: impl Iterator<Item = Rect>) -> Option<Self> {
        let bounds = boxes.reduce(|a, b| a.union(b))?;
        if !bounds.is_positive() || !area.is_positive() {
            return None;
        }
        let scale = (area.width() / bounds.width()).min(area.height() / bounds.height());
        Some(Self {
            scale,
            offset: area.center() - bounds.center() * scale,
        })
    }

    fn point(&self, point: Pos2) -> Pos2 {
        point * self.scale + self.offset
    }

    fn rect(&self, rect: Rect) -> Rect {
        Rect::from_min_max(self.point(rect.min), self.point(rect.max))
    }
}

/// Small thumbnail of the displays the profile turns on.
pub fn thumbnail(
    painter: &Painter,
    area: Rect,
    monitors: &[Monitor],
    config: &Config,
    theme: &Theme,
    profile: &Profile,
) {
    let mut screens: Vec<_> = profile
        .monitors
        .iter()
        .map(|setting| {
            let desktop = setting
                .geometry()
                .or_else(|| {
                    let live = crate::display::resolve(monitors, &setting.id)?;
                    live.geometry.or(live.db_geometry)
                })
                .or_else(|| config.last_geometry(&setting.id))
                .filter(|g| g.width > 0 && g.height > 0)
                .map_or(Rect::NOTHING, |g| {
                    Rect::from_min_size(
                        pos2(g.x as f32, g.y as f32),
                        vec2(g.width as f32, g.height as f32),
                    )
                });
            (desktop, setting.hdr == Some(true))
        })
        .collect();
    let mut next_x = screens
        .iter()
        .map(|(desktop, _)| desktop.max.x)
        .fold(0., f32::max);
    for (desktop, _) in &mut screens {
        if !desktop.is_positive() {
            *desktop = Rect::from_min_size(pos2(next_x, 0.), vec2(1920., 1080.));
            next_x = desktop.max.x;
        }
    }
    let Some(project) = Projection::fit(area, screens.iter().map(|(rect, _)| *rect)) else {
        return;
    };
    for (desktop, hdr) in screens {
        let rect = project.rect(desktop).shrink(0.75);
        if rect.width() < 1.0 || rect.height() < 1.0 {
            continue;
        }
        painter.rect_filled(rect, 1.5, if hdr { theme.hdr } else { theme.accent });
        if hdr {
            let size = (rect.width() / 2.3).min(rect.height() * 0.8).min(12.);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "HDR",
                FontId::proportional(size),
                theme.on_hdr,
            );
        }
    }
}

pub struct ArrangementScreen<'a> {
    pub monitor: &'a Monitor,
    pub desktop: Rect,
    pub enabled: bool,
    pub refresh_hz: Option<u32>,
    pub hdr: Option<bool>,
}

pub struct ArrangementDrag {
    widget: egui::Id,
    start_pointer: Pos2,
    start_rect: Rect,
    projection: Projection,
}

pub fn editor_label(monitor: &Monitor, index: usize, enabled: bool) -> String {
    if enabled && monitor.active {
        format!("{}  {}", display_number(monitor, index), monitor.name)
    } else {
        monitor.name.clone()
    }
}

pub fn arrangement(
    ui: &mut Ui,
    screens: &[ArrangementScreen<'_>],
    selected: Option<&str>,
    primary: Option<(&str, Pos2)>,
    drag: &mut Option<ArrangementDrag>,
    theme: &Theme,
) -> (Option<usize>, Option<(usize, Rect)>) {
    let height = (ui.available_width() * 0.27).clamp(176., 264.);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let canvas = ui.painter().with_clip_rect(area);
    canvas.rect_filled(area, 8., theme.control);
    // Keep the full list's indices so clicks and moves still refer to the same display rows.
    let enabled = screens
        .iter()
        .enumerate()
        .filter(|(_, screen)| screen.enabled);
    let Some(fit) = Projection::fit(area.shrink(18.), enabled.clone().map(|(_, s)| s.desktop))
    else {
        *drag = None;
        canvas.text(
            area.center(),
            Align2::CENTER_CENTER,
            tr(
                "No enabled displays to arrange",
                "Нет включённых экранов для размещения",
            ),
            FontId::proportional(13.),
            theme.text_secondary,
        );
        return (None, None);
    };

    let mut clicked = None;
    let mut moving = None;
    let mut committed = None;
    let mut hovered = None;
    let (pointer_down, press_origin) =
        ui.input(|i| (i.pointer.primary_down(), i.pointer.press_origin()));

    for (index, screen) in enabled.clone() {
        let projection = drag.as_ref().map_or(&fit, |d| &d.projection);
        let widget = ui.id().with(&screen.monitor.id);
        let hit = ui.interact(
            projection.rect(screen.desktop).shrink(1.),
            widget,
            Sense::click_and_drag(),
        );
        if hit.hovered() {
            hovered = Some(index);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        let started = hit.drag_started_by(egui::PointerButton::Primary);
        if hit.clicked() || started {
            clicked = Some(index);
        }
        if let Some(start_pointer) = press_origin.filter(|_| started) {
            *drag = Some(ArrangementDrag {
                widget,
                start_pointer,
                start_rect: screen.desktop,
                projection: fit,
            });
        }
        let Some(active) = drag.as_ref().filter(|d| d.widget == widget) else {
            continue;
        };
        let Some(pointer) = hit.interact_pointer_pos() else {
            continue;
        };
        let scale = active.projection.scale;
        let offset = (pointer - active.start_pointer) / scale;
        let raw = active
            .start_rect
            .translate(vec2(offset.x.round(), offset.y.round()));
        let neighbors: Vec<_> = enabled
            .clone()
            .filter(|(other, _)| *other != index)
            .map(|(_, s)| s.desktop)
            .collect();
        let (desktop, seam) = snap(raw, &neighbors, 14. / scale);
        let blocked = overlaps(desktop, &neighbors);
        if hit.drag_stopped_by(egui::PointerButton::Primary) {
            if !blocked && desktop != active.start_rect {
                committed = Some((index, desktop));
                moving = Some((index, desktop, seam, false));
            }
        } else if pointer_down && hit.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            moving = Some((index, desktop, seam, blocked));
        }
    }

    let projection = drag.as_ref().map_or(&fit, |d| &d.projection);
    let highlighted = clicked.map(|i| screens[i].monitor.id.as_str()).or(selected);
    let primary_id = primary.map(|(id, _)| id);
    let origin = primary.map_or(Pos2::ZERO, |(id, start)| {
        moving
            .filter(|(i, _, _, _)| screens[*i].monitor.id == id)
            .map_or(start, |(_, rect, _, _)| rect.min)
    });

    // Paint the moving screen above the stationary ones without changing their hit regions.
    for (index, screen) in enabled.clone() {
        if moving.is_none_or(|(i, _, _, _)| i != index) {
            paint_screen(
                &canvas,
                projection.rect(screen.desktop),
                screen,
                &editor_label(screen.monitor, index, true),
                &coordinates(screen.desktop.min, origin),
                ScreenStyle {
                    primary: primary_id == Some(screen.monitor.id.as_str()),
                    highlighted: highlighted == Some(screen.monitor.id.as_str())
                        || hovered == Some(index),
                    blocked: false,
                },
                theme,
            );
        }
    }
    if let Some((index, desktop, seam, blocked)) = moving {
        let screen = &screens[index];
        paint_screen(
            &canvas,
            projection.rect(desktop),
            screen,
            &editor_label(screen.monitor, index, true),
            &coordinates(desktop.min, origin),
            ScreenStyle {
                primary: primary_id == Some(screen.monitor.id.as_str()),
                highlighted: true,
                blocked,
            },
            theme,
        );
        if let Some((start, end)) = seam {
            canvas.line_segment(
                [projection.point(start), projection.point(end)],
                Stroke::new(2., theme.accent),
            );
        }
    }

    ui.label(
        egui::RichText::new(tr(
            "Drag an enabled display to snap it to a neighboring edge.",
            "Перетащите включённый экран к краю соседнего, чтобы их состыковать.",
        ))
        .size(12.)
        .color(theme.text_secondary),
    );
    if !pointer_down || moving.is_none() {
        *drag = None;
    }
    (clicked, committed)
}

fn coordinates(point: Pos2, origin: Pos2) -> String {
    let [x, y] = pixel_coordinates(point, origin);
    format!("X {x}  Y {y}")
}

struct ScreenStyle {
    primary: bool,
    highlighted: bool,
    blocked: bool,
}

fn paint_screen(
    painter: &Painter,
    rect: Rect,
    screen: &ArrangementScreen<'_>,
    label: &str,
    coordinates: &str,
    style: ScreenStyle,
    theme: &Theme,
) {
    let ScreenStyle {
        primary,
        highlighted,
        blocked,
    } = style;
    let rect = rect.shrink(1.);
    let (fill, border) = if highlighted {
        (theme.accent.gamma_multiply(0.32), theme.accent)
    } else {
        (
            theme.accent.gamma_multiply(0.13),
            theme.accent.gamma_multiply(0.48),
        )
    };
    let text = theme.text;
    let border = if blocked { theme.danger } else { border };
    painter.rect(
        rect,
        6.,
        fill,
        Stroke::new(if highlighted { 1.5 } else { 1. }, border),
        StrokeKind::Inside,
    );
    let clip = painter.with_clip_rect(rect.shrink(4.));
    let text_width = (rect.width() - 12.).max(0.);
    let mut title = egui::text::LayoutJob::simple_singleline(
        label.to_owned(),
        crate::theme::strong_font(13.),
        text,
    );
    title.wrap.max_width = text_width;
    title.wrap.max_rows = 1;
    let title = clip.layout_job(title);
    let details = (text_width >= 62. && rect.height() >= 38.).then(|| {
        let mut job = egui::text::LayoutJob::simple(
            screen_details(screen),
            FontId::proportional(11.),
            text,
            text_width,
        );
        job.halign = Align::Center;
        job.wrap.max_rows = if rect.height() >= 74. { 2 } else { 1 };
        clip.layout_job(job)
    });
    let coordinates = (text_width >= 96. && rect.height() >= 55.)
        .then(|| clip.layout_no_wrap(coordinates.to_owned(), FontId::monospace(11.), text));
    let rows = [Some(title), details, coordinates];
    let gap = 2.;
    let height = rows
        .iter()
        .flatten()
        .map(|row| row.size().y + gap)
        .sum::<f32>()
        - gap;
    let mut top = rect.center().y - height / 2.;
    for row in rows.into_iter().flatten() {
        let position = pos2(rect.center().x - row.rect.center().x, top - row.rect.top());
        top += row.size().y + gap;
        clip.galley(position, row, text);
    }
    if primary {
        clip.text(
            rect.right_top() + vec2(-8., 5.),
            Align2::RIGHT_TOP,
            "*",
            crate::theme::strong_font(18.),
            text,
        );
    }
}

fn screen_details(screen: &ArrangementScreen<'_>) -> String {
    let width = screen.desktop.width().round() as u32;
    let height = screen.desktop.height().round() as u32;
    let refresh = match (screen.refresh_hz, screen.monitor.refresh_hz) {
        (Some(hz), _) => format!("{hz} Hz"),
        (None, Some(hz)) => format!("{} ({hz} Hz)", tr("auto", "авто")),
        (None, None) => tr("Refresh auto", "Частота авто").into(),
    };
    let hdr = match screen.hdr {
        Some(true) => Some(tr("HDR On", "HDR Вкл.")),
        Some(false) => Some(tr("HDR Off", "HDR Выкл.")),
        None => screen
            .monitor
            .hdr_setting()
            .map(|_| tr("HDR Auto", "HDR Авто")),
    };
    let mut details = format!("{width}×{height} · {refresh}");
    if let Some(hdr) = hdr {
        details.push_str(" · ");
        details.push_str(hdr);
    }
    details
}

fn overlaps(rect: Rect, neighbors: &[Rect]) -> bool {
    neighbors
        .iter()
        .any(|other| rect.intersect(*other).is_positive())
}

fn snap(rect: Rect, neighbors: &[Rect], distance: f32) -> (Rect, Option<(Pos2, Pos2)>) {
    let mut best = None;
    for &other in neighbors {
        let top = vec2(0., other.min.y - rect.min.y);
        let bottom = vec2(0., other.max.y - rect.max.y);
        let left = vec2(other.min.x - rect.min.x, 0.);
        let right = vec2(other.max.x - rect.max.x, 0.);
        let edges = [
            (vec2(other.min.x - rect.max.x, 0.), [top, bottom], true),
            (vec2(other.max.x - rect.min.x, 0.), [top, bottom], true),
            (vec2(0., other.min.y - rect.max.y), [left, right], false),
            (vec2(0., other.max.y - rect.min.y), [left, right], false),
        ];
        for (offset, alignment, vertical) in edges {
            let gap = offset.length();
            if gap > distance {
                continue;
            }
            for cross in alignment.into_iter().chain([egui::Vec2::ZERO]) {
                let alignment_gap = cross.length();
                if alignment_gap > distance {
                    continue;
                }
                let snapped = rect.translate(offset + cross);
                let seam = snapped.intersect(other);
                if (vertical && seam.height() <= 0.)
                    || (!vertical && seam.width() <= 0.)
                    || overlaps(snapped, neighbors)
                {
                    continue;
                }
                // Prefer the closest edge, then align the ends if they are also nearby.
                let cost = (
                    gap,
                    cross == egui::Vec2::ZERO && !alignment.contains(&cross),
                    alignment_gap,
                );
                if best.as_ref().is_none_or(|(score, _, _)| cost < *score) {
                    best = Some((cost, snapped, (seam.min, seam.max)));
                }
            }
        }
    }
    best.map_or((rect, None), |(_, rect, seam)| (rect, Some(seam)))
}

/// The number Windows itself shows for a display, taken from its GDI device name.
pub fn display_number(monitor: &Monitor, fallback_index: usize) -> String {
    monitor
        .gdi_name
        .as_deref()
        .and_then(|name| {
            name.rsplit(|c: char| !c.is_ascii_digit())
                .find(|part| !part.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| (fallback_index + 1).to_string())
}
