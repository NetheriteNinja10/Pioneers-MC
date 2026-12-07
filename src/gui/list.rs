//! Two lightweight widgets drawn over the background: a selectable list and the
//! game console. Both draw only what is visible.

use super::theme::*;
use fltk::enums::{Event, Font};
use fltk::image::PngImage;
use fltk::prelude::*;
use fltk::widget::Widget;
use fltk::{app, draw};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

#[derive(Default)]
pub struct Row {
    pub text: String,
    pub sub: String,
    pub icon: Option<PngImage>,
}

const BAR: i32 = 8;

fn scrollbar(x: i32, y: i32, h: i32, content: i64, top: i64) {
    if content <= h as i64 {
        return;
    }
    let thumb = ((h as i64 * h as i64) / content).max(16);
    let pos = top * (h as i64 - thumb) / (content - h as i64).max(1);
    draw::draw_rect_fill(x, y + pos as i32, 3, thumb as i32, control());
}

/// Where a click or drag at `at` on the scrollbar puts the view.
fn from_bar(at: i32, y: i32, h: i32, content: i64) -> i64 {
    let f = ((at - y) as f64 / h.max(1) as f64).clamp(0.0, 1.0);
    (f * (content - h as i64).max(0) as f64) as i64
}

struct ListData {
    rows: Vec<Row>,
    selected: Option<usize>,
    top: i64,
    row_h: i32,
    dragging: bool,
    empty: String,
}

impl ListData {
    fn content(&self) -> i64 {
        self.rows.len() as i64 * self.row_h as i64
    }
    fn clamp(&mut self, h: i32) {
        self.top = self.top.min(self.content() - h as i64).max(0);
    }
}

type Pick = Rc<RefCell<Option<Box<dyn FnMut(usize)>>>>;

#[derive(Clone)]
pub struct List {
    pub w: Widget,
    d: Rc<RefCell<ListData>>,
    pick: Pick,
}

impl List {
    pub fn new(row_h: i32, empty: &str) -> List {
        let d = Rc::new(RefCell::new(ListData { rows: Vec::new(), selected: None, top: 0, row_h, dragging: false, empty: empty.into() }));
        let pick: Pick = Rc::default();
        let mut w = Widget::default();
        let data = d.clone();
        w.draw(move |w| {
            let mut d = data.borrow_mut();
            let (x, y, width, h) = (w.x(), w.y(), w.w(), w.h());
            d.clamp(h);
            draw::push_clip(x, y, width, h);
            if d.rows.is_empty() {
                draw::set_draw_color(muted());
                draw::set_font(Font::Helvetica, 12);
                draw::draw_text(&d.empty, x + 6, y + 16);
            }
            let row_h = d.row_h;
            let first = (d.top / row_h as i64) as usize;
            let selected = d.selected;
            let top = d.top;
            for (n, row) in d.rows.iter_mut().enumerate().skip(first) {
                let ry = y + (n as i64 * row_h as i64 - top) as i32;
                if ry >= y + h {
                    break;
                }
                if selected == Some(n) {
                    draw::draw_rect_fill(x, ry, width - BAR, row_h - 1, selection());
                }
                let mut tx = x + 6;
                if let Some(icon) = row.icon.as_mut() {
                    let side = row_h - 8;
                    icon.draw(tx, ry + 4, side, side);
                    tx += side + 6;
                }
                draw::push_clip(x, ry, width - BAR - 2, row_h);
                draw::set_draw_color(text());
                draw::set_font(Font::Helvetica, 13);
                if row.sub.is_empty() {
                    draw::draw_text(&row.text, tx, ry + row_h / 2 + 5);
                } else {
                    draw::draw_text(&row.text, tx, ry + row_h / 2 - 2);
                    draw::set_draw_color(muted());
                    draw::set_font(Font::Helvetica, 11);
                    draw::draw_text(&row.sub, tx, ry + row_h / 2 + 12);
                }
                draw::pop_clip();
            }
            scrollbar(x + width - 4, y, h, d.content(), d.top);
            draw::pop_clip();
        });
        let (data, picked) = (d.clone(), pick.clone());
        w.handle(move |w, ev| match ev {
            Event::Push => {
                let at = app::event_y();
                let mut chosen = None;
                {
                    let mut d = data.borrow_mut();
                    if app::event_x() >= w.x() + w.w() - BAR && d.content() > w.h() as i64 {
                        d.dragging = true;
                        d.top = from_bar(at, w.y(), w.h(), d.content());
                    } else {
                        let n = ((at - w.y()) as i64 + d.top) / d.row_h as i64;
                        if n >= 0 && (n as usize) < d.rows.len() {
                            d.selected = Some(n as usize);
                            chosen = d.selected;
                        }
                    }
                }
                if let (Some(n), Some(f)) = (chosen, picked.borrow_mut().as_mut()) {
                    f(n);
                }
                app::redraw();
                true
            }
            Event::Drag => {
                let mut d = data.borrow_mut();
                if d.dragging {
                    d.top = from_bar(app::event_y(), w.y(), w.h(), d.content());
                    app::redraw();
                }
                true
            }
            Event::Released => {
                data.borrow_mut().dragging = false;
                true
            }
            Event::MouseWheel => {
                let mut d = data.borrow_mut();
                d.top += app::event_dy_value() as i64 * d.row_h as i64;
                d.clamp(w.h());
                app::redraw();
                true
            }
            Event::Enter | Event::Leave => true,
            _ => false,
        });
        List { w, d, pick }
    }

    pub fn on_pick(&self, f: impl FnMut(usize) + 'static) {
        *self.pick.borrow_mut() = Some(Box::new(f));
    }

    /// Replaces the rows, keeping the scroll position.
    pub fn set(&self, rows: Vec<Row>, selected: Option<usize>) {
        let mut d = self.d.borrow_mut();
        d.selected = selected.filter(|n| *n < rows.len());
        d.rows = rows;
        d.clamp(self.w.h());
        app::redraw();
    }

    pub fn set_empty(&self, txt: &str) {
        self.d.borrow_mut().empty = txt.into();
        app::redraw();
    }

    pub fn selected(&self) -> Option<usize> {
        self.d.borrow().selected
    }

    /// Back to the top (new search results).
    pub fn rewind(&self) {
        self.d.borrow_mut().top = 0;
    }
}

const LINE_H: i32 = 15;
const MAX_LINES: usize = 3000;

struct Log {
    lines: VecDeque<String>,
    /// Display rows scrolled up from the newest; 0 follows the output.
    up: i64,
    cols: usize,
    dragging: bool,
}

fn rows_of(line: &str, cols: usize) -> usize {
    line.chars().count().div_ceil(cols).max(1)
}

impl Log {
    fn total(&self) -> i64 {
        self.lines.iter().map(|l| rows_of(l, self.cols) as i64).sum()
    }
    fn content(&self) -> i64 {
        self.total() * LINE_H as i64
    }
    fn clamp(&mut self, h: i32) {
        let fit = (h / LINE_H) as i64;
        self.up = self.up.min(self.total() - fit).max(0);
    }
}

#[derive(Clone)]
pub struct Console {
    pub w: Widget,
    d: Rc<RefCell<Log>>,
}

impl Console {
    pub fn new() -> Console {
        let d = Rc::new(RefCell::new(Log { lines: VecDeque::new(), up: 0, cols: 80, dragging: false }));
        let mut w = Widget::default();
        let data = d.clone();
        w.draw(move |w| {
            let mut d = data.borrow_mut();
            let (x, y, width, h) = (w.x(), w.y(), w.w(), w.h());
            draw::set_font(Font::Courier, 12);
            let advance = draw::width("MMMMMMMMMM") / 10.0;
            d.cols = (((width - BAR - 4) as f64 / advance.max(1.0)) as usize).max(10);
            d.clamp(h);
            let (cols, total, fit) = (d.cols, d.total(), (h / LINE_H) as i64);
            let shown = total.min(fit);
            draw::push_clip(x, y, width, h);
            draw::set_draw_color(text());
            let (mut skip, mut drawn) = (d.up, 0i64);
            'lines: for line in d.lines.iter().rev() {
                let chars: Vec<char> = line.chars().collect();
                for n in (0..rows_of(line, cols)).rev() {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    if drawn == shown {
                        break 'lines;
                    }
                    let piece: String = chars.iter().skip(n * cols).take(cols).collect();
                    let row = shown - 1 - drawn;
                    draw::draw_text(&piece, x + 2, y + (row as i32) * LINE_H + 12);
                    drawn += 1;
                }
            }
            let top = (total - shown - d.up) * LINE_H as i64;
            scrollbar(x + width - 4, y, h, total * LINE_H as i64, top);
            draw::pop_clip();
        });
        let data = d.clone();
        w.handle(move |w, ev| {
            let seek = |d: &mut Log| {
                let top = from_bar(app::event_y(), w.y(), w.h(), d.content()) / LINE_H as i64;
                d.up = d.total() - (w.h() / LINE_H) as i64 - top;
                d.clamp(w.h());
            };
            match ev {
                Event::Push => {
                    let mut d = data.borrow_mut();
                    if app::event_x() >= w.x() + w.w() - BAR * 2 {
                        d.dragging = true;
                        seek(&mut d);
                        app::redraw();
                    }
                    true
                }
                Event::Drag => {
                    let mut d = data.borrow_mut();
                    if d.dragging {
                        seek(&mut d);
                        app::redraw();
                    }
                    true
                }
                Event::Released => {
                    data.borrow_mut().dragging = false;
                    true
                }
                Event::MouseWheel => {
                    let mut d = data.borrow_mut();
                    d.up -= app::event_dy_value() as i64 * 3;
                    d.clamp(w.h());
                    app::redraw();
                    true
                }
                Event::Enter | Event::Leave => true,
                _ => false,
            }
        });
        Console { w, d }
    }

    pub fn push(&self, lines: Vec<String>) {
        if lines.is_empty() {
            return;
        }
        let mut d = self.d.borrow_mut();
        for line in lines {
            let line = line.replace('\t', "    ");
            if d.up > 0 {
                d.up += rows_of(&line, d.cols) as i64;
            }
            d.lines.push_back(line);
            if d.lines.len() > MAX_LINES {
                d.lines.pop_front();
            }
        }
        app::redraw();
    }

    pub fn clear(&self) {
        let mut d = self.d.borrow_mut();
        d.lines = VecDeque::new();
        d.up = 0;
        app::redraw();
    }

    pub fn text(&self) -> String {
        self.d.borrow().lines.iter().map(|l| format!("{l}\n")).collect()
    }
}
