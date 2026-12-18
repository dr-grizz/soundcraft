use crate::localization::text;
use crate::theme::{Tokens, regular};
use egui::{
    Align2, Key, Rect, Sense, Shape, Stroke, Ui,
    accesskit::{Action, ActionData},
    pos2, vec2,
};
use soundcraft_engine::cmd::NoteExpression;

pub(super) fn editor(ui: &mut Ui, edit: &mut NoteExpression, point: &mut usize) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(text("Pitch curve"));
        ui.label(text("Cents above or below the sung note"));
        if ui.button(text("Scoop")).clicked() {
            edit.pitch_cents = [-70, -24, -4, 0, 0, 0, 0, 0, 0];
        }
        if ui.button(text("Fall")).clicked() {
            edit.pitch_cents = [0, 0, 0, 0, 0, 0, -5, -30, -90];
        }
        if ui.button(text("Flat")).clicked() {
            edit.pitch_cents.fill(0);
        }
    });
    let size = vec2(ui.available_width(), (ui.ctx().content_rect().height() * 0.18).clamp(110., 172.));
    let (_, outer) = ui.allocate_space(size);
    let plot = Rect::from_min_max(outer.min + vec2(54., 13.), outer.max - vec2(18., 26.));
    let mut focus = false;
    for (i, cents) in edit.pitch_cents.iter_mut().enumerate() {
        let mid = pos2(plot.left() + plot.width() * i as f32 / 8., plot.center().y);
        let rect = Rect::from_center_size(mid, vec2((plot.width() / 8.).min(34.), plot.height() + 18.));
        let id = ui.scope_id().with(("curve", i));
        let mut r = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical);
        let old = *cents;
        if r.double_clicked() {
            *cents = 0;
        } else if let Some(pos) = r.interact_pointer_pos() {
            *cents = egui::remap_clamp(pos.y, plot.top()..=plot.bottom(), 200.0..=-200.0).round() as i16;
            r.request_focus();
        }
        if r.has_focus() {
            *point = i;
            focus = true;
        }
        *cents = adjust(ui, &r, *cents);
        if old != *cents {
            r.mark_changed();
            *point = i;
        }
        let name = crate::localized_format!("Pitch point {} of 9", i + 1);
        r.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*cents), &name));
        ui.ctx().accesskit_node_builder(id, |n| {
            n.set_min_numeric_value(-200.);
            n.set_max_numeric_value(200.);
            n.set_numeric_value_step(1.);
            n.add_action(Action::Increment);
            n.add_action(Action::Decrement);
            n.add_action(Action::SetValue);
        });
    }
    paint(ui, outer, plot, edit, *point, focus);
    ui.horizontal_wrapped(|ui| {
        let name = crate::localized_format!("Point {} of 9", *point + 1);
        ui.add(egui::Slider::new(&mut edit.pitch_cents[*point], -200..=200).text(name).suffix(text(" cents")));
        ui.label(text("Drag a point or use ↑ ↓. Double-click to zero."));
    });
}

fn adjust(ui: &Ui, response: &egui::Response, cents: i16) -> i16 {
    let id = response.id;
    let focused = response.has_focus();
    if focused {
        ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { vertical_arrows: true, ..Default::default() }));
    }
    ui.input(|input| {
        let mut value = f64::from(cents);
        if focused {
            let step = if input.modifiers.shift { 10. } else { 1. };
            value += step * (input.num_presses(Key::ArrowUp) as f64 - input.num_presses(Key::ArrowDown) as f64);
        }
        value += input.num_accesskit_action_requests(id, Action::Increment) as f64;
        value -= input.num_accesskit_action_requests(id, Action::Decrement) as f64;
        for request in input.accesskit_action_requests(id, Action::SetValue) {
            if let Some(ActionData::NumericValue(v)) = request.data {
                value = v;
            }
        }
        value.clamp(-200., 200.).round() as i16
    })
}

fn paint(ui: &Ui, outer: Rect, plot: Rect, edit: &NoteExpression, point: usize, focus: bool) {
    let p = ui.painter();
    let t = Tokens::current();
    p.rect_filled(outer, 4., t.counter_bg);
    let at = |fraction: f32, cents: f32| pos2(plot.left() + plot.width() * fraction, plot.center().y - plot.height() * cents / 400.);
    for cents in [-200, -100, 0, 100, 200] {
        let start = at(0., cents as f32);
        let stroke = Stroke::new(1., if cents == 0 { t.counter_label } else { t.grid_line });
        p.line_segment([start, at(1., cents as f32)], stroke);
        let name = if cents > 0 { format!("+{cents}") } else { cents.to_string() };
        p.text(start - vec2(12., 0.), Align2::RIGHT_CENTER, name, regular(11.), t.counter_text);
    }
    for i in 0..9 {
        let f = i as f32 / 8.;
        p.line_segment([at(f, 200.), at(f, -200.)], Stroke::new(1., t.grid_line));
        if i % 2 == 0 {
            p.text(at(f, -200.) + vec2(0., 13.), Align2::CENTER_CENTER, format!("{}%", 25 * i / 2), regular(11.), t.counter_text);
        }
    }
    let path = (0..=160)
        .map(|i| {
            let f = f64::from(i) / 160.;
            at(f as f32, edit.pitch_at(f) as f32)
        })
        .collect();
    p.add(Shape::line(path, Stroke::new(2., t.counter_text)));
    for (i, cents) in edit.pitch_cents.iter().enumerate() {
        let center = at(i as f32 / 8., f32::from(*cents));
        if i == point {
            p.circle_filled(center, 5., t.counter_text);
            if focus {
                p.circle_stroke(center, 9., Stroke::new(2., t.counter_text));
            }
        } else {
            p.circle(center, 4., t.counter_bg, Stroke::new(2., t.counter_text));
        }
    }
}
