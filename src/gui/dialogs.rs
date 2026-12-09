//! Pop-up windows: messages, the EULA, new instance, import, settings, presets.

use super::background;
use super::list::{List, Row};
use super::theme::*;
use super::{parse_dimension, spawn, Ui};
use crate::core::Cancel;
use crate::import::{self, Found};
use crate::instance::Instance;
use crate::launcher::Launcher;
use crate::{loader, mc, preset};
use fltk::enums::{Color, FrameType};
use fltk::group::Group;
use fltk::prelude::*;
use fltk::text::{TextBuffer, TextDisplay, WrapMode};
use fltk::valuator::HorNiceSlider;
use fltk::window::DoubleWindow;
use fltk::{app, dialog};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

pub const IMAGES: &str = "Images\t*.{png,jpg,jpeg,gif,bmp,webp}";

pub fn message(txt: &str) {
    dialog::message_default(&esc(txt));
}

pub fn error(e: &anyhow::Error) {
    dialog::alert_default(&esc(&format!("{e:#}")));
}

pub fn confirm(question: &str, yes: &str) -> bool {
    dialog::choice2_default(&esc(question), "Cancel", yes, "") == Some(1)
}

pub fn ask(question: &str, value: &str) -> Option<String> {
    dialog::input_default(&esc(question), value).filter(|s| !s.trim().is_empty())
}

pub fn pick_file(filter: &str) -> Option<PathBuf> {
    let mut chooser = dialog::FileDialog::new(dialog::FileDialogType::BrowseFile);
    if !filter.is_empty() {
        chooser.set_filter(filter);
    }
    chooser.show();
    Some(chooser.filename()).filter(|p| !p.as_os_str().is_empty())
}

fn chosen(chooser: dialog::FileDialog) -> Option<PathBuf> {
    Some(chooser.filename()).filter(|p| !p.as_os_str().is_empty())
}

pub fn pick_folder() -> Option<PathBuf> {
    let mut chooser = dialog::FileDialog::new(dialog::FileDialogType::BrowseDir);
    chooser.show();
    chosen(chooser)
}

/// Asks where to save a file; the system dialog confirms replacing one.
pub fn pick_save(filter: &str, name: &str) -> Option<PathBuf> {
    let mut chooser = dialog::FileDialog::new(dialog::FileDialogType::BrowseSaveFile);
    chooser.set_filter(filter);
    chooser.set_option(dialog::FileDialogOptions::SaveAsConfirm | dialog::FileDialogOptions::UseFilterExt);
    chooser.set_preset_file(name);
    chooser.show();
    chosen(chooser)
}

fn modal(w: i32, h: i32, title: &str) -> DoubleWindow {
    Group::set_current(None::<&Group>);
    // Centred over the launcher, but kept on its display.
    let (mut x, mut y) = (0, 0);
    if let Some(over) = app::first_window() {
        let middle = (over.x() + over.w() / 2, over.y() + over.h() / 2);
        let (sx, sy, sw, sh) = app::screen_xywh(app::screen_num(middle.0, middle.1));
        x = (middle.0 - w / 2).min(sx + sw - w).max(sx);
        y = (middle.1 - h / 2).min(sy + sh - h - 40).max(sy + 30);
    }
    let mut d = DoubleWindow::new(x, y, w, h, None);
    d.set_label(title);
    d.set_color(rgb(PANEL));
    d.make_modal(true);
    d
}

/// Shows a dialog until it is closed, then frees it.
fn run(mut d: DoubleWindow) {
    d.end();
    d.show();
    while d.shown() {
        app::wait();
    }
    app::delete_widget(d);
}

fn at<W: WidgetExt>(mut w: W, x: i32, y: i32, width: i32, height: i32) -> W {
    w.resize(x, y, width, height);
    w
}

fn row_label(text_: &str, y: i32) {
    at(label(text_, 12, muted()), 12, y, 100, 24);
}

pub fn eula() -> bool {
    let (mx, my) = app::get_mouse();
    let (_, _, sw, sh) = app::screen_xywh(app::screen_num(mx, my));
    let (w, h) = (540.min(sw - 20), 420.min(sh - 80));
    let mut d = modal(w, h, "Pioneers MC — License agreement");
    let mut buffer = TextBuffer::default();
    buffer.set_text(&crate::eula::text());
    let mut view = at(TextDisplay::default(), 10, 10, w - 20, h - 56);
    view.set_buffer(buffer);
    view.wrap_mode(WrapMode::AtBounds, 0);
    view.set_frame(FrameType::FlatBox);
    view.set_color(field());
    view.set_text_color(text());
    view.set_text_size(12);
    let accepted = Rc::new(Cell::new(false));
    let mut yes = at(colored("I accept", accent()), w - 214, h - 38, 100, 28);
    let mut no = at(button("Decline"), w - 108, h - 38, 98, 28);
    let (a, mut win) = (accepted.clone(), d.clone());
    yes.set_callback(move |_| {
        a.set(true);
        win.hide();
    });
    let mut win = d.clone();
    no.set_callback(move |_| win.hide());
    d.make_resizable(false);
    run(d);
    accepted.get()
}

#[derive(Default)]
struct Draft {
    versions: Vec<String>,
    options: Vec<(&'static str, Vec<loader::Version>)>,
    /// Outdated lookups are ignored.
    generation: u32,
}

pub fn new_instance(ui: &Rc<Ui>) {
    let config = ui.l.config();
    let d = modal(370, 370, "New instance");
    row_label("Name", 12);
    let name = at(input(), 112, 12, 246, 24);
    row_label("Minecraft", 42);
    let version = at(choice(), 112, 42, 142, 24);
    let all = at(check("All versions", config.show_all_versions), 260, 42, 100, 24);
    row_label("Mod loader", 72);
    let kind = at(choice(), 112, 72, 246, 24);
    row_label("Loader build", 102);
    let build = at(choice(), 112, 102, 246, 24);
    row_label("Memory MB", 132);
    let mut memory = at(input(), 112, 132, 100, 24);
    memory.set_value(&config.default_memory_mb.to_string());
    let client = at(check("Use the Pioneers client", true), 108, 162, 250, 24);
    row_label("GitHub repo", 192);
    let repo = at(input(), 112, 192, 246, 24);
    row_label("Pack name", 222);
    let pack_name = at(input(), 112, 222, 246, 24);
    at(label("Optional. A repo sets the version and loader itself.", 11, muted()), 112, 248, 246, 16);
    row_label("Copy files from", 270);
    let from = at(input(), 112, 270, 178, 24);
    let mut browse = at(button("Browse"), 294, 270, 64, 24);
    let status = at(label("", 11, muted()), 12, 300, 346, 22);
    let mut create = at(colored("Create", accent()), 180, 332, 86, 28);
    let mut cancel = at(button("Cancel"), 272, 332, 86, 28);
    let target = from.clone();
    browse.set_callback(move |_| {
        if let Some(p) = pick_folder() {
            target.clone().set_value(&p.to_string_lossy());
        }
    });

    let draft: Rc<RefCell<Draft>> = Rc::default();

    let builds = {
        let (draft, kind, mut build) = (draft.clone(), kind.clone(), build.clone());
        Rc::new(RefCell::new(move || {
            let draft = draft.borrow();
            let list = (kind.value() > 0).then(|| draft.options.get(kind.value() as usize - 1)).flatten();
            match list {
                Some((_, list)) => {
                    let names: Vec<String> = list
                        .iter()
                        .map(|v| if v.recommended { format!("{} (recommended)", v.version) } else { v.version.clone() })
                        .collect();
                    set_items(&mut build, &names, list.iter().position(|v| v.recommended).unwrap_or(0));
                    build.activate();
                }
                None => {
                    build.clear();
                    build.set_value(-1);
                    build.deactivate();
                }
            }
            build.redraw();
        }))
    };

    let loaders = {
        let (l, draft, version, mut kind, mut status, builds) =
            (ui.l.clone(), draft.clone(), version.clone(), kind.clone(), status.clone(), builds.clone());
        Rc::new(RefCell::new(move || {
            let generation = {
                let mut d = draft.borrow_mut();
                d.generation += 1;
                d.options.clear();
                d.generation
            };
            set_items(&mut kind, &["None (vanilla)"], 0);
            kind.redraw();
            (builds.borrow_mut())();
            let Some(mcv) = draft.borrow().versions.get(version.value().max(0) as usize).cloned() else {
                return;
            };
            status.set_label("Looking for mod loaders…");
            app::redraw();
            let (l, draft, mut kind, mut status, builds) = (l.clone(), draft.clone(), kind.clone(), status.clone(), builds.clone());
            spawn(
                move || l.loader_options(&Cancel::default(), &mcv),
                move |found| {
                    if kind.was_deleted() || draft.borrow().generation != generation {
                        return;
                    }
                    let mut notes = Vec::new();
                    let mut options = Vec::new();
                    for (k, result) in found {
                        match result {
                            Ok(list) if !list.is_empty() => options.push((k, list)),
                            Ok(_) => {}
                            Err(_) => notes.push(format!("{} lookup failed", loader::display(k))),
                        }
                    }
                    let mut names = vec!["None (vanilla)".to_string()];
                    names.extend(options.iter().map(|(k, _)| loader::display(k).to_string()));
                    draft.borrow_mut().options = options;
                    set_items(&mut kind, &names, 0);
                    status.set_label(&notes.join(", "));
                    app::redraw();
                    (builds.borrow_mut())();
                },
            );
        }))
    };

    let versions = {
        let (l, draft, version, all, mut status, loaders) =
            (ui.l.clone(), draft.clone(), version.clone(), all.clone(), status.clone(), loaders.clone());
        Rc::new(RefCell::new(move || {
            let every = all.value();
            if every {
                status.set_label("Loading the version list…");
                app::redraw();
            }
            let (l, draft, mut version, mut status, loaders) = (l.clone(), draft.clone(), version.clone(), status.clone(), loaders.clone());
            let mut apply = move |ids: Vec<String>| {
                set_items(&mut version, &ids, 0);
                draft.borrow_mut().versions = ids;
                status.set_label("");
                app::redraw();
                (loaders.borrow_mut())();
            };
            if every {
                let l = l.clone();
                let mut apply = Some(apply);
                spawn(
                    move || l.versions(&Cancel::default(), true),
                    move |result| match result {
                        Ok(list) => {
                            if let Some(mut apply) = apply.take() {
                                apply(list.into_iter().map(|v| v.id).collect())
                            }
                        }
                        Err(e) => error(&e),
                    },
                );
            } else {
                apply(mc::SUPPORTED.iter().map(|s| s.to_string()).collect());
            }
        }))
    };

    let v = versions.clone();
    all.clone().set_callback(move |_| (v.borrow_mut())());
    let f = loaders.clone();
    version.clone().set_callback(move |_| (f.borrow_mut())());
    let b = builds.clone();
    kind.clone().set_callback(move |_| (b.borrow_mut())());

    let mut win = d.clone();
    cancel.set_callback(move |_| win.hide());
    let (u, win, draft_) = (ui.clone(), d.clone(), draft.clone());
    let (version_, kind_, build_) = (version.clone(), kind.clone(), build.clone());
    let mut status_ = status.clone();
    create.set_callback(move |button| {
        let typed = name.value().trim().to_string();
        let memory_mb = memory.value().trim().parse().unwrap_or(0);
        let link = repo.value().trim().to_string();
        let folder = from.value().trim().to_string();
        let instance = if link.is_empty() {
            let draft = draft_.borrow();
            let Some(mc_version) = draft.versions.get(version_.value().max(0) as usize).cloned() else {
                return;
            };
            let chosen = (kind_.value() > 0).then(|| draft.options.get(kind_.value() as usize - 1)).flatten();
            let (mut loader, mut loader_version) = (String::new(), String::new());
            if let Some((k, list)) = chosen {
                loader = k.to_string();
                loader_version = list.get(build_.value().max(0) as usize).map(|v| v.version.clone()).unwrap_or_default();
            }
            let fallback = if loader.is_empty() { mc_version.clone() } else { format!("{} {mc_version}", loader::display(&loader)) };
            Instance {
                name: if typed.is_empty() { fallback } else { typed },
                mc_version,
                loader,
                loader_version,
                memory_mb,
                client: Some(client.value()),
                ..Instance::default()
            }
        } else {
            Instance {
                name: typed,
                pack_name: pack_name.value().trim().to_string(),
                memory_mb,
                client: Some(client.value()),
                ..Instance::default()
            }
        };
        if !folder.is_empty() && !Path::new(&folder).is_dir() {
            return message("The folder to copy from does not exist.");
        }
        if !folder.is_empty() && !link.is_empty() {
            return message("Use either a GitHub repo or a folder to copy from, not both.");
        }
        button.deactivate();
        status_.set_label("Creating…");
        app::redraw();
        let (l, u, mut win, mut button, mut status) = (u.l.clone(), u.clone(), win.clone(), button.clone(), status_.clone());
        spawn(
            move || {
                let cancel = Cancel::default();
                if !link.is_empty() {
                    l.new_from_repo(&cancel, &link, instance).map(|(i, _)| i)
                } else if !folder.is_empty() {
                    let add_client = instance.use_client();
                    let found = Found {
                        source: "folder",
                        name: instance.name,
                        mc: instance.mc_version,
                        loader: instance.loader,
                        loader_version: instance.loader_version,
                        game: folder.into(),
                        memory_mb: instance.memory_mb,
                    };
                    l.migrate(&cancel, &found, add_client).map(|(i, _)| i)
                } else {
                    l.new_instance(&cancel, instance)
                }
            },
            move |result| match result {
                Ok(i) => {
                    if !win.was_deleted() {
                        win.hide();
                    }
                    u.refresh(Some(i.id));
                    u.show_tab(0);
                }
                Err(e) => {
                    if !button.was_deleted() {
                        button.activate();
                        status.set_label("");
                        win.redraw();
                    }
                    error(&e);
                }
            },
        );
    });

    d.end();
    (versions.borrow_mut())();
    run(d);
}

pub fn import(ui: &Rc<Ui>) {
    let mut d = modal(460, 440, "Import");
    at(label("A modpack file (Modrinth or CurseForge)", 12, text()), 12, 8, 436, 20);
    row_label("GitHub repo", 32);
    let repo = at(input(), 112, 32, 336, 24);
    row_label("Pack name", 60);
    let pack_name = at(input(), 112, 60, 200, 24);
    let mut choose = at(button("Choose file…"), 332, 60, 116, 24);
    at(label("Repo and pack name are optional; with them the pack updates itself.", 11, muted()), 12, 88, 436, 18);

    at(label("From another launcher", 12, text()), 12, 116, 436, 20);
    let list = List::new(32, "Looking…");
    at(list.w.clone(), 12, 140, 436, 196);
    at(label("Play in place runs it from its own folder, so worlds and mods stay shared.", 11, muted()), 12, 340, 436, 18);
    at(label("Copy makes a separate instance here and leaves the original alone.", 11, muted()), 12, 356, 436, 18);
    let client = at(check("Add the Pioneers client mods", false), 12, 380, 436, 22);
    let mut link = at(colored("Play in place", accent()), 12, 408, 120, 26);
    let mut copy = at(button("Copy here"), 140, 408, 110, 26);
    let mut close = at(button("Close"), 362, 408, 86, 26);

    let found: Rc<RefCell<Vec<Found>>> = Rc::default();
    let (rows, kept, win) = (list.clone(), found.clone(), d.clone());
    spawn(
        || import::find(&import::Places::host()),
        move |all| {
            if win.was_deleted() {
                return;
            }
            rows.set_empty("No instances of other launchers found. For others, use New and \"Copy files from\".");
            rows.set(
                all.iter()
                    .map(|f| Row {
                        text: f.name.clone(),
                        sub: format!("{} · Minecraft {} · {}", f.source, f.mc.replace("latest-", "latest "), loader::display(&f.loader)),
                        icon: None,
                    })
                    .collect(),
                None,
            );
            *kept.borrow_mut() = all;
        },
    );

    let mut win = d.clone();
    close.set_callback(move |_| win.hide());

    let (u, mut win) = (ui.clone(), d.clone());
    choose.set_callback(move |_| {
        let Some(file) = pick_file("Modpacks\t*.{mrpack,zip}") else {
            return;
        };
        let (link, pack) = (repo.value(), pack_name.value());
        win.hide();
        importing(&u, move |l| l.import_pack(&Cancel::default(), &file, "", &link, &pack).map(|(i, _)| i.id));
    });
    let (u, mut win, rows, kept, add) = (ui.clone(), d.clone(), list.clone(), found.clone(), client.clone());
    link.set_callback(move |_| {
        let Some(chosen) = rows.selected().and_then(|n| kept.borrow().get(n).cloned()) else {
            return message("Pick an instance in the list first.");
        };
        let add = add.value();
        win.hide();
        importing(&u, move |l| l.link(&Cancel::default(), &chosen, add).map(|i| i.id));
    });
    let (u, mut win) = (ui.clone(), d.clone());
    copy.set_callback(move |_| {
        let Some(chosen) = list.selected().and_then(|n| found.borrow().get(n).cloned()) else {
            return message("Pick an instance in the list first.");
        };
        let add = client.value();
        win.hide();
        importing(&u, move |l| l.migrate(&Cancel::default(), &chosen, add).map(|(i, _)| i.id));
    });
    d.make_resizable(false);
    run(d);
}

/// Runs an import in the background, with the sidebar button showing it.
fn importing(ui: &Rc<Ui>, work: impl FnOnce(Arc<Launcher>) -> anyhow::Result<String> + Send + 'static) {
    let mut button = ui.import_button();
    button.set_label("Importing…");
    button.deactivate();
    app::redraw();
    let (l, ui) = (ui.l.clone(), ui.clone());
    spawn(
        move || work(l),
        move |result| {
            button.set_label("Import");
            button.activate();
            app::redraw();
            match result {
                Ok(id) => {
                    ui.refresh(Some(id));
                    ui.show_tab(0);
                }
                Err(e) => error(&e),
            }
        },
    );
}

/// Copies the picture into the data folder (so it can be moved or deleted
/// afterwards) and removes earlier copies. None removes the background.
fn keep_background(root: &Path, source: Option<&Path>) -> anyhow::Result<String> {
    let mut kept = None;
    if let Some(source) = source {
        let ext = source.extension().and_then(|e| e.to_str()).unwrap_or("img").to_lowercase();
        let target = root.join(format!("background-{}.{ext}", chrono::Utc::now().timestamp_millis()));
        std::fs::copy(source, &target)?;
        kept = Some(target);
    }
    for entry in std::fs::read_dir(root)?.flatten() {
        let path = entry.path();
        let old = entry.file_name().to_string_lossy().starts_with("background-");
        if old && Some(&path) != kept.as_ref() {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(kept.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())
}

pub fn settings(ui: &Rc<Ui>) {
    let config = ui.l.config();
    let mut d = modal(440, 402, "Settings");
    row_label("Username", 12);
    let mut username = at(input(), 124, 12, 304, 24);
    username.set_value(&config.username);
    row_label("Memory MB", 42);
    let mut memory = at(input(), 124, 42, 100, 24);
    memory.set_value(&config.default_memory_mb.to_string());
    row_label("Java path", 72);
    let mut java = at(input(), 124, 72, 236, 24);
    java.set_value(&config.java_path);
    let mut browse = at(button("Browse"), 364, 72, 64, 24);
    row_label("CurseForge key", 102);
    let mut key = at(secret(), 124, 102, 304, 24);
    key.set_value(&config.curseforge_key);
    let all = at(check("Show all Minecraft versions for new instances", config.show_all_versions), 120, 130, 310, 24);

    let shown = |s: &str| if s.is_empty() { "40%".to_string() } else { s.to_string() };
    row_label("Window size", 162);
    let mut width = at(input(), 124, 162, 80, 24);
    width.set_value(&shown(&config.window_width));
    at(label("x", 12, muted()), 210, 162, 10, 24);
    let mut height = at(input(), 224, 162, 80, 24);
    height.set_value(&shown(&config.window_height));
    at(label("wide x high", 11, muted()), 312, 162, 116, 24);
    at(label("Percent of the display (40%) or pixels (900).", 11, muted()), 124, 188, 304, 18);

    row_label("Background", 214);
    let current = if config.background.is_empty() { "None" } else { "Custom picture" };
    let file = at(label(current, 12, text()), 124, 214, 150, 24);
    let mut choose = at(button("Choose"), 278, 214, 72, 24);
    let mut remove = at(button("Remove"), 354, 214, 74, 24);
    at(label("PNG, JPEG, BMP, WebP or animated GIF.", 11, muted()), 124, 240, 304, 18);
    row_label("Darken", 266);
    let mut dim = at(HorNiceSlider::default(), 124, 266, 304, 24);
    dim.set_bounds(0.0, 90.0);
    dim.set_step(5.0, 1);
    dim.set_value(config.background_dim as f64);
    dim.set_color(field());
    dim.set_selection_color(Color::from_rgb(120, 128, 142));

    row_label("Window icon", 296);
    let current = if u_icon(ui).is_file() { "Custom picture" } else { "Default" };
    let icon_name = at(label(current, 12, text()), 124, 296, 150, 24);
    let mut icon_choose = at(button("Choose"), 278, 296, 72, 24);
    let mut icon_remove = at(button("Remove"), 354, 296, 74, 24);

    let official = at(check("Play through the Minecraft Launcher (signs you in)", config.official_launcher), 120, 328, 310, 24);
    official.clone().set_tooltip("Play installs the instance there; choose it and press Play in the Minecraft Launcher");

    let mut save = at(colored("Save", accent()), 250, 364, 86, 28);
    let mut cancel = at(button("Cancel"), 342, 364, 86, 28);

    // As for the background: None is unchanged, Some(None) the default.
    let icon: Rc<RefCell<Option<Option<Vec<u8>>>>> = Rc::default();
    let (i, mut f, mut win) = (icon.clone(), icon_name.clone(), d.clone());
    icon_choose.set_callback(move |_| {
        let Some(path) = pick_file(IMAGES) else {
            return;
        };
        match background::make_icon(&path) {
            Ok(png) => {
                f.set_label(&esc(&path.file_name().unwrap_or_default().to_string_lossy()));
                *i.borrow_mut() = Some(Some(png));
                win.redraw();
            }
            Err(e) => error(&e),
        }
    });
    let (i, mut f, mut win) = (icon.clone(), icon_name.clone(), d.clone());
    icon_remove.set_callback(move |_| {
        f.set_label("Default");
        *i.borrow_mut() = Some(None);
        win.redraw();
    });

    let target = java.clone();
    browse.set_callback(move |_| {
        if let Some(p) = pick_file("") {
            target.clone().set_value(&p.to_string_lossy());
        }
    });

    // None: unchanged. Some(None): remove. Some(Some(file)): use this one.
    let picture: Rc<RefCell<Option<Option<PathBuf>>>> = Rc::default();
    let (p, mut f, mut win) = (picture.clone(), file.clone(), d.clone());
    choose.set_callback(move |_| {
        let Some(path) = pick_file(IMAGES) else {
            return;
        };
        match background::check(&path) {
            Ok(()) => {
                f.set_label(&esc(&path.file_name().unwrap_or_default().to_string_lossy()));
                *p.borrow_mut() = Some(Some(path));
                win.redraw();
            }
            Err(e) => error(&e),
        }
    });
    let (p, mut f, mut win) = (picture.clone(), file.clone(), d.clone());
    remove.set_callback(move |_| {
        f.set_label("None");
        *p.borrow_mut() = Some(None);
        win.redraw();
    });

    let mut win = d.clone();
    cancel.set_callback(move |_| win.hide());

    let (u, mut win) = (ui.clone(), d.clone());
    save.set_callback(move |_| {
        let before = u.l.config();
        let mut c = before.clone();
        c.username = username.value().trim().to_string();
        let Ok(mb) = memory.value().trim().parse() else {
            return message("Memory must be a number of megabytes.");
        };
        c.default_memory_mb = mb;
        c.java_path = java.value().trim().to_string();
        c.curseforge_key = key.value().trim().to_string();
        c.show_all_versions = all.value();
        c.official_launcher = official.value();
        c.window_width = width.value().trim().to_string();
        c.window_height = height.value().trim().to_string();
        if parse_dimension(&c.window_width, 1000).is_none() || parse_dimension(&c.window_height, 1000).is_none() {
            return message("Window size must be a percentage such as 40% or a number of pixels.");
        }
        c.background_dim = dim.value() as u8;
        let resize = c.window_width != before.window_width || c.window_height != before.window_height;
        // Validate everything before touching the picture files.
        if let Err(e) = u.l.set_config(c.clone()) {
            return error(&e);
        }
        if let Some(choice) = picture.borrow().as_ref() {
            u.release_background();
            let saved = keep_background(&u.l.dirs.root, choice.as_deref()).and_then(|kept| {
                c.background = kept;
                u.l.set_config(c.clone())
            });
            if let Err(e) = saved {
                error(&e);
            }
        }
        if let Some(choice) = icon.borrow().as_ref() {
            let path = u_icon(&u);
            let saved = match choice {
                Some(png) => std::fs::write(path, png),
                None => std::fs::remove_file(path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
            };
            if let Err(e) = saved {
                error(&e.into());
            }
            u.apply_icon();
        }
        u.apply_config(resize);
        win.hide();
    });
    d.make_resizable(false);
    run(d);
}

fn u_icon(ui: &Rc<Ui>) -> PathBuf {
    super::window_icon(&ui.l.dirs.root)
}

pub fn save_preset(ui: &Rc<Ui>, shaders: bool) {
    let Some(instance) = ui.selected() else {
        return;
    };
    let game = ui.l.store.game_dir(&instance.id);
    let items = if shaders { preset::shaders(&game) } else { preset::common(&game) };
    if shaders && items.is_empty() {
        return message("This instance has no shader packs or shader settings yet.");
    }
    let rows = items.len() as i32;
    let mut d = modal(360, 150 + rows * 24, "Save preset");
    row_label("Name", 12);
    let name = at(input(), 74, 12, 274, 24);
    let boxes: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(n, item)| at(check(&item.label(), shaders || item.mode == preset::KEYS), 70, 42 + n as i32 * 24, 270, 22))
        .collect();
    let y = 46 + rows * 24;
    at(label("Other files or folders (comma separated):", 11, muted()), 12, y, 336, 18);
    let extra = at(input(), 12, y + 20, 336, 24);
    let mut save = at(colored("Save", accent()), 170, y + 60, 86, 28);
    let mut cancel = at(button("Cancel"), 262, y + 60, 86, 28);
    let mut win = d.clone();
    cancel.set_callback(move |_| win.hide());
    let (u, mut win) = (ui.clone(), d.clone());
    save.set_callback(move |_| {
        let mut chosen: Vec<preset::Item> = items.iter().zip(&boxes).filter(|(_, b)| b.value()).map(|(i, _)| i.clone()).collect();
        chosen.extend(extra.value().split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| preset::Item::new(s, preset::COPY)));
        match u.l.save_preset(name.value().trim(), &instance.id, &chosen) {
            Ok(_) => {
                win.hide();
                u.show_tab(2);
            }
            Err(e) => error(&e),
        }
    });
    d.make_resizable(false);
    run(d);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_background_is_copied_replaced_and_removed() {
        let root = crate::testutil::temp("bg-root");
        let from = crate::testutil::temp("bg-from").join("Photo.PNG");
        std::fs::write(&from, "one").unwrap();
        std::fs::write(root.join("config.json"), "{}").unwrap();
        let first = keep_background(&root, Some(&from)).unwrap();
        assert!(first.ends_with(".png"));
        std::fs::remove_file(&from).unwrap();
        assert!(Path::new(&first).is_file());
        std::thread::sleep(std::time::Duration::from_millis(5));
        std::fs::write(&from, "two").unwrap();
        let second = keep_background(&root, Some(&from)).unwrap();
        assert!(!Path::new(&first).exists() && Path::new(&second).is_file());
        assert_eq!(keep_background(&root, None).unwrap(), "");
        assert!(!Path::new(&second).exists() && root.join("config.json").is_file());
    }
}
