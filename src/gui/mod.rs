//! The native window.

mod background;
mod dialogs;
mod list;
mod tabs;
mod theme;

use crate::eula;
use crate::instance::Instance;
use crate::launcher::Launcher;
use crate::loader;
use crate::task::{State, Task};
use background::{Background, Rect};
use fltk::enums::{Event, Shortcut};
use fltk::menu::{MenuButton, MenuFlag};
use fltk::prelude::*;
use fltk::window::DoubleWindow;
use fltk::{app, image::PngImage};
use list::Row;
use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use theme::*;

/// The custom window icon, kept in the data folder.
fn window_icon(root: &std::path::Path) -> std::path::PathBuf {
    root.join("window-icon.png")
}

pub const MIN_W: i32 = 460;
pub const MIN_H: i32 = 270;

// ---- background jobs -------------------------------------------------------

type Value = Box<dyn Any + Send>;
type Waiting = HashMap<u64, Box<dyn FnOnce(Value)>>;

thread_local!(static WAITING: RefCell<Waiting> = RefCell::default());
static RESULTS: Mutex<Vec<(u64, Value)>> = Mutex::new(Vec::new());

/// Runs `work` on another thread, then `done` with its result on the window's.
pub fn spawn<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + 'static) {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    WAITING.with(|w| {
        w.borrow_mut().insert(
            id,
            Box::new(move |v: Value| {
                if let Ok(v) = v.downcast::<T>() {
                    done(*v)
                }
            }),
        )
    });
    std::thread::spawn(move || {
        let value = work();
        RESULTS.lock().unwrap().push((id, Box::new(value)));
    });
}

fn deliver() {
    let ready = std::mem::take(&mut *RESULTS.lock().unwrap());
    for (id, value) in ready {
        if let Some(done) = WAITING.with(|w| w.borrow_mut().remove(&id)) {
            // Run from the event loop, not the timer: `done` may open a dialog.
            let mut job = Some((done, value));
            app::awake_callback(move || {
                if let Some((done, value)) = job.take() {
                    done(value);
                }
            });
        }
    }
}

// ---- window size -----------------------------------------------------------

/// "40%" of the display or a number of pixels; None if it is neither.
pub fn parse_dimension(setting: &str, display: i32) -> Option<i32> {
    let s = setting.trim();
    let s = if s.is_empty() { "40%" } else { s };
    let pixels = match s.strip_suffix('%') {
        Some(p) => (display as f64 * p.trim().parse::<f64>().ok()? / 100.0).round() as i32,
        None => s.parse().ok()?,
    };
    (pixels > 0).then_some(pixels)
}

fn dimension(setting: &str, display: i32, min: i32) -> i32 {
    let v = parse_dimension(setting, display).or_else(|| parse_dimension("", display)).unwrap_or(min);
    v.clamp(min.min(display), display.max(1))
}

/// The display holding a point. Only exact once a window has been shown: until
/// then FLTK does not know the display scaling.
fn display_at((x, y): (i32, i32)) -> (i32, i32, i32, i32) {
    app::screen_xywh(app::screen_num(x, y))
}

/// The configured size, centred on the display holding `point`.
fn placement(l: &Launcher, point: (i32, i32)) -> (i32, i32, i32, i32) {
    let c = l.config();
    let (sx, sy, sw, sh) = display_at(point);
    let w = dimension(&c.window_width, sw, MIN_W);
    let h = dimension(&c.window_height, sh, MIN_H);
    (sx + (sw - w) / 2, sy + (sh - h) / 2, w, h)
}

// ---- the main window -------------------------------------------------------

#[derive(Default)]
struct Selection {
    instances: Vec<Instance>,
    id: Option<String>,
    tab: usize,
    task: Option<Arc<Task>>,
    next: usize,
    seen: Option<State>,
    /// Instances with an active task, to refresh the list when that changes.
    busy: Vec<String>,
}

pub struct Ui {
    pub l: Arc<Launcher>,
    win: DoubleWindow,
    back: Background,
    sidebar: tabs::Sidebar,
    header: tabs::Header,
    pub console: tabs::ConsoleTab,
    pub mods: tabs::ModsTab,
    pub presets: tabs::PresetsTab,
    pub settings: tabs::InstanceTab,
    state: RefCell<Selection>,
}

pub const TABS: [&str; 4] = ["Console", "Mods", "Presets", "Instance"];

impl Ui {
    fn new(l: Arc<Launcher>) -> Rc<Ui> {
        let (x, y, w, h) = placement(&l, app::get_mouse());
        let mut win = DoubleWindow::new(x, y, w, h, "Pioneers MC");
        win.set_xclass("pioneers-mc");
        win.set_color(rgb(BASE));
        let back = Background::new();
        let sidebar = tabs::Sidebar::new();
        let header = tabs::Header::new();
        let console = tabs::ConsoleTab::new();
        let mods = tabs::ModsTab::new();
        let presets = tabs::PresetsTab::new();
        let settings = tabs::InstanceTab::new();
        win.end();
        win.make_resizable(true);
        win.size_range(MIN_W, MIN_H, 0, 0);
        let ui = Rc::new(Ui { l, win, back, sidebar, header, console, mods, presets, settings, state: RefCell::default() });
        ui.wire();
        ui.apply_icon();
        let c = ui.l.config();
        ui.back.set_source((!c.background.is_empty()).then(|| c.background.clone().into()), c.background_dim);
        ui.layout(w, h);
        ui.show_tab(0);
        ui.refresh(None);
        ui
    }

    fn wire(self: &Rc<Self>) {
        let ui = self.clone();
        let mut win = self.win.clone();
        win.resize_callback(move |_, _, _, w, h| ui.layout(w, h));
        let ui = self.clone();
        win.set_callback(move |_| {
            // Escape also arrives here; only the close button quits.
            if app::event() == Event::Close {
                ui.close();
            }
        });
        let ui = self.clone();
        self.sidebar.list.on_pick(move |n| {
            let id = ui.state.borrow().instances.get(n).map(|i| i.id.clone());
            ui.select(id);
        });
        let ui = self.clone();
        self.sidebar.new.clone().set_callback(move |_| dialogs::new_instance(&ui));
        let ui = self.clone();
        self.sidebar.import.clone().set_callback(move |_| dialogs::import(&ui));
        let ui = self.clone();
        self.sidebar.settings.clone().set_callback(move |_| dialogs::settings(&ui));

        let ui = self.clone();
        self.header.play.clone().set_callback(move |_| ui.start(true));
        let ui = self.clone();
        self.header.stop.clone().set_callback(move |_| {
            if let Some(t) = ui.selected_id().and_then(|id| ui.l.tasks.for_instance(&id)) {
                t.kill();
            }
        });
        let mut folders: MenuButton = self.header.folders.clone();
        for (name, sub) in [("Game folder", ""), ("Mods", "mods"), ("Jarmods", "jarmods"), ("Instance folder", "..")] {
            let ui = self.clone();
            folders.add(name, Shortcut::None, MenuFlag::Normal, move |_| ui.open_folder(sub));
        }
        for (n, tab) in self.header.tabs.iter().enumerate() {
            let ui = self.clone();
            tab.clone().set_callback(move |_| ui.show_tab(n));
        }
        self.console.wire(self);
        self.mods.wire(self);
        self.presets.wire(self);
        self.settings.wire(self);
    }

    fn layout(&self, w: i32, h: i32) {
        let mut back = self.back.w.clone();
        back.resize(0, 0, w, h);
        let side = (w * 28 / 100).clamp(150, 260);
        self.sidebar.layout(side, h);
        let (rx, rw) = (side + 8, w - side - 16);
        self.header.layout(rx, rw);
        let panel: Rect = (rx, 78, rw, h - 86);
        let inner: Rect = (rx + 6, 84, rw - 12, h - 98);
        self.console.layout(inner);
        self.mods.layout(inner);
        self.presets.layout(inner);
        self.settings.layout(inner);
        self.back.set_layout(w, h, vec![(0, 0, side, h), (rx, 4, rw, 43), panel]);
        app::redraw();
    }

    pub fn import_button(&self) -> fltk::button::Button {
        self.sidebar.import.clone()
    }

    pub fn selected_id(&self) -> Option<String> {
        self.state.borrow().id.clone()
    }

    pub fn selected(&self) -> Option<Instance> {
        self.selected_id().and_then(|id| self.l.store.get(&id).ok())
    }

    fn rows(&self) -> (Vec<Row>, Option<usize>) {
        let s = self.state.borrow();
        let rows = s
            .instances
            .iter()
            .map(|i| {
                let mut sub = i.mc_version.clone();
                if !i.loader.is_empty() {
                    sub = format!("{sub} · {}", loader::display(&i.loader));
                }
                if i.linked() {
                    sub = format!("{sub} · {}", i.source);
                }
                if s.busy.contains(&i.id) {
                    sub.push_str(" · busy");
                }
                let icon = (i.icon_rev != 0).then(|| PngImage::load(self.l.store.icon_path(&i.id)).ok()).flatten().map(|mut img| {
                    img.scale(28, 28, true, true);
                    img
                });
                Row { text: i.name.clone(), sub, icon }
            })
            .collect();
        (rows, s.instances.iter().position(|i| Some(&i.id) == s.id.as_ref()))
    }

    /// Reloads the instance list, selecting `want` or keeping the selection.
    pub fn refresh(self: &Rc<Self>, want: Option<String>) {
        let instances = self.l.store.list();
        let id = want
            .or_else(|| self.selected_id())
            .filter(|id| instances.iter().any(|i| &i.id == id))
            .or_else(|| instances.first().map(|i| i.id.clone()));
        self.state.borrow_mut().instances = instances;
        self.select(id);
    }

    fn select(self: &Rc<Self>, id: Option<String>) {
        let changed = {
            let mut s = self.state.borrow_mut();
            let changed = s.id != id;
            s.id = id;
            if changed {
                s.task = None;
                s.seen = None;
            }
            changed
        };
        if changed {
            self.console.clear();
            self.mods.reset();
        }
        let (rows, at) = self.rows();
        self.sidebar.list.set(rows, at);
        let instance = self.selected();
        self.header.show(instance.as_ref());
        self.settings.show(self, instance.as_ref());
        self.reload_tab();
        self.poll();
        app::redraw();
    }

    pub fn show_tab(self: &Rc<Self>, n: usize) {
        self.state.borrow_mut().tab = n;
        self.header.mark(n);
        self.console.set_visible(n == 0);
        self.mods.set_visible(n == 1);
        self.presets.set_visible(n == 2);
        self.settings.set_visible(n == 3);
        self.reload_tab();
        app::redraw();
    }

    fn reload_tab(self: &Rc<Self>) {
        let tab = self.state.borrow().tab;
        match tab {
            1 => self.mods.reload(self),
            2 => self.presets.reload(self),
            _ => {}
        }
    }

    pub fn start(self: &Rc<Self>, play: bool) {
        let Some(id) = self.selected_id() else {
            return;
        };
        match self.l.start(&id, play) {
            Ok(_) => {
                self.show_tab(0);
                self.poll();
            }
            Err(e) => dialogs::error(&e),
        }
    }

    fn open_folder(&self, sub: &str) {
        let Some(id) = self.selected_id() else {
            return;
        };
        let dir = match sub {
            ".." => self.l.store.dir.join(&id),
            _ => self.l.store.game_dir(&id).join(sub),
        };
        if let Err(e) = std::fs::create_dir_all(&dir).map_err(Into::into).and_then(|()| crate::core::open_path(&dir)) {
            dialogs::error(&e);
        }
    }

    /// Copies the selected instance's task into the console and the buttons.
    fn poll(self: &Rc<Self>) {
        let (finished, relist) = {
            let mut s = self.state.borrow_mut();
            let busy: Vec<String> = s.instances.iter().filter(|i| self.l.tasks.busy(&i.id)).map(|i| i.id.clone()).collect();
            let relist = busy != s.busy;
            s.busy = busy;
            let task = s.id.as_ref().and_then(|id| self.l.tasks.for_instance(id));
            let same = match (&s.task, &task) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            if !same {
                s.task = task.clone();
                s.next = 0;
                s.seen = None;
                self.console.clear();
            }
            let snapshot = task.map(|t| t.snapshot(s.next));
            let state = snapshot.as_ref().map(|x| x.state);
            let active = matches!(state, Some(State::Preparing | State::Running));
            self.header.set_running(s.id.is_some(), active, state == Some(State::Preparing));
            // "Finished" only when the end of a task was watched.
            let finished = matches!(s.seen, Some(State::Preparing | State::Running)) && !active;
            s.seen = state;
            match snapshot {
                Some(x) => {
                    s.next = x.next;
                    self.console.update(x);
                }
                None => self.console.idle(),
            }
            (finished, relist)
        };
        if finished {
            // The order, the loader version and the mods may have changed.
            self.refresh(None);
        } else if relist {
            let (rows, at) = self.rows();
            self.sidebar.list.set(rows, at);
        }
    }

    /// Gives the window its configured size on the display holding `point`.
    fn place(self: &Rc<Self>, point: (i32, i32)) {
        let (x, y, w, h) = placement(&self.l, point);
        self.win.clone().resize(x, y, w, h);
        self.layout(w, h);
    }

    /// Shows the chosen window and taskbar icon, if any.
    pub fn apply_icon(&self) {
        let icon = fltk::image::PngImage::load(window_icon(&self.l.dirs.root)).ok();
        self.win.clone().set_icon(icon);
    }

    /// Applies saved launcher settings to the window.
    pub fn apply_config(self: &Rc<Self>, resize: bool) {
        let c = self.l.config();
        self.back.set_source((!c.background.is_empty()).then(|| c.background.clone().into()), c.background_dim);
        if resize {
            let middle = (self.win.x() + self.win.w() / 2, self.win.y() + self.win.h() / 2);
            self.place(middle);
        }
        app::redraw();
    }

    /// Stops the background from using its file (before replacing it).
    pub fn release_background(&self) {
        self.back.set_source(None, 0);
    }

    fn close(self: &Rc<Self>) {
        let preparing: Vec<Arc<Task>> = {
            let s = self.state.borrow();
            s.instances
                .iter()
                .filter_map(|i| self.l.tasks.for_instance(&i.id))
                .filter(|t| t.snapshot(usize::MAX).state == State::Preparing)
                .collect()
        };
        if !preparing.is_empty() {
            if !dialogs::confirm("A download is still running. Cancel it and quit?", "Quit") {
                return;
            }
            preparing.iter().for_each(|t| t.kill());
        }
        self.win.clone().hide();
    }

    /// Advances the background. Returns the seconds until it should run again.
    fn animate(&self) -> f64 {
        let visible = self.win.shown() && self.win.visible();
        let gaming = {
            let s = self.state.borrow();
            s.busy.iter().any(|id| self.l.tasks.for_instance(id).is_some_and(|t| t.snapshot(usize::MAX).state == State::Running))
        };
        let screen = app::screen_num(self.win.x() + self.win.w() / 2, self.win.y() + self.win.h() / 2);
        // A running game gets the processor: the animation waits.
        self.back.tick(visible && !gaming, app::screen_scale(screen)).map_or(0.2, |next| next.clamp(0.01, 0.2))
    }
}

#[cfg(windows)]
fn detach_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
        fn FreeConsole() -> i32;
    }
    let mut ids = [0u32; 2];
    // Only when the console was opened just for us (started from a shortcut).
    unsafe {
        if GetConsoleProcessList(ids.as_mut_ptr(), 2) == 1 {
            FreeConsole();
        }
    }
}

fn init() -> app::App {
    let a = app::App::default();
    let _ = app::set_visual(fltk::enums::Mode::Rgb8);
    app::background(PANEL.0, PANEL.1, PANEL.2);
    app::background2(40, 44, 53);
    app::foreground(232, 234, 238);
    app::set_selection_color(53, 94, 72);
    app::set_visible_focus(false);
    app::set_font_size(13);
    a
}

pub fn run(l: Arc<Launcher>) -> anyhow::Result<()> {
    #[cfg(windows)]
    detach_console();
    let _app = init();
    let ui = Ui::new(l);
    let mut win = ui.win.clone();
    win.show();
    app::check();
    // The display scaling is known now, so the size can be exact.
    ui.place(app::get_mouse());
    if !eula::accepted(&ui.l.dirs.root) {
        if !dialogs::eula() {
            return Ok(());
        }
        eula::accept(&ui.l.dirs.root)?;
    }
    // Two repeating timers for the life of the window.
    let polling = ui.clone();
    app::add_timeout3(0.05, move |handle| {
        deliver();
        polling.poll();
        app::repeat_timeout3(0.15, handle);
    });
    let animating = ui.clone();
    app::add_timeout3(0.01, move |handle| {
        let next = animating.animate();
        app::repeat_timeout3(next, handle);
    });
    while win.shown() {
        if app::wait_for(1.0).is_err() {
            break;
        }
    }
    app::check();
    // A running game is still being logged: stay until it ends.
    while ui.state.borrow().instances.iter().any(|i| ui.l.tasks.busy(&i.id)) {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    Ok(())
}

pub fn fatal(message: &str) {
    let _app = init();
    fltk::dialog::alert_default(&esc(message));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_percentages_or_pixels() {
        assert_eq!(dimension("", 1920, MIN_W), 768);
        assert_eq!(dimension("40%", 1080, MIN_H), 432);
        assert_eq!(dimension(" 900 ", 1920, MIN_W), 900);
        assert_eq!(dimension("100%", 1920, MIN_W), 1920);
        assert_eq!(dimension("5", 1920, MIN_W), MIN_W);
        assert_eq!(dimension("junk", 1920, MIN_W), 768);
        assert_eq!(dimension("9999", 1366, MIN_W), 1366);
        assert!(parse_dimension("-4", 100).is_none() && parse_dimension("x%", 100).is_none());
    }
}
