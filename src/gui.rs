use crate::installer::{Installer, Result};
use native_windows_gui as nwg;
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::mpsc,
    thread,
};

enum Message {
    Progress(String),
    Done {
        result: std::result::Result<bool, String>,
        refresh: bool,
    },
}

enum Work {
    Check,
    Install,
    InstallSelected(String),
    Import(PathBuf),
    Update,
}

#[derive(Default)]
struct Ui {
    window: nwg::Window,
    landscape: nwg::ImageFrame,
    landscape_bitmap: nwg::Bitmap,
    title: nwg::Label,
    version: nwg::Label,
    subtitle: nwg::Label,
    game_label: nwg::Label,
    game: nwg::TextInput,
    browse: nwg::Button,
    base_label: nwg::Label,
    base: nwg::TextInput,
    base_browse: nwg::Button,
    heading: nwg::Label,
    loader: nwg::Label,
    list: nwg::ListView,
    col_mod: nwg::Label,
    col_installed: nwg::Label,
    col_target: nwg::Label,
    col_source: nwg::Label,
    selection: nwg::Label,
    row_keys: RefCell<Vec<String>>,
    note: nwg::Label,
    install: nwg::Button,
    install_selected: nwg::Button,
    refresh: nwg::Button,
    packages: nwg::Button,
    armory: nwg::Button,
    update: nwg::Button,
    launch_modded: nwg::Button,
    launch_vanilla: nwg::Button,
    status: nwg::Label,
    progress: nwg::ProgressBar,
    notice: nwg::Notice,
    folder_dialog: nwg::FileDialog,
    zip_dialog: nwg::FileDialog,
    title_font: nwg::Font,
    heading_font: nwg::Font,
    busy: Cell<bool>,
    receiver: RefCell<Option<mpsc::Receiver<Message>>>,
}

impl Ui {
    fn installer(&self) -> Result<Installer> {
        let mut installer = Installer::defaults()?;
        installer.game = PathBuf::from(self.game.text().trim());
        installer.base = PathBuf::from(self.base.text().trim());
        Ok(installer)
    }
    fn refresh_snapshot(&self) {
        self.row_keys.borrow_mut().clear();
        self.list.clear();
        self.update_selection();
        match self.installer().and_then(|i| i.snapshot()) {
            Ok(snapshot) => {
                self.armory.set_visible(
                    snapshot
                        .rows
                        .iter()
                        .any(|row| row.key.eq_ignore_ascii_case("FimbulArmory")),
                );
                self.loader.set_text(if snapshot.loader_present {
                    "BepInEx loader: present"
                } else {
                    "BepInEx loader: missing"
                });
                for row in snapshot.rows {
                    self.row_keys.borrow_mut().push(row.key);
                    self.list.insert_items_row(
                        None,
                        &[
                            row.name.as_str(),
                            row.installed.as_str(),
                            row.target.as_str(),
                            row.source.as_str(),
                        ],
                    );
                }
            }
            Err(e) => {
                self.loader
                    .set_text("Select your Valheim folder to view mod status.");
                self.status.set_text(&format!("{e}"));
            }
        }
    }
    fn update_selection(&self) {
        let selected = self.list.selected_item();
        let valid = selected
            .and_then(|i| self.row_keys.borrow().get(i).cloned())
            .is_some();
        self.install_selected.set_enabled(!self.busy.get() && valid);
        self.selection.set_text(if valid {
            "A mod is selected."
        } else {
            "Select a mod to install or update it individually."
        });
    }
    fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        for button in [
            &self.install,
            &self.refresh,
            &self.packages,
            &self.armory,
            &self.update,
            &self.launch_modded,
            &self.launch_vanilla,
            &self.browse,
            &self.base_browse,
        ] {
            button.set_enabled(!busy);
        }
        self.list.set_enabled(!busy);
        self.update_selection();
        self.game.set_enabled(!busy);
        self.base.set_enabled(!busy);
        self.progress.set_visible(busy);
        self.progress.set_marquee(busy, 30);
    }
    fn start(&self, work: Work) {
        let installer = match self.installer() {
            Ok(i) => i,
            Err(e) => {
                self.status.set_text(&e.to_string());
                return;
            }
        };
        self.set_busy(true);
        self.status.set_text(match &work {
            Work::Check => "Checking mod status...",
            Work::Install => "Preparing installation...",
            Work::InstallSelected(_) => "Preparing selected mod...",
            Work::Import(_) => "Validating the Armory ZIP...",
            Work::Update => "Checking for app updates...",
        });
        let (tx, rx) = mpsc::channel();
        *self.receiver.borrow_mut() = Some(rx);
        let notice = self.notice.sender();
        thread::spawn(move || {
            let mut report = |line: String| {
                let _ = tx.send(Message::Progress(line));
                notice.notice();
            };
            let refresh = !matches!(&work, Work::Update);
            let result = match work {
                Work::Check => installer.check_with(&mut report).map(|_| false),
                Work::Install => installer.install_with(&mut report).map(|_| false),
                Work::InstallSelected(key) => installer
                    .install_selected_with(&key, &mut report)
                    .map(|_| false),
                Work::Import(path) => crate::import_armory_zip(&installer, &path).map(|_| {
                    report(
                        "Armory ZIP imported. Install Armory or install all to apply it."
                            .to_owned(),
                    );
                    false
                }),
                Work::Update => crate::update::check_and_apply_with(true, &mut report),
            }
            .map_err(|e| e.to_string());
            let _ = tx.send(Message::Done { result, refresh });
            notice.notice();
        });
    }
    fn receive(&self) {
        let messages: Vec<_> = self
            .receiver
            .borrow()
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for message in messages {
            match message {
                Message::Progress(text) => self.status.set_text(&text),
                Message::Done {
                    result: Ok(true), ..
                } => {
                    self.status.set_text("Update ready. Restarting the app...");
                    nwg::stop_thread_dispatch();
                }
                Message::Done {
                    result: Ok(false),
                    refresh,
                } => {
                    self.set_busy(false);
                    if refresh {
                        self.refresh_snapshot();
                    }
                }
                Message::Done {
                    result: Err(error),
                    refresh,
                } => {
                    self.set_busy(false);
                    if refresh {
                        self.refresh_snapshot();
                    }
                    self.status.set_text(&format!("Error: {error}"));
                    nwg::modal_error_message(&self.window, "Could not complete the action", &error);
                }
            }
        }
    }
}

pub fn run() -> Result<()> {
    nwg::init()?;
    nwg::Font::set_global_family("Segoe UI")?;
    let defaults = Installer::defaults()?;
    let mut ui = Ui::default();
    let resources = nwg::EmbedResource::load(None)?;
    let app_icon = nwg::Icon::from_embed(&resources, Some(1), None)?;
    nwg::Window::builder()
        .icon(Some(&app_icon))
        .size((800, 730))
        .position((200, 100))
        .title("Railang Valhiem Manager")
        .flags(
            nwg::WindowFlags::WINDOW | nwg::WindowFlags::VISIBLE | nwg::WindowFlags::MINIMIZE_BOX,
        )
        .build(&mut ui.window)?;
    nwg::Font::builder()
        .family("Georgia")
        .size(24)
        .weight(600)
        .build(&mut ui.title_font)?;
    nwg::Font::builder()
        .family("Segoe UI")
        .size(16)
        .weight(600)
        .build(&mut ui.heading_font)?;
    macro_rules! label {
        ($field:ident,$text:expr,$x:expr,$y:expr,$w:expr,$h:expr) => {
            nwg::Label::builder()
                .text($text)
                .position(($x, $y))
                .size(($w, $h))
                .parent(&ui.window)
                .build(&mut ui.$field)?;
        };
    }
    macro_rules! button {
        ($field:ident,$text:expr,$x:expr,$y:expr,$w:expr,$h:expr) => {
            nwg::Button::builder()
                .text($text)
                .position(($x, $y))
                .size(($w, $h))
                .parent(&ui.window)
                .build(&mut ui.$field)?;
        };
    }
    let banner_path =
        std::env::temp_dir().join(format!("railang-banner-{}.png", std::process::id()));
    std::fs::write(&banner_path, include_bytes!("../assets/fjord.png"))?;
    let banner_result = nwg::Bitmap::builder()
        .source_file(banner_path.to_str())
        .size(Some((306, 102)))
        .build(&mut ui.landscape_bitmap);
    let _ = std::fs::remove_file(&banner_path);
    banner_result?;
    nwg::ImageFrame::builder()
        .position((460, 16))
        .size((306, 102))
        .bitmap(Some(&ui.landscape_bitmap))
        .parent(&ui.window)
        .build(&mut ui.landscape)?;
    label!(title, "Fimbulsaga", 26, 30, 400, 36);
    ui.title.set_font(Some(&ui.title_font));
    label!(
        version,
        concat!("Version ", env!("CARGO_PKG_VERSION")),
        26,
        94,
        190,
        20
    );
    label!(subtitle, "VALHEIM MOD MANAGER", 26, 68, 400, 24);
    label!(game_label, "GAME FOLDER", 26, 142, 700, 22);
    nwg::TextInput::builder()
        .text(&defaults.game.to_string_lossy())
        .position((26, 166))
        .size((620, 28))
        .parent(&ui.window)
        .build(&mut ui.game)?;
    button!(browse, "Browse...", 654, 166, 112, 28);
    label!(base_label, "CLIENT MOD ZIP  ·  OPTIONAL", 26, 202, 700, 22);
    nwg::TextInput::builder()
        .position((26, 226))
        .size((620, 28))
        .parent(&ui.window)
        .build(&mut ui.base)?;
    button!(base_browse, "Browse...", 654, 226, 112, 28);
    label!(heading, "Your mods", 26, 267, 350, 27);
    ui.heading.set_font(Some(&ui.heading_font));
    label!(loader, "Checking loader...", 440, 272, 326, 22);
    label!(col_mod, "MOD", 30, 296, 235, 20);
    label!(col_installed, "INSTALLED", 265, 296, 165, 20);
    label!(col_target, "TARGET", 430, 296, 140, 20);
    label!(col_source, "SOURCE", 570, 296, 185, 20);
    nwg::ListView::builder()
        .position((26, 316))
        .size((740, 200))
        .background_color([245, 242, 234])
        .text_color([36, 47, 43])
        .flags(
            nwg::ListViewFlags::VISIBLE
                | nwg::ListViewFlags::SINGLE_SELECTION
                | nwg::ListViewFlags::TAB_STOP
                | nwg::ListViewFlags::ALWAYS_SHOW_SELECTION,
        )
        .ex_flags(nwg::ListViewExFlags::FULL_ROW_SELECT)
        .list_style(nwg::ListViewStyle::Detailed)
        .parent(&ui.window)
        .build(&mut ui.list)?;
    for (name, width) in [
        ("Mod", 235),
        ("Installed", 165),
        ("Target", 140),
        ("Source", 175),
    ] {
        ui.list.insert_column(nwg::InsertListViewColumn {
            text: Some(name.into()),
            width: Some(width),
            ..Default::default()
        });
    }
    label!(
        note,
        "Mod versions follow the Fimbulsaga client profile.",
        26,
        520,
        740,
        24
    );
    label!(
        selection,
        "Select a mod to install or update it individually.",
        26,
        543,
        740,
        20
    );
    button!(install, "Install / update all", 26, 567, 180, 42);
    button!(
        install_selected,
        "Install / update selected",
        216,
        567,
        200,
        42
    );
    button!(refresh, "Check mods", 426, 567, 120, 42);
    button!(armory, "Import Armory ZIP", 556, 567, 160, 42);
    ui.armory.set_visible(false);
    button!(packages, "Packages", 26, 622, 120, 34);
    button!(update, "Update app", 156, 622, 120, 34);
    button!(launch_modded, "Play modded", 486, 618, 135, 42);
    button!(launch_vanilla, "Play vanilla", 631, 618, 135, 42);
    label!(status, "Ready.", 26, 668, 740, 24);
    nwg::ProgressBar::builder()
        .position((26, 698))
        .size((740, 7))
        .flags(nwg::ProgressBarFlags::MARQUEE)
        .parent(&ui.window)
        .build(&mut ui.progress)?;
    nwg::Notice::builder()
        .parent(&ui.window)
        .build(&mut ui.notice)?;
    nwg::FileDialog::builder()
        .title("Choose the Valheim folder")
        .action(nwg::FileDialogAction::OpenDirectory)
        .build(&mut ui.folder_dialog)?;
    nwg::FileDialog::builder()
        .title("Choose a ZIP file")
        .action(nwg::FileDialogAction::Open)
        .filters("ZIP files(*.zip)")
        .build(&mut ui.zip_dialog)?;
    let ui = Rc::new(ui);
    ui.refresh_snapshot();
    let event_ui = Rc::clone(&ui);
    let handler = nwg::full_bind_event_handler(&ui.window.handle, move |event, data, handle| {
        use nwg::Event as E;
        match event {
            E::OnWindowClose if handle == event_ui.window => {
                if event_ui.busy.get() {
                    if let nwg::EventData::OnWindowClose(close) = data {
                        close.close(false);
                    }
                    nwg::modal_info_message(
                        &event_ui.window,
                        "Working",
                        "Please wait for the current operation to finish.",
                    );
                } else {
                    nwg::stop_thread_dispatch();
                }
            }
            E::OnNotice if handle == event_ui.notice => event_ui.receive(),
            E::OnListViewItemChanged if handle == event_ui.list => event_ui.update_selection(),
            E::OnButtonClick if handle == event_ui.install_selected => {
                let key = event_ui
                    .list
                    .selected_item()
                    .and_then(|i| event_ui.row_keys.borrow().get(i).cloned());
                if let Some(key) = key {
                    event_ui.start(Work::InstallSelected(key));
                }
            }
            E::OnButtonClick if handle == event_ui.install => event_ui.start(Work::Install),
            E::OnButtonClick if handle == event_ui.refresh => event_ui.start(Work::Check),
            E::OnButtonClick if handle == event_ui.update => event_ui.start(Work::Update),
            E::OnButtonClick
                if handle == event_ui.launch_modded || handle == event_ui.launch_vanilla =>
            {
                let modded = handle == event_ui.launch_modded;
                match crate::launch_valheim(modded) {
                    Ok(()) => event_ui.status.set_text(if modded {
                        "Steam is starting Valheim with mods."
                    } else {
                        "Steam is starting vanilla Valheim."
                    }),
                    Err(error) => {
                        nwg::modal_error_message(
                            &event_ui.window,
                            "Could not start Valheim",
                            &error.to_string(),
                        );
                    }
                }
            }
            E::OnButtonClick if handle == event_ui.packages => {
                if let Err(e) = event_ui.installer().and_then(|i| i.open_packages()) {
                    nwg::modal_error_message(&event_ui.window, "Packages folder", &e.to_string());
                }
            }
            E::OnButtonClick if handle == event_ui.browse => {
                if event_ui.folder_dialog.run(Some(&event_ui.window)) {
                    if let Ok(path) = event_ui.folder_dialog.get_selected_item() {
                        event_ui.game.set_text(&path.to_string_lossy());
                        event_ui.refresh_snapshot();
                    }
                }
            }
            E::OnButtonClick if handle == event_ui.base_browse => {
                if event_ui.zip_dialog.run(Some(&event_ui.window)) {
                    if let Ok(path) = event_ui.zip_dialog.get_selected_item() {
                        event_ui.base.set_text(&path.to_string_lossy());
                        event_ui.refresh_snapshot();
                    }
                }
            }
            E::OnButtonClick if handle == event_ui.armory => {
                if event_ui.zip_dialog.run(Some(&event_ui.window)) {
                    if let Ok(path) = event_ui.zip_dialog.get_selected_item() {
                        event_ui.start(Work::Import(path.into()));
                    }
                }
            }
            _ => {}
        }
    });
    nwg::dispatch_thread_events();
    nwg::unbind_event_handler(&handler);
    Ok(())
}
