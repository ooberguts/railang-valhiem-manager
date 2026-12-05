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
    Import(PathBuf),
    Update,
}

#[derive(Default)]
struct Ui {
    window: nwg::Window,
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
    note: nwg::Label,
    install: nwg::Button,
    refresh: nwg::Button,
    packages: nwg::Button,
    armory: nwg::Button,
    update: nwg::Button,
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
        self.list.clear();
        match self.installer().and_then(|i| i.snapshot()) {
            Ok(snapshot) => {
                self.loader.set_text(if snapshot.loader_present {
                    "BepInEx loader: present"
                } else {
                    "BepInEx loader: missing"
                });
                for row in snapshot.rows {
                    self.list.insert_items_row(
                        None,
                        &[
                            row.name.as_str(),
                            row.installed.as_str(),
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
    fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        for button in [
            &self.install,
            &self.refresh,
            &self.packages,
            &self.armory,
            &self.update,
            &self.browse,
            &self.base_browse,
        ] {
            button.set_enabled(!busy);
        }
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
                Work::Import(path) => crate::import_armory_zip(&installer, &path).map(|_| {
                    report(
                        "Armory ZIP imported. Choose Download & install to apply it.".to_owned(),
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
    nwg::Window::builder()
        .size((800, 700))
        .position((200, 100))
        .title("Railang Valhiem Manager")
        .flags(
            nwg::WindowFlags::WINDOW | nwg::WindowFlags::VISIBLE | nwg::WindowFlags::MINIMIZE_BOX,
        )
        .build(&mut ui.window)?;
    nwg::Font::builder()
        .family("Segoe UI")
        .size(22)
        .weight(600)
        .build(&mut ui.title_font)?;
    nwg::Font::builder()
        .family("Segoe UI")
        .size(15)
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
    label!(title, "Railang Valhiem Manager", 24, 18, 570, 36);
    ui.title.set_font(Some(&ui.title_font));
    label!(
        version,
        concat!("Version ", env!("CARGO_PKG_VERSION")),
        666,
        27,
        100,
        20
    );
    label!(
        subtitle,
        "Install the mods required by Fimbulsaga.",
        26,
        56,
        730,
        24
    );
    label!(game_label, "Valheim folder", 26, 91, 700, 22);
    nwg::TextInput::builder()
        .text(&defaults.game.to_string_lossy())
        .position((26, 115))
        .size((620, 28))
        .parent(&ui.window)
        .build(&mut ui.game)?;
    button!(browse, "Browse...", 654, 115, 112, 28);
    label!(base_label, "Client mod ZIP (optional)", 26, 151, 700, 22);
    nwg::TextInput::builder()
        .position((26, 175))
        .size((620, 28))
        .parent(&ui.window)
        .build(&mut ui.base)?;
    button!(base_browse, "Browse...", 654, 175, 112, 28);
    label!(heading, "Mod status", 26, 219, 350, 27);
    ui.heading.set_font(Some(&ui.heading_font));
    label!(loader, "Checking loader...", 440, 224, 326, 22);
    nwg::ListView::builder()
        .position((26, 250))
        .size((740, 220))
        .list_style(nwg::ListViewStyle::Detailed)
        .parent(&ui.window)
        .build(&mut ui.list)?;
    for (name, width) in [("Package", 250), ("Installed status", 255), ("Source", 210)] {
        ui.list.insert_column(nwg::InsertListViewColumn {
            text: Some(name.into()),
            width: Some(width),
            ..Default::default()
        });
    }
    label!(
        note,
        "Fimbul Armory requires a local ZIP. Import the server-provided ZIP below.",
        26,
        479,
        740,
        24
    );
    button!(install, "Download && install", 26, 510, 190, 42);
    button!(refresh, "Check mods", 226, 510, 140, 42);
    button!(armory, "Import Armory ZIP", 376, 510, 160, 42);
    button!(packages, "Packages folder", 546, 510, 150, 42);
    button!(update, "Update app", 26, 564, 140, 32);
    label!(status, "Ready.", 26, 613, 740, 38);
    nwg::ProgressBar::builder()
        .position((26, 653))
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
            E::OnButtonClick if handle == event_ui.install => event_ui.start(Work::Install),
            E::OnButtonClick if handle == event_ui.refresh => event_ui.start(Work::Check),
            E::OnButtonClick if handle == event_ui.update => event_ui.start(Work::Update),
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
