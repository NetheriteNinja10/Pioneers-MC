//! Colours and small widget constructors.

use fltk::button::{Button, CheckButton};
use fltk::enums::{Align, Color, FrameType};
use fltk::frame::Frame;
use fltk::input::{Input, SecretInput};
use fltk::menu::Choice;
use fltk::prelude::*;

pub const BASE: (u8, u8, u8) = (18, 20, 24);
pub const PANEL: (u8, u8, u8) = (27, 30, 36);

pub fn rgb(c: (u8, u8, u8)) -> Color {
    Color::from_rgb(c.0, c.1, c.2)
}
pub fn field() -> Color {
    Color::from_rgb(40, 44, 53)
}
pub fn control() -> Color {
    Color::from_rgb(52, 58, 70)
}
pub fn accent() -> Color {
    Color::from_rgb(55, 138, 87)
}
pub fn danger() -> Color {
    Color::from_rgb(142, 58, 62)
}
pub fn text() -> Color {
    Color::from_rgb(232, 234, 238)
}
pub fn muted() -> Color {
    Color::from_rgb(160, 167, 178)
}
pub fn selection() -> Color {
    Color::from_rgb(53, 94, 72)
}

/// '@' starts a drawing symbol in FLTK labels.
pub fn esc(s: &str) -> String {
    s.replace('@', "@@")
}

pub fn button(label: &str) -> Button {
    let mut b = Button::default();
    b.set_label(&esc(label).replace('&', "&&"));
    b.set_frame(FrameType::FlatBox);
    b.set_color(control());
    b.set_selection_color(selection());
    b.set_label_color(text());
    b.set_label_size(12);
    b.clear_visible_focus();
    b
}

pub fn colored(label: &str, color: Color) -> Button {
    let mut b = button(label);
    b.set_color(color);
    b
}

/// A left-aligned line of text with no box of its own.
pub fn label(txt: &str, size: i32, color: Color) -> Frame {
    let mut f = Frame::default();
    f.set_label(&esc(txt));
    f.set_label_size(size);
    f.set_label_color(color);
    f.set_align(Align::Left | Align::Inside | Align::Clip);
    f
}

pub fn input() -> Input {
    let mut i = Input::default();
    style_input(&mut i);
    i
}

pub fn secret() -> SecretInput {
    let mut i = SecretInput::default();
    style_input(&mut i);
    i
}

fn style_input<I: InputExt + WidgetExt>(i: &mut I) {
    i.set_frame(FrameType::FlatBox);
    i.set_color(field());
    i.set_text_color(text());
    i.set_cursor_color(text());
    i.set_selection_color(selection());
    i.set_text_size(12);
}

pub fn choice() -> Choice {
    let mut c = Choice::default();
    c.set_frame(FrameType::FlatBox);
    c.set_down_frame(FrameType::FlatBox);
    c.set_color(field());
    c.set_selection_color(selection());
    c.set_text_color(text());
    c.set_text_size(12);
    c.clear_visible_focus();
    c
}

/// Fills a choice; `values` are shown literally.
pub fn set_items<S: AsRef<str>>(c: &mut Choice, values: &[S], selected: usize) {
    c.clear();
    for v in values {
        let mut s = v.as_ref().replace('\\', "\\\\").replace('/', "\\/").replace('|', " ").replace('&', "&&");
        if s.starts_with('_') {
            s.insert(0, '\\');
        }
        c.add_choice(&esc(&s));
    }
    if !values.is_empty() {
        c.set_value(selected.min(values.len() - 1) as i32);
    }
}

pub fn check(txt: &str, on: bool) -> CheckButton {
    let mut b = CheckButton::default();
    b.set_label(&esc(txt));
    b.set_label_size(12);
    b.set_label_color(text());
    b.set_selection_color(text());
    b.set_value(on);
    b.clear_visible_focus();
    b
}
