//! The parts of the main window: sidebar, header and the four tabs.

use super::background::{make_icon, Rect};
use super::list::{Console, List, Row};
use super::theme::*;
use super::{dialogs, spawn, Ui, TABS};
use crate::core::Cancel;
use crate::instance::Instance;
use crate::pack::sites::Hit;
use crate::task::{Reporter, Snapshot, State};
use crate::{loader, preset};
use fltk::app;
use fltk::button::{Button, CheckButton};
use fltk::enums::{CallbackTrigger, Font, FrameType};
use fltk::frame::Frame;
use fltk::group::Group;
use fltk::input::Input;
use fltk::menu::{Choice, MenuButton};
use fltk::misc::Progress;
use fltk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

fn place<W: WidgetExt + Clone>(w: &W, x: i32, y: i32, width: i32, height: i32) {
    w.clone().resize(x, y, width.max(1), height.max(1));
}

fn enable<W: WidgetExt + Clone>(w: &W, on: bool) {
    let mut w = w.clone();
    if w.active() != on {
        if on {
            w.activate();
        } else {
            w.deactivate();
        }
        app::redraw();
    }
}

fn visible(group: &Group, on: bool) {
    let mut g = group.clone();
    if on {
        g.show();
    } else {
        g.hide();
    }
}

pub struct Sidebar {
    title: Frame,
    pub list: List,
    pub new: Button,
    pub import: Button,
    pub settings: Button,
}

impl Sidebar {
    pub fn new() -> Sidebar {
        let mut title = label("Pioneers MC", 15, text());
        title.set_label_font(Font::HelveticaBold);
        Sidebar {
            title,
            list: List::new(36, "No instances yet"),
            new: colored("New", accent()),
            import: button("Import"),
            settings: button("Settings"),
        }
    }

    pub fn layout(&self, side: i32, h: i32) {
        let half = (side - 16) / 2;
        place(&self.title, 10, 6, side - 16, 22);
        place(&self.list.w, 4, 32, side - 8, h - 98);
        place(&self.new, 6, h - 62, half, 26);
        place(&self.import, 10 + half, h - 62, side - 16 - half, 26);
        place(&self.settings, 6, h - 32, side - 12, 26);
    }
}

pub struct Header {
    name: Frame,
    meta: Frame,
    pub play: Button,
    pub stop: Button,
    pub folders: MenuButton,
    pub tabs: Vec<Button>,
}

impl Header {
    pub fn new() -> Header {
        let mut name = label("", 17, text());
        name.set_label_font(Font::HelveticaBold);
        let mut folders = MenuButton::default();
        folders.set_label("Folders");
        folders.set_frame(FrameType::FlatBox);
        folders.set_color(control());
        folders.set_selection_color(selection());
        folders.set_label_color(text());
        folders.set_text_color(text());
        folders.set_label_size(12);
        folders.set_text_size(12);
        folders.clear_visible_focus();
        let mut play = colored("Play", accent());
        play.set_label_size(14);
        play.set_label_font(Font::HelveticaBold);
        Header { name, meta: label("", 11, muted()), play, stop: button("Stop"), folders, tabs: TABS.iter().map(|t| button(t)).collect() }
    }

    pub fn layout(&self, x: i32, w: i32) {
        // Narrower buttons in a small window leave room for the name.
        let (play, stop, folders) = if w < 340 { (50, 44, 60) } else { (64, 52, 62) };
        let right = x + w - 4;
        place(&self.folders, right - folders, 10, folders, 28);
        place(&self.stop, right - folders - stop - 4, 10, stop, 28);
        let from = right - folders - stop - play - 8;
        place(&self.play, from, 10, play, 28);
        place(&self.name, x + 6, 6, from - x - 12, 22);
        place(&self.meta, x + 6, 28, from - x - 12, 16);
        let each = (w - 12) / 4;
        for (n, tab) in self.tabs.iter().enumerate() {
            let tx = x + n as i32 * (each + 4);
            place(tab, tx, 50, if n == 3 { x + w - tx } else { each }, 24);
        }
    }

    pub fn mark(&self, active: usize) {
        for (n, tab) in self.tabs.iter().enumerate() {
            tab.clone().set_color(if n == active { selection() } else { control() });
        }
    }

    pub fn show(&self, instance: Option<&Instance>) {
        let (name, meta) = match instance {
            Some(i) => {
                let mut meta = format!("Minecraft {}", i.mc_version);
                if !i.loader.is_empty() {
                    meta = format!("{meta} · {} {}", loader::display(&i.loader), i.loader_version);
                }
                if i.use_client() {
                    meta.push_str(" · Pioneers client");
                }
                if i.linked() {
                    meta = format!("{meta} · in {}'s folder", i.source);
                }
                (i.name.clone(), meta)
            }
            None => ("Welcome".to_string(), "Create an instance or import a modpack".to_string()),
        };
        self.name.clone().set_label(&esc(&name));
        self.meta.clone().set_label(&esc(&meta));
    }

    pub fn set_running(&self, selected: bool, active: bool, preparing: bool) {
        enable(&self.play, selected && !active);
        enable(&self.stop, active);
        enable(&self.folders, selected);
        let word = if preparing { "Cancel" } else { "Stop" };
        if self.stop.label() != word {
            self.stop.clone().set_label(word);
            app::redraw();
        }
    }
}

pub struct ConsoleTab {
    group: Group,
    stage: Frame,
    bar: Progress,
    console: Console,
    copy: Button,
}

impl ConsoleTab {
    pub fn new() -> ConsoleTab {
        let group = Group::default();
        let stage = label("", 12, muted());
        let mut bar = Progress::default();
        bar.set_frame(FrameType::FlatBox);
        bar.set_color(field());
        bar.set_selection_color(accent());
        bar.set_minimum(0.0);
        bar.set_maximum(1.0);
        let t = ConsoleTab { stage, bar, console: Console::new(), copy: button("Copy log"), group };
        t.group.end();
        t
    }

    pub fn layout(&self, (x, y, w, h): Rect) {
        place(&self.group, x, y, w, h);
        place(&self.stage, x, y, w - 74, 18);
        place(&self.copy, x + w - 70, y - 1, 70, 20);
        place(&self.bar, x, y + 22, w, 4);
        place(&self.console.w, x, y + 31, w, h - 31);
    }

    pub fn set_visible(&self, on: bool) {
        visible(&self.group, on);
    }

    pub fn wire(&self, _ui: &Rc<Ui>) {
        let console = self.console.clone();
        self.copy.clone().set_callback(move |_| app::copy(&console.text()));
    }

    pub fn clear(&self) {
        self.console.clear();
    }

    fn status(&self, txt: &str, frac: f64) {
        let txt = esc(txt);
        if self.stage.label() != txt || (self.bar.value() - frac).abs() > 0.001 {
            self.stage.clone().set_label(&txt);
            self.bar.clone().set_value(frac);
            app::redraw();
        }
    }

    pub fn idle(&self) {
        self.status("Not running", 0.0);
    }

    pub fn update(&self, s: Snapshot) {
        match s.state {
            State::Preparing => self.status(&s.stage, s.frac),
            State::Running => self.status("Minecraft is running", 1.0),
            State::Done => self.status("Finished", 1.0),
            State::Failed => self.status(&format!("Failed: {}", s.error.unwrap_or_default()), 0.0),
        }
        self.console.push(s.lines);
    }
}

/// Keeps the last line a download reported.
#[derive(Default)]
struct Quiet(Mutex<String>);

impl Reporter for Quiet {
    fn stage(&self, _: &str) {}
    fn frac(&self, _: f64) {}
    fn log(&self, line: String) {
        *self.0.lock().unwrap() = line;
    }
}

enum Shown {
    /// File name and whether it is disabled.
    Installed(Vec<(String, bool)>),
    Results(&'static str, Vec<Hit>),
}

#[derive(Clone)]
pub struct ModsTab {
    group: Group,
    source: Choice,
    query: Input,
    search: Button,
    list: List,
    installed: Button,
    action: Button,
    remove: Button,
    status: Frame,
    shown: Rc<RefCell<Shown>>,
}

impl ModsTab {
    pub fn new() -> ModsTab {
        let group = Group::default();
        let mut source = choice();
        set_items(&mut source, &["Modrinth", "CurseForge"], 0);
        let mut query = input();
        query.set_trigger(CallbackTrigger::EnterKeyAlways);
        let t = ModsTab {
            source,
            query,
            search: button("Search"),
            list: List::new(32, "No mods yet. Search above to add some."),
            installed: button("Installed"),
            action: button("Disable"),
            remove: colored("Remove", danger()),
            status: label("", 11, muted()),
            shown: Rc::new(RefCell::new(Shown::Installed(Vec::new()))),
            group,
        };
        t.group.end();
        t
    }

    pub fn layout(&self, (x, y, w, h): Rect) {
        place(&self.group, x, y, w, h);
        place(&self.source, x, y, 92, 24);
        place(&self.query, x + 96, y, w - 96 - 66, 24);
        place(&self.search, x + w - 62, y, 62, 24);
        place(&self.list.w, x, y + 28, w, h - 56);
        let by = y + h - 24;
        place(&self.installed, x, by, 72, 24);
        place(&self.action, x + 76, by, 66, 24);
        place(&self.remove, x + 146, by, 64, 24);
        place(&self.status, x + 216, by, w - 216, 24);
    }

    pub fn set_visible(&self, on: bool) {
        visible(&self.group, on);
    }

    fn note(&self, txt: &str) {
        self.status.clone().set_label(&esc(txt));
        app::redraw();
    }

    /// For another instance: forget results and messages.
    pub fn reset(&self) {
        *self.shown.borrow_mut() = Shown::Installed(Vec::new());
        self.list.rewind();
        self.note("");
    }

    fn buttons(&self) {
        let shown = self.shown.borrow();
        let picked = self.list.selected();
        let (label, on) = match &*shown {
            Shown::Installed(files) => match picked.and_then(|n| files.get(n)) {
                Some((_, true)) => ("Enable", true),
                Some(_) => ("Disable", true),
                None => ("Disable", false),
            },
            Shown::Results(..) => ("Install", picked.is_some()),
        };
        self.action.clone().set_label(label);
        enable(&self.action, on);
        enable(&self.remove, on && matches!(*shown, Shown::Installed(_)));
        app::redraw();
    }

    pub fn reload(&self, ui: &Rc<Ui>) {
        if matches!(*self.shown.borrow(), Shown::Installed(_)) {
            let mods = ui.selected_id().map(|id| ui.l.list_mods(&id)).unwrap_or_default();
            let rows = mods
                .iter()
                .map(|m| Row {
                    text: m.name.trim_end_matches(".disabled").to_string(),
                    sub: format!("{} KB{}", m.size.div_ceil(1024), if m.disabled { " · disabled" } else { "" }),
                    icon: None,
                })
                .collect();
            *self.shown.borrow_mut() = Shown::Installed(mods.into_iter().map(|m| (m.name, m.disabled)).collect());
            self.list.set_empty("No mods yet. Search above to add some.");
            self.list.set(rows, self.list.selected());
        }
        self.buttons();
    }

    fn run_search(&self, ui: &Rc<Ui>) {
        let Some(instance) = ui.selected() else {
            return;
        };
        let source = if self.source.value() == 1 { "curseforge" } else { "modrinth" };
        let query = self.query.value();
        self.note("Searching…");
        let (l, id, tab, ui) = (ui.l.clone(), instance.id.clone(), self.clone(), ui.clone());
        spawn(
            move || l.search_mods(&Cancel::default(), source, &query, &instance.mc_version, &instance.loader),
            move |result| {
                if ui.selected_id() != Some(id) {
                    return;
                }
                match result {
                    Ok(hits) => {
                        let rows = hits
                            .iter()
                            .map(|h| Row {
                                text: format!("{}  —  {}", h.title, h.author),
                                sub: format!("{} downloads · {}", h.downloads, h.description),
                                icon: None,
                            })
                            .collect();
                        tab.note(&format!("{} found", hits.len()));
                        *tab.shown.borrow_mut() = Shown::Results(source, hits);
                        tab.list.set_empty("Nothing found for this version and loader.");
                        tab.list.rewind();
                        tab.list.set(rows, None);
                        tab.buttons();
                    }
                    Err(e) => {
                        tab.note("");
                        dialogs::error(&e);
                    }
                }
            },
        );
    }

    fn act(&self, ui: &Rc<Ui>) {
        let (Some(id), Some(n)) = (ui.selected_id(), self.list.selected()) else {
            return;
        };
        let install = match &*self.shown.borrow() {
            Shown::Installed(files) => {
                let Some((name, disabled)) = files.get(n) else {
                    return;
                };
                if let Err(e) = ui.l.set_mod_enabled(&id, name, *disabled) {
                    dialogs::error(&e);
                }
                None
            }
            Shown::Results(source, hits) => hits.get(n).map(|h| (*source, h.id.clone(), h.title.clone())),
        };
        let Some((source, project, title)) = install else {
            self.reload(ui);
            return;
        };
        self.note(&format!("Installing {title}…"));
        let (l, tab, ui, quiet) = (ui.l.clone(), self.clone(), ui.clone(), Arc::new(Quiet::default()));
        let (reference, rep) = (id.clone(), quiet.clone());
        spawn(
            move || l.add_mod(&Cancel::default(), &reference, source, &project, rep.as_ref()),
            move |result| {
                if ui.selected_id() != Some(id) {
                    return;
                }
                match result {
                    Ok(files) if files.is_empty() => tab.note(&quiet.0.lock().unwrap()),
                    Ok(files) => tab.note(&format!("Installed {}", files.join(", "))),
                    Err(e) => {
                        tab.note("");
                        dialogs::error(&e);
                    }
                }
            },
        );
    }

    pub fn wire(&self, ui: &Rc<Ui>) {
        let (tab, u) = (self.clone(), ui.clone());
        self.query.clone().set_callback(move |_| tab.run_search(&u));
        let (tab, u) = (self.clone(), ui.clone());
        self.search.clone().set_callback(move |_| tab.run_search(&u));
        let (tab, u) = (self.clone(), ui.clone());
        self.installed.clone().set_callback(move |_| {
            tab.reset();
            tab.reload(&u);
        });
        let (tab, u) = (self.clone(), ui.clone());
        self.action.clone().set_callback(move |_| tab.act(&u));
        let (tab, u) = (self.clone(), ui.clone());
        self.remove.clone().set_callback(move |_| {
            let name = match (&*tab.shown.borrow(), tab.list.selected()) {
                (Shown::Installed(files), Some(n)) => files.get(n).map(|f| f.0.clone()),
                _ => None,
            };
            if let (Some(id), Some(name)) = (u.selected_id(), name) {
                if dialogs::confirm(&format!("Remove {name}?"), "Remove") {
                    if let Err(e) = u.l.remove_mod(&id, &name) {
                        dialogs::error(&e);
                    }
                    tab.reload(&u);
                }
            }
        });
        let tab = self.clone();
        self.list.on_pick(move |_| tab.buttons());
    }
}

#[derive(Clone)]
pub struct PresetsTab {
    group: Group,
    list: List,
    save: Button,
    save_shaders: Button,
    load: Button,
    delete: Button,
    export: Button,
    import: Button,
    names: Rc<RefCell<Vec<String>>>,
}

impl PresetsTab {
    pub fn new() -> PresetsTab {
        let group = Group::default();
        let t = PresetsTab {
            list: List::new(32, "No presets. Save keybinds or settings to reuse them."),
            save: button("Save settings preset"),
            save_shaders: button("Save shader preset"),
            load: colored("Load", accent()),
            delete: colored("Delete", danger()),
            export: button("Export"),
            import: button("Import"),
            names: Rc::default(),
            group,
        };
        t.group.end();
        t
    }

    pub fn layout(&self, (x, y, w, h): Rect) {
        place(&self.group, x, y, w, h);
        place(&self.list.w, x, y, w, h - 56);
        let by = y + h - 52;
        place(&self.save, x, by, 150, 24);
        place(&self.load, x + 154, by, 60, 24);
        place(&self.delete, x + 218, by, 60, 24);
        place(&self.save_shaders, x, by + 28, 150, 24);
        place(&self.export, x + 154, by + 28, 60, 24);
        place(&self.import, x + 218, by + 28, 60, 24);
    }

    pub fn set_visible(&self, on: bool) {
        visible(&self.group, on);
    }

    pub fn reload(&self, ui: &Rc<Ui>) {
        let presets = preset::list(&ui.l.presets_dir());
        let rows = presets
            .iter()
            .map(|p| {
                let items = p.items.iter().map(|i| i.label()).collect::<Vec<_>>().join(", ");
                let sub = if p.is_shader() { format!("Shaders: {items}") } else { items };
                Row { text: p.name.clone(), sub, icon: None }
            })
            .collect();
        *self.names.borrow_mut() = presets.into_iter().map(|p| p.name).collect();
        self.list.set(rows, self.list.selected());
    }

    fn picked(&self) -> Option<String> {
        self.list.selected().and_then(|n| self.names.borrow().get(n).cloned())
    }

    pub fn wire(&self, ui: &Rc<Ui>) {
        let u = ui.clone();
        self.save.clone().set_callback(move |_| dialogs::save_preset(&u, false));
        let u = ui.clone();
        self.save_shaders.clone().set_callback(move |_| dialogs::save_preset(&u, true));
        let (tab, u) = (self.clone(), ui.clone());
        self.export.clone().set_callback(move |_| {
            let Some(name) = tab.picked() else {
                return dialogs::message("Pick a preset in the list first.");
            };
            let Some(file) = dialogs::pick_save("Pioneers preset\t*.pmcpreset", &format!("{name}.pmcpreset")) else {
                return;
            };
            let root = u.l.presets_dir();
            spawn(
                move || preset::export(&root, &name, &file).map(|()| file),
                |result| match result {
                    Ok(file) => dialogs::message(&format!("Saved to {}", file.display())),
                    Err(e) => dialogs::error(&e),
                },
            );
        });
        let (tab, u) = (self.clone(), ui.clone());
        self.import.clone().set_callback(move |_| {
            let Some(file) = dialogs::pick_file("Pioneers preset\t*.pmcpreset") else {
                return;
            };
            let (tab, u) = (tab.clone(), u.clone());
            let root = u.l.presets_dir();
            spawn(
                move || preset::import(&root, &file),
                move |result| match result {
                    Ok(_) => tab.reload(&u),
                    Err(e) => dialogs::error(&e),
                },
            );
        });
        let (tab, u) = (self.clone(), ui.clone());
        self.load.clone().set_callback(move |_| {
            let (Some(name), Some(id)) = (tab.picked(), u.selected_id()) else {
                return;
            };
            let mut question = format!("Load \"{name}\" into this instance?\nFiles it replaces are backed up first.");
            if preset::has_programs(&u.l.presets_dir(), &name) {
                question.push_str("\nIt contains mod files, which run as programs: only load it if you trust where it came from.");
            }
            if !dialogs::confirm(&question, "Load") {
                return;
            }
            let l = u.l.clone();
            spawn(
                move || l.apply_preset(&name, &id),
                |result| match result {
                    Ok((applied, backup)) => dialogs::message(&format!("Loaded {}.\nBackup: {}", applied.join(", "), backup.display())),
                    Err(e) => dialogs::error(&e),
                },
            );
        });
        let (tab, u) = (self.clone(), ui.clone());
        self.delete.clone().set_callback(move |_| {
            if let Some(name) = tab.picked() {
                if dialogs::confirm(&format!("Delete preset {name}?"), "Delete") {
                    if let Err(e) = preset::delete(&u.l.presets_dir(), &name) {
                        dialogs::error(&e);
                    }
                    tab.reload(&u);
                }
            }
        });
    }
}

#[derive(Clone)]
pub struct InstanceTab {
    group: Group,
    labels: [Frame; 7],
    repo: Input,
    pack: Input,
    name: Input,
    memory: Input,
    username: Input,
    width: Input,
    height: Input,
    java: Input,
    browse: Button,
    jvm: Input,
    client: CheckButton,
    set_icon: Button,
    clear_icon: Button,
    save: Button,
    recheck: Button,
    duplicate: Button,
    delete: Button,
    /// The instance the fields belong to, so unsaved edits are not overwritten.
    filled: Rc<Cell<Option<u64>>>,
}

fn fingerprint(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn number(n: u32) -> String {
    if n == 0 {
        String::new()
    } else {
        n.to_string()
    }
}

impl InstanceTab {
    pub fn new() -> InstanceTab {
        let group = Group::default();
        let t = InstanceTab {
            labels: ["Name", "Memory", "Username", "Window", "Java", "JVM args", "GitHub"].map(|l| label(l, 12, muted())),
            repo: input(),
            pack: input(),
            name: input(),
            memory: input(),
            username: input(),
            width: input(),
            height: input(),
            java: input(),
            browse: button("Browse"),
            jvm: input(),
            client: check("Pioneers client", false),
            set_icon: button("Set icon"),
            clear_icon: button("Remove icon"),
            save: colored("Save", accent()),
            recheck: button("Re-check files"),
            duplicate: button("Duplicate"),
            delete: colored("Delete", danger()),
            filled: Rc::default(),
            group,
        };
        t.repo.clone().set_tooltip("Repository whose releases update this modpack (optional)");
        t.pack.clone().set_tooltip("Pack name in those releases, such as modpackA-lite");
        t.group.end();
        t
    }

    pub fn layout(&self, (x, y, w, h): Rect) {
        place(&self.group, x, y, w, h);
        let half = (w - 8) / 2;
        let right = x + half + 8;
        let [name, memory, username, window, java, jvm, github] = &self.labels;
        // Seven rows have to fit the smallest window.
        let row = |n: i32| y + n * 25;
        place(name, x, row(0), 62, 22);
        place(&self.name, x + 62, row(0), half - 62, 22);
        place(memory, right, row(0), 70, 22);
        place(&self.memory, right + 70, row(0), half - 70, 22);
        place(username, x, row(1), 62, 22);
        place(&self.username, x + 62, row(1), half - 62, 22);
        place(window, right, row(1), 70, 22);
        let side = (half - 70 - 6) / 2;
        place(&self.width, right + 70, row(1), side, 22);
        place(&self.height, right + 76 + side, row(1), side, 22);
        place(java, x, row(2), 62, 22);
        place(&self.java, x + 62, row(2), w - 62 - 66, 22);
        place(&self.browse, x + w - 62, row(2), 62, 22);
        place(jvm, x, row(3), 62, 22);
        place(&self.jvm, x + 62, row(3), w - 62, 22);
        place(github, x, row(4), 62, 22);
        let pack = (w - 62) * 35 / 100;
        place(&self.repo, x + 62, row(4), w - 62 - pack - 4, 22);
        place(&self.pack, x + w - pack, row(4), pack, 22);
        place(&self.client, x + 58, row(5), w - 58 - 170, 22);
        place(&self.set_icon, x + w - 166, row(5), 76, 22);
        place(&self.clear_icon, x + w - 86, row(5), 86, 22);
        let by = row(6);
        place(&self.save, x, by, 66, 22);
        place(&self.recheck, x + 70, by, 96, 22);
        place(&self.duplicate, x + 170, by, 76, 22);
        place(&self.delete, x + w - 62, by, 62, 22);
    }

    pub fn set_visible(&self, on: bool) {
        visible(&self.group, on);
    }

    pub fn show(&self, _ui: &Rc<Ui>, instance: Option<&Instance>) {
        let mut group = self.group.clone();
        let Some(i) = instance else {
            self.filled.set(None);
            group.deactivate();
            return;
        };
        group.activate();
        if self.filled.get() == Some(fingerprint(&i.id)) {
            return;
        }
        self.filled.set(Some(fingerprint(&i.id)));
        self.name.clone().set_value(&i.name);
        self.memory.clone().set_value(&number(i.memory_mb));
        self.username.clone().set_value(&i.username);
        self.width.clone().set_value(&number(i.width));
        self.height.clone().set_value(&number(i.height));
        self.java.clone().set_value(&i.java_path);
        self.jvm.clone().set_value(&i.jvm_args);
        self.client.clone().set_value(i.use_client());
        self.repo.clone().set_value(&i.repo);
        self.pack.clone().set_value(&i.pack_name);
    }

    fn store(&self, ui: &Rc<Ui>) -> anyhow::Result<()> {
        let Some(mut i) = ui.selected() else {
            return Ok(());
        };
        let whole = |input: &Input, what: &str| -> anyhow::Result<u32> {
            let v = input.value();
            let v = v.trim();
            if v.is_empty() {
                return Ok(0);
            }
            v.parse().map_err(|_| anyhow::anyhow!("{what} must be a number"))
        };
        i.name = self.name.value();
        i.memory_mb = whole(&self.memory, "memory")?;
        i.username = self.username.value().trim().to_string();
        i.width = whole(&self.width, "window width")?;
        i.height = whole(&self.height, "window height")?;
        i.java_path = self.java.value().trim().to_string();
        i.jvm_args = self.jvm.value().trim().to_string();
        i.client = Some(self.client.value());
        let link = self.repo.value();
        let repo = if link.trim().is_empty() { String::new() } else { crate::pack::update::parse_repo(&link)? };
        let pack = self.pack.value().trim().to_string();
        // Another source: what is installed says nothing about its releases.
        if repo != i.repo || !pack.eq_ignore_ascii_case(&i.pack_name) {
            i.pack_tag.clear();
            i.pack_date.clear();
        }
        (i.repo, i.pack_name) = (repo, pack);
        i.validate()?;
        if !i.java_path.is_empty() && !std::path::Path::new(&i.java_path).is_file() {
            anyhow::bail!("Java path does not point to a file");
        }
        ui.l.store.save(&i)?;
        self.filled.set(None);
        ui.refresh(None);
        Ok(())
    }

    /// The selected instance, unless a task is using it.
    fn idle(ui: &Rc<Ui>) -> Option<Instance> {
        let i = ui.selected()?;
        if ui.l.tasks.busy(&i.id) {
            dialogs::message("Wait for the download to finish, or stop the game first.");
            return None;
        }
        Some(i)
    }

    pub fn wire(&self, ui: &Rc<Ui>) {
        let (tab, u) = (self.clone(), ui.clone());
        self.save.clone().set_callback(move |_| {
            if let Err(e) = tab.store(&u) {
                dialogs::error(&e);
            }
        });
        let java = self.java.clone();
        self.browse.clone().set_callback(move |_| {
            if let Some(p) = dialogs::pick_file("") {
                java.clone().set_value(&p.to_string_lossy());
            }
        });
        let u = ui.clone();
        self.recheck.clone().set_callback(move |_| u.start(false));
        let u = ui.clone();
        self.set_icon.clone().set_callback(move |_| {
            let Some(id) = u.selected_id() else {
                return;
            };
            if let Some(p) = dialogs::pick_file(dialogs::IMAGES) {
                if let Err(e) = make_icon(&p).and_then(|png| u.l.store.set_icon(&id, Some(&png))) {
                    dialogs::error(&e);
                }
                u.refresh(None);
            }
        });
        let u = ui.clone();
        self.clear_icon.clone().set_callback(move |_| {
            if let Some(id) = u.selected_id() {
                if let Err(e) = u.l.store.set_icon(&id, None) {
                    dialogs::error(&e);
                }
                u.refresh(None);
            }
        });
        let u = ui.clone();
        self.duplicate.clone().set_callback(move |_| {
            let Some(i) = Self::idle(&u) else {
                return;
            };
            let Some(name) = dialogs::ask("Name for the copy", &format!("{} copy", i.name)) else {
                return;
            };
            let (l, u) = (u.l.clone(), u.clone());
            spawn(
                move || l.store.duplicate(&i.id, &name),
                move |result| match result {
                    Ok(copy) => u.refresh(Some(copy.id)),
                    Err(e) => dialogs::error(&e),
                },
            );
        });
        let u = ui.clone();
        self.delete.clone().set_callback(move |_| {
            let Some(i) = Self::idle(&u) else {
                return;
            };
            // A linked instance's files belong to the other launcher and stay.
            let (question, action) = if i.linked() {
                (format!("Remove \"{}\" from Pioneers?\nIts worlds and mods stay in {}.", i.name, i.source), "Remove")
            } else {
                (format!("Delete \"{}\" and ALL its worlds, mods and settings?\nThis cannot be undone.", i.name), "Delete")
            };
            if !dialogs::confirm(&question, action) {
                return;
            }
            let (l, u) = (u.l.clone(), u.clone());
            spawn(
                move || l.delete(&i.id),
                move |result| {
                    if let Err(e) = result {
                        dialogs::error(&e);
                    }
                    u.refresh(None);
                },
            );
        });
    }
}
