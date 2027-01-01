mod browser;
mod icons;
use adw::prelude::*;
use arch_update_center::{
    check::{self, Package},
    session::{self, Event, Operation},
};
use browser::Browser;
use gtk::{
    Align,
    Orientation::{Horizontal, Vertical},
    gio, glib,
};
use std::{
    cell::{Cell, OnceCell},
    collections::HashMap,
    io::Write,
    rc::Rc,
    thread,
};

const ID: &str = "io.github.farah.archupdatecenter";
const REPO: &str = "https://github.com/eliasfarah/arch-update";

pub fn run() {
    let profile = std::env::var_os("ARCH_UPDATE_PROFILE").is_some();
    let app = adw::Application::builder().application_id(ID).build();
    let ui = OnceCell::new();
    app.connect_activate(move |app| {
        let center = ui.get_or_init(|| Center::new(app));
        center.window.present();
        if profile && let Some(clock) = center.window.frame_clock() {
            let handle = Rc::new(Cell::new(None));
            let disconnect = handle.clone();
            handle.set(Some(clock.connect_after_paint(move |clock| {
                if let Some(id) = disconnect.take() {
                    clock.disconnect(id);
                }
                println!("first-frame");
            })));
        }
        if center.state.get() == State::Idle {
            center.pages.set_visible_child_name("updates");
            center.refresh();
        }
    });
    app.run_with_args::<&str>(&[]);
}

fn label(text: &str, class: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .xalign(0.)
        .css_classes([class])
        .build()
}

fn scroll(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(child)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .min_content_height(100)
        .build()
}

fn list() -> gtk::ListBox {
    gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list", "packages"])
        .valign(Align::Start)
        .build()
}

fn row(p: &Package) -> adw::ActionRow {
    let r = adw::ActionRow::builder()
        .title(&p.name)
        .use_markup(false)
        .title_lines(1)
        .subtitle_lines(2)
        .subtitle_selectable(true)
        .activatable(false)
        .selectable(false)
        .build();
    if !p.new_version.is_empty() {
        r.set_subtitle(&format!("{}   →   {}", p.old_version, p.new_version));
    }
    r.add_prefix(&icons::package(&p.name, &p.group, ""));
    r
}

fn primary(text: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(text)
        .valign(Align::Center)
        .halign(Align::End)
        .css_classes(["suggested-action", "pill"])
        .build()
}

fn summary(title: &str, detail: &str, restart: bool) -> (gtk::Box, gtk::Label, gtk::Label) {
    let header = gtk::Box::new(Horizontal, 16);
    let icon = gtk::Image::from_icon_name(ID);
    icon.set_pixel_size(76);
    header.append(&icon);
    let titles = gtk::Box::new(Vertical, 4);
    titles.set_valign(Align::Center);
    let title = label(title, "summary-title");
    let subtitle = label(detail, "summary-detail");
    titles.append(&title);
    titles.append(&subtitle);
    if restart {
        let hint = gtk::Box::new(Horizontal, 5);
        hint.add_css_class("summary-detail");
        hint.set_tooltip_text(Some(
            "Reinicie o computador após instalar estas atualizações.",
        ));
        hint.append(&gtk::Image::from_icon_name("system-reboot-symbolic"));
        hint.append(&label("Reinício necessário", "caption"));
        titles.append(&hint);
    }
    header.append(&titles);
    (header, title, subtitle)
}

#[derive(PartialEq, Clone, Copy)]
enum State {
    Idle,
    Installing,
    Finished,
}

struct Center {
    window: adw::ApplicationWindow,
    content: gtk::Box,
    pages: adw::ViewStack,
    search: Rc<Browser>,
    installed: Rc<Browser>,
    progress_page: gtk::Box,
    refresh: gtk::Button,
    checking: Cell<bool>,
    generation: Cell<u64>,
    state: Cell<State>,
}

impl Center {
    fn new(app: &adw::Application) -> Rc<Self> {
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Central do Arch")
            .default_width(800)
            .default_height(700)
            .width_request(420)
            .height_request(480)
            .build();
        let provider = gtk::CssProvider::new();
        provider.load_from_string(include_str!("style.css"));
        gtk::style_context_add_provider_for_display(
            &WidgetExt::display(&window),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let root = adw::ToolbarView::new();
        window.set_content(Some(&root));
        let header = adw::HeaderBar::new();
        let pages = adw::ViewStack::new();
        let switcher = adw::ViewSwitcher::builder()
            .stack(&pages)
            .policy(adw::ViewSwitcherPolicy::Wide)
            .build();
        header.set_title_widget(Some(&switcher));
        let bottom = adw::ViewSwitcherBar::builder().stack(&pages).build();
        root.add_bottom_bar(&bottom);
        let compact =
            adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 650sp").unwrap());
        compact.add_setter(
            &header,
            "title-widget",
            Some(&adw::WindowTitle::new("Central do Arch", "").to_value()),
        );
        compact.add_setter(&bottom, "reveal", Some(&true.to_value()));
        window.add_breakpoint(compact);
        let refresh = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Procurar atualizações")
            .action_name("app.refresh")
            .build();
        header.pack_start(&refresh);
        let menu = gio::Menu::new();
        menu.append(Some("Sobre a Central de atualizações"), Some("app.about"));
        header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .menu_model(&menu)
                .tooltip_text("Menu principal")
                .build(),
        );
        root.add_top_bar(&header);
        let content = gtk::Box::new(Vertical, 16);
        let search = Browser::new(false);
        let installed = Browser::new(true);
        pages.add_titled_with_icon(
            &search.page,
            Some("search"),
            "Buscar",
            "system-search-symbolic",
        );
        pages.add_titled_with_icon(
            &installed.page,
            Some("installed"),
            "Instalados",
            "package-x-generic-symbolic",
        );
        pages.add_titled_with_icon(
            &content,
            Some("updates"),
            "Atualizações",
            "software-update-available-symbolic",
        );
        let layout = gtk::Box::builder()
            .orientation(Vertical)
            .spacing(16)
            .margin_top(14)
            .margin_bottom(22)
            .margin_start(24)
            .margin_end(24)
            .build();
        layout.append(&pages);
        pages.set_vexpand(true);
        let progress_page = gtk::Box::new(Vertical, 16);
        progress_page.set_visible(false);
        layout.append(&progress_page);
        for widget in [switcher.upcast_ref::<gtk::Widget>(), bottom.upcast_ref()] {
            pages
                .bind_property("visible", widget, "sensitive")
                .sync_create()
                .build();
        }
        root.set_content(Some(
            &adw::Clamp::builder()
                .maximum_size(740)
                .tightening_threshold(520)
                .child(&layout)
                .build(),
        ));
        let ui = Rc::new(Self {
            window,
            content,
            pages,
            search,
            installed,
            progress_page,
            refresh,
            checking: Cell::new(false),
            generation: Cell::new(0),
            state: Cell::new(State::Idle),
        });
        ui.search.connect(&ui);
        ui.installed.connect(&ui);
        ui.pages.connect_visible_child_name_notify(glib::clone!(
            #[weak]
            ui,
            move |_| ui.page_changed()
        ));
        let find = gio::SimpleAction::new("find", None);
        find.connect_activate(glib::clone!(
            #[weak]
            ui,
            move |_, _| {
                if ui.state.get() == State::Idle && ui.window.visible_dialog().is_none() {
                    ui.pages.set_visible_child_name("search");
                    ui.search.focus();
                }
            }
        ));
        app.add_action(&find);
        app.set_accels_for_action("app.find", &["<Control>k"]);
        let refresh = gio::SimpleAction::new("refresh", None);
        refresh.connect_activate(glib::clone!(
            #[weak]
            ui,
            move |_, _| ui.refresh()
        ));
        app.add_action(&refresh);
        app.set_accels_for_action("app.refresh", &["<Control>r", "F5"]);
        let about = gio::SimpleAction::new("about", None);
        about.connect_activate(glib::clone!(
            #[weak]
            ui,
            move |_, _| {
                adw::AboutDialog::builder()
                    .application_name("Central de atualizações do Arch")
                    .application_icon(ID)
                    .version(env!("CARGO_PKG_VERSION"))
                    .developer_name("Elias Farah")
                    .website(REPO)
                    .issue_url(format!("{REPO}/issues"))
                    .comments("Atualize o sistema e gerencie pacotes do Arch Linux e do AUR.")
                    .build()
                    .present(Some(&ui.window));
            }
        ));
        app.add_action(&about);
        ui.window.connect_close_request(glib::clone!(
            #[weak]
            ui,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |window| {
                if ui.state.get() != State::Installing {
                    return glib::Propagation::Proceed;
                }
                let dialog = adw::AlertDialog::builder()
                    .heading("Operação em andamento")
                    .body("Aguarde a operação terminar antes de fechar a Central.")
                    .build();
                dialog.add_response("ok", "Entendi");
                dialog.present(Some(window));
                glib::Propagation::Stop
            }
        ));
        ui
    }

    fn clear(&self) {
        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }
    }

    fn page_changed(self: &Rc<Self>) {
        let page = self.pages.visible_child_name();
        self.refresh.set_sensitive(
            self.state.get() == State::Idle
                && (page.as_deref() != Some("updates") || !self.checking.get()),
        );
        let browser = match page.as_deref() {
            Some("search") => &self.search,
            Some("installed") => &self.installed,
            _ => {
                self.refresh.set_tooltip_text(Some("Procurar atualizações"));
                if self.content.first_child().is_none() {
                    self.refresh_updates();
                }
                return;
            }
        };
        self.refresh.set_tooltip_text(Some("Recarregar pacotes"));
        browser.show();
    }

    fn refresh(self: &Rc<Self>) {
        if self.state.get() != State::Idle || self.window.visible_dialog().is_some() {
            return;
        }
        match self.pages.visible_child_name().as_deref() {
            Some("search") => self.search.reload(),
            Some("installed") => self.installed.reload(),
            _ => self.refresh_updates(),
        }
    }

    fn refresh_updates(self: &Rc<Self>) {
        if self.checking.replace(true) {
            return;
        }
        let generation = self.generation.get();
        if self.pages.visible_child_name().as_deref() == Some("updates") {
            self.refresh.set_sensitive(false);
        }
        self.status(
            "Buscando atualizações",
            "Consultando os repositórios do Arch Linux e o AUR…",
            false,
        );
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let result = query().await;
            if generation != ui.generation.get() {
                return;
            }
            ui.checking.set(false);
            if ui.state.get() == State::Idle {
                ui.refresh.set_sensitive(true);
            }
            match result {
                Ok(pkgs) if pkgs.is_empty() => ui.status(
                    "Sistema atualizado",
                    &format!("Última verificação às {}", time()),
                    false,
                ),
                Ok(pkgs) => ui.packages(pkgs),
                Err(e) => ui.status("Falha na consulta", &format!("{e:#}"), true),
            }
            if std::env::var_os("ARCH_UPDATE_PROFILE").is_some() {
                println!("ready");
            }
        });
    }

    fn status(self: &Rc<Self>, title: &str, detail: &str, error: bool) {
        self.clear();
        let page = gtk::Box::new(Vertical, 12);
        page.set_valign(Align::Center);
        page.set_halign(Align::Center);
        let loading = self.checking.get();
        if loading {
            page.append(
                &adw::Spinner::builder()
                    .width_request(52)
                    .height_request(52)
                    .halign(Align::Center)
                    .css_classes(["package-activity"])
                    .build(),
            );
        } else {
            page.append(
                &gtk::Image::builder()
                    .icon_name(if error {
                        "dialog-warning-symbolic"
                    } else {
                        "emblem-ok-symbolic"
                    })
                    .pixel_size(44)
                    .halign(Align::Center)
                    .css_classes(["status-icon", if error { "error" } else { "success" }])
                    .build(),
            );
        }
        for (text, class) in [(title, "summary-title"), (detail, "summary-detail")] {
            page.append(
                &gtk::Label::builder()
                    .label(text)
                    .css_classes([class])
                    .wrap(true)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .justify(gtk::Justification::Center)
                    .max_width_chars(54)
                    .selectable(error)
                    .build(),
            );
        }
        if !loading {
            let retry = gtk::Button::builder()
                .label(if error {
                    "Tentar novamente"
                } else {
                    "Verificar novamente"
                })
                .halign(Align::Center)
                .margin_top(14)
                .css_classes(["pill"])
                .action_name("app.refresh")
                .build();
            page.append(&retry);
        }
        self.content.append(&scroll(&page));
    }

    fn packages(self: &Rc<Self>, pkgs: Vec<Package>) {
        self.clear();
        let total = pkgs.len();
        let title = if total == 1 {
            "1 atualização disponível".into()
        } else {
            format!("{total} atualizações disponíveis")
        };
        self.content.append(
            &summary(
                &title,
                &format!("Arch Linux  ·  Verificado às {}", time()),
                pkgs.iter().any(Package::restart),
            )
            .0,
        );
        let bar = gtk::Box::new(Horizontal, 12);
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Buscar pacote ou repositório")
            .hexpand(true)
            .build();
        let count = label("", "dim-label");
        count.set_visible(false);
        bar.append(&search);
        bar.append(&count);
        self.content.append(&bar);
        let sections = gtk::Box::builder()
            .orientation(Vertical)
            .spacing(16)
            .margin_start(3)
            .margin_end(3)
            .margin_bottom(6)
            .build();
        let mut groups = Vec::new();
        for group in pkgs.chunk_by(|a, b| a.source == b.source) {
            let section = gtk::Box::new(Vertical, 8);
            let heading = gtk::Box::new(Horizontal, 8);
            heading.append(&label(&group[0].source, "repository"));
            let number = label(&group.len().to_string(), "dim-label");
            number.add_css_class("caption");
            heading.append(&number);
            section.append(&heading);
            let list = list();
            let mut rows = Vec::new();
            for p in group {
                let r = row(p);
                list.append(&r);
                rows.push((format!("{} {}", p.name, p.source).to_lowercase(), r));
            }
            section.append(&list);
            sections.append(&section);
            groups.push((section, number, rows));
        }
        let scroller = scroll(&sections);
        self.content.append(&scroller);
        let empty = adw::StatusPage::builder()
            .title("Nenhum resultado")
            .description("Tente outro nome ou repositório.")
            .icon_name("system-search-symbolic")
            .visible(false)
            .vexpand(true)
            .build();
        self.content.append(&empty);
        search.connect_search_changed(move |entry| {
            let query = entry.text().trim().to_lowercase();
            let mut found = 0;
            for (section, number, rows) in &groups {
                let mut n = 0;
                for (key, r) in rows {
                    let show = key.contains(&query);
                    r.set_visible(show);
                    n += usize::from(show);
                }
                number.set_text(&n.to_string());
                section.set_visible(n > 0);
                found += n;
            }
            count.set_text(&format!("{found} de {total}"));
            count.set_visible(!query.is_empty());
            empty.set_visible(found == 0);
            scroller.set_visible(found > 0);
        });
        let footer = gtk::Box::new(Horizontal, 12);
        let note = label(
            "A lista pode mudar ao sincronizar os repositórios.",
            "summary-detail",
        );
        note.add_css_class("caption");
        note.set_hexpand(true);
        footer.append(&note);
        let install = primary("Instalar tudo");
        install.connect_clicked(glib::clone!(
            #[weak(rename_to=ui)]
            self,
            move |_| ui.perform(Operation::Upgrade, &pkgs)
        ));
        footer.append(&install);
        self.content.append(&footer);
    }
}

fn time() -> glib::GString {
    glib::DateTime::now_local()
        .and_then(|d| d.format("%H:%M"))
        .unwrap_or_default()
}

struct ProgressRow {
    row: adw::ActionRow,
    state: gtk::Label,
    spinner: adw::Spinner,
    done: bool,
    restart: bool,
}

struct Progress {
    list: gtk::ListBox,
    rows: HashMap<String, ProgressRow>,
    current: Option<String>,
    completed: usize,
    bar: gtk::ProgressBar,
    caption: gtk::Label,
    log: gtk::TextView,
    pending: Vec<u8>,
}

impl Progress {
    fn new() -> Self {
        Self {
            list: list(),
            rows: HashMap::new(),
            current: None,
            completed: 0,
            bar: gtk::ProgressBar::new(),
            caption: label("Preparando a operação…", "heading"),
            log: gtk::TextView::builder()
                .editable(false)
                .cursor_visible(false)
                .monospace(true)
                .wrap_mode(gtk::WrapMode::WordChar)
                .css_classes(["terminal"])
                .top_margin(12)
                .bottom_margin(12)
                .left_margin(12)
                .right_margin(12)
                .build(),
            pending: Vec::new(),
        }
    }

    fn add(&mut self, p: &Package) {
        let row = row(p);
        let spinner = adw::Spinner::builder()
            .width_request(20)
            .height_request(20)
            .visible(false)
            .build();
        let state = label("Aguardando", "caption");
        state.add_css_class("package-status-pending");
        row.add_suffix(&spinner);
        row.add_suffix(&state);
        self.list.append(&row);
        self.rows.insert(
            p.name.clone(),
            ProgressRow {
                row,
                state,
                spinner,
                done: false,
                restart: p.restart(),
            },
        );
    }

    fn finish_current(&mut self, ok: bool) {
        if let Some(name) = self.current.take() {
            let item = self.rows.get_mut(&name).unwrap();
            item.spinner.set_visible(false);
            item.done = ok;
            item.state
                .set_text(if ok { "✓  Concluído" } else { "Falhou" });
            item.state.add_css_class(if ok {
                "package-status-done"
            } else {
                "package-status-failed"
            });
            self.completed += usize::from(ok);
        }
    }

    fn line(&mut self, line: &str) {
        let Some((name, action)) = session::action(line) else {
            return;
        };
        if self.current.as_deref() == Some(name) {
            return;
        }
        self.finish_current(true);
        if !self.rows.contains_key(name) {
            self.add(&Package {
                name: name.into(),
                ..Default::default()
            });
        }
        let item = self.rows.get_mut(name).unwrap();
        if item.done {
            item.done = false;
            self.completed -= 1;
        }
        item.state.set_css_classes(&["caption"]);
        item.state.set_text(action);
        item.spinner.set_visible(true);
        self.current = Some(name.to_owned());
        let total = self.rows.len();
        self.caption.set_text(&format!(
            "{} de {total} concluídos  ·  {action} {name}",
            self.completed
        ));
        self.bar.set_fraction(self.completed as f64 / total as f64);
    }

    fn output(&mut self, data: &[u8]) {
        self.pending.extend_from_slice(data);
        let Some(end) = self
            .pending
            .iter()
            .rposition(|b| matches!(b, b'\n' | b'\r'))
            .map(|i| i + 1)
            .or_else(|| (self.pending.len() > 32768).then_some(self.pending.len()))
        else {
            return;
        };
        let bytes: Vec<_> = self.pending.drain(..end).collect();
        let text = String::from_utf8_lossy(&bytes)
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\0', "");
        for line in text.lines() {
            self.line(line);
        }
        let buffer = self.log.buffer();
        buffer.insert(&mut buffer.end_iter(), &text);
        if buffer.char_count() > 250000 {
            buffer.delete(
                &mut buffer.start_iter(),
                &mut buffer.iter_at_offset(buffer.char_count() - 200000),
            );
        }
        self.log
            .scroll_to_iter(&mut buffer.end_iter(), 0., false, 0., 1.);
    }
}

impl Center {
    fn perform(self: &Rc<Self>, operation: Operation, pkgs: &[Package]) {
        if self.state.get() != State::Idle || pkgs.is_empty() {
            return;
        }
        self.state.set(State::Installing);
        self.refresh.set_sensitive(false);
        self.pages.set_visible(false);
        self.progress_page.set_visible(true);
        let (heading, success, failure, back) = match operation {
            Operation::Upgrade => (
                "Atualizando o sistema",
                "Atualização concluída",
                "Atualização interrompida",
                "Conferir atualizações",
            ),
            Operation::Install { .. } => (
                "Instalando pacote",
                "Instalação concluída",
                "Instalação interrompida",
                "Voltar à busca",
            ),
            Operation::Remove { .. } => (
                "Removendo pacote",
                "Remoção concluída",
                "Remoção interrompida",
                "Voltar aos pacotes",
            ),
        };
        let (header, title, subtitle) =
            summary(heading, "Mantenha o computador ligado até terminar.", false);
        self.progress_page.append(&header);
        let mut progress = Progress::new();
        for p in pkgs {
            progress.add(p);
        }
        self.progress_page.append(&progress.caption);
        self.progress_page.append(&progress.bar);
        self.progress_page.append(&scroll(&progress.list));
        let terminal = scroll(&progress.log);
        terminal.set_vexpand(false);
        terminal.set_min_content_height(115);
        terminal.add_css_class("card");
        let reveal = gtk::Revealer::builder()
            .child(&terminal)
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .build();
        self.progress_page.append(&reveal);
        let footer = gtk::Box::new(Horizontal, 12);
        let toggle = gtk::ToggleButton::with_label("Ver terminal");
        toggle.add_css_class("flat");
        toggle.connect_toggled(move |b| {
            reveal.set_reveal_child(b.is_active());
            b.set_label(if b.is_active() {
                "Ocultar terminal"
            } else {
                "Ver terminal"
            });
        });
        footer.append(&toggle);
        let retry = primary(back);
        retry.set_hexpand(true);
        retry.set_visible(false);
        retry.connect_clicked(glib::clone!(
            #[weak(rename_to=ui)]
            self,
            move |_| ui.return_to_packages()
        ));
        footer.append(&retry);
        self.progress_page.append(&footer);

        let (tx, rx) = async_channel::bounded(32);
        thread::spawn(move || {
            let result = session::execute(&operation, &tx);
            let _ = tx.send_blocking(Event::Exit(result));
        });
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let mut ok = false;
            let mut password = None;
            while let Ok(event) = rx.recv().await {
                match event {
                    Event::Output(bytes) => progress.output(&bytes),
                    Event::Password(socket) => password = Some(ui.password(socket)),
                    Event::Exit(result) => {
                        match result {
                            Ok(success) => ok = success,
                            Err(e) => progress.output(format!("\n{e:#}\n").as_bytes()),
                        }
                        break;
                    }
                }
            }
            if let Some(dialog) = password
                && dialog.parent().is_some()
            {
                dialog.force_close();
            }
            if !progress.pending.is_empty() {
                progress.output(b"\n");
            }
            let failed = progress.current.clone();
            progress.finish_current(ok);
            let mut restart = false;
            for (name, item) in &progress.rows {
                item.row
                    .set_visible(item.done || (!ok && failed.as_ref() == Some(name)));
                restart |= item.done && item.restart;
            }
            progress.list.set_placeholder(Some(&label(
                "Nenhum pacote foi processado nesta operação.",
                "dim-label",
            )));
            progress.bar.set_visible(false);
            if !ok {
                toggle.set_active(true);
            }
            progress.caption.set_visible(!ok);
            progress
                .caption
                .set_text("Confira os detalhes no terminal antes de tentar novamente.");
            progress.caption.set_css_classes(&["notice"]);
            title.set_text(if ok { success } else { failure });
            let n = progress.completed;
            subtitle.set_text(&if n == 1 {
                "1 pacote concluído".to_owned()
            } else {
                format!("{n} pacotes concluídos")
            });
            retry.set_visible(true);
            ui.state.set(State::Finished);
            if ok {
                let _ = std::fs::write(
                    check::cache().join("refresh-request"),
                    "Atualização concluída\n",
                );
                if restart {
                    ui.offer_restart();
                }
            }
        });
    }

    fn return_to_packages(self: &Rc<Self>) {
        if self.state.get() != State::Finished {
            return;
        }
        self.progress_page.set_visible(false);
        while let Some(child) = self.progress_page.first_child() {
            self.progress_page.remove(&child);
        }
        self.state.set(State::Idle);
        self.pages.set_visible(true);
        self.search.invalidate();
        self.installed.invalidate();
        self.generation.set(self.generation.get() + 1);
        self.checking.set(false);
        self.clear();
        self.page_changed();
    }

    fn password(&self, socket: std::os::unix::net::UnixStream) -> adw::AlertDialog {
        let entry = gtk::PasswordEntry::builder()
            .show_peek_icon(true)
            .placeholder_text("Senha")
            .build();
        let dialog = adw::AlertDialog::builder()
            .heading("Autenticação necessária")
            .body("Digite sua senha de administrador para continuar.")
            .extra_child(&entry)
            .build();
        dialog.add_responses(&[("cancel", "Cancelar"), ("authenticate", "Continuar")]);
        dialog.set_close_response("cancel");
        dialog.set_default_response(Some("authenticate"));
        dialog.set_response_appearance("authenticate", adw::ResponseAppearance::Suggested);
        entry.connect_activate(glib::clone!(
            #[weak]
            dialog,
            move |_| {
                dialog.set_close_response("authenticate");
                dialog.close();
            }
        ));
        let stream = Cell::new(Some(socket));
        dialog.connect_response(
            None,
            glib::clone!(
                #[weak]
                entry,
                move |_, response| {
                    if let Some(mut socket) = stream.take()
                        && response == "authenticate"
                    {
                        let _ = writeln!(socket, "{}", entry.text());
                    }
                    entry.set_text("");
                }
            ),
        );
        dialog.present(Some(&self.window));
        entry.grab_focus();
        dialog
    }

    fn offer_restart(&self) {
        let dialog=adw::AlertDialog::builder().heading("Reiniciar agora?").body("Algumas atualizações precisam de uma reinicialização. Salve seu trabalho antes de continuar.").build();
        dialog.add_responses(&[("later", "Mais tarde"), ("restart", "Reiniciar")]);
        dialog.set_default_response(Some("later"));
        dialog.set_close_response("later");
        dialog.set_response_appearance("restart", adw::ResponseAppearance::Suggested);
        let window = self.window.clone();
        dialog.connect_response(None, move |_, response| {
            if response == "restart" {
                let window = window.clone();
                glib::spawn_future_local(async move {
                    if let Err(e) = reboot().await {
                        let alert = adw::AlertDialog::builder()
                            .heading("Não foi possível reiniciar")
                            .body(e.to_string())
                            .build();
                        alert.add_response("ok", "Entendi");
                        alert.present(Some(&window));
                    }
                });
            }
        });
        dialog.present(Some(&self.window));
    }
}

async fn reboot() -> Result<(), glib::Error> {
    let bus = gio::bus_get_future(gio::BusType::Session).await?;
    bus.call_future(
        Some("org.gnome.SessionManager"),
        "/org/gnome/SessionManager",
        "org.gnome.SessionManager",
        "Reboot",
        None,
        None,
        gio::DBusCallFlags::NONE,
        -1,
    )
    .await?;
    Ok(())
}

// Keep the sync lock alive even if the user closes the window during a download.
async fn query() -> anyhow::Result<Vec<Package>> {
    let executable = std::env::current_exe()?;
    let command = gio::Subprocess::newv(
        &[
            executable.as_os_str(),
            "--check".as_ref(),
            "--force".as_ref(),
        ],
        gio::SubprocessFlags::STDOUT_PIPE,
    )?;
    let (output, _) = command.communicate_utf8_future(None).await?;
    let mut response: serde_json::Value =
        serde_json::from_str(output.as_deref().unwrap_or_default())?;
    if let Some(error) = response["error"].as_str() {
        anyhow::bail!("{error}");
    }
    anyhow::ensure!(command.is_successful(), "Falha ao consultar pacotes.");
    Ok(serde_json::from_value(response["updates"].take())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_and_progress() {
        if adw::init().is_err() {
            eprintln!("Sem display GTK, teste visual ignorado.");
            return;
        }
        let app = adw::Application::builder()
            .application_id("io.github.farah.UpdateTests")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        let ui = Center::new(&app);
        let tabs = ui.pages.pages();
        let names: Vec<_> = (0..tabs.n_items())
            .map(|i| {
                let tab = tabs
                    .item(i)
                    .unwrap()
                    .downcast::<adw::ViewStackPage>()
                    .unwrap();
                tab.name().unwrap()
            })
            .collect();
        assert_eq!(names, ["search", "installed", "updates"]);
        let pkgs = vec![
            Package {
                name: "linux".into(),
                source: "Core".into(),
                ..Default::default()
            },
            Package {
                name: "mesa".into(),
                source: "Extra".into(),
                ..Default::default()
            },
        ];
        ui.packages(pkgs.clone());
        let bar = ui.content.first_child().unwrap().next_sibling().unwrap();
        let search = bar
            .first_child()
            .unwrap()
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        let count = bar.last_child().unwrap().downcast::<gtk::Label>().unwrap();
        for (query, expected) in [("CORE", "1 de 2"), ("no-match", "0 de 2"), ("", "2 de 2")] {
            search.set_text(query);
            search.emit_by_name::<()>("search-changed", &[]);
            assert_eq!(count.text(), expected);
        }
        ui.status("Falha na consulta", "<AUR>", true);
        let mut progress = Progress::new();
        for p in &pkgs {
            progress.add(p);
        }
        progress.output(b"upgra");
        progress.output(b"ding linux...\r\nupgrading mesa...\n");
        assert_eq!(progress.completed, 1);
        assert_eq!(progress.bar.fraction(), 0.5);
        assert!(progress.rows["linux"].done);
        progress.finish_current(false);
        assert_eq!(progress.rows["mesa"].state.text(), "Falhou");
        ui.window.destroy();
    }
}
