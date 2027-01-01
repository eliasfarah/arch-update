use super::{Center, Operation, Package, State, icons, label, list, scroll};
use adw::prelude::*;
use arch_update_center::catalog::{self, Entry, Results};
use gtk::{
    Align,
    Orientation::{Horizontal, Vertical},
    gio, glib,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};

const BATCH: usize = 40;

pub(super) struct Browser {
    pub page: gtk::Box,
    local: bool,
    input: gtk::SearchEntry,
    submit: gtk::Button,
    source: gtk::DropDown,
    stats: gtk::Box,
    count: gtk::Label,
    body: gtk::Box,
    center: OnceCell<Weak<Center>>,
    serial: Cell<u64>,
    loaded: Cell<bool>,
    results: RefCell<Results>,
}

impl Browser {
    pub fn new(local: bool) -> Rc<Self> {
        let page = gtk::Box::new(Vertical, 16);
        let title = if local {
            "Pacotes instalados"
        } else {
            "Buscar pacotes"
        };
        page.append(&label(title, "summary-title"));
        let bar = gtk::Box::new(Horizontal, 10);
        let input = gtk::SearchEntry::builder()
            .placeholder_text(if local {
                "Filtrar por nome ou descrição"
            } else {
                "Nome ou descrição do pacote"
            })
            .height_request(40)
            .hexpand(true)
            .build();
        bar.append(&input);
        let submit = gtk::Button::builder()
            .label("Buscar")
            .width_request(88)
            .css_classes(["suggested-action", "pill", "search-submit"])
            .sensitive(false)
            .visible(!local)
            .build();
        bar.append(&submit);
        page.append(&bar);
        let source = gtk::DropDown::from_strings(&["Todas as origens", "Repositórios", "AUR"]);
        source.add_css_class("flat");
        source.set_tooltip_text(Some("Filtrar por origem"));
        let stats = gtk::Box::new(Horizontal, 8);
        let count = label("", "summary-detail");
        count.set_hexpand(true);
        stats.append(&count);
        if !local {
            stats.append(&source);
        }
        stats.set_visible(false);
        page.append(&stats);
        let body = gtk::Box::new(Vertical, 10);
        body.set_vexpand(true);
        page.append(&body);
        Rc::new(Self {
            page,
            local,
            input,
            submit,
            source,
            stats,
            count,
            body,
            center: OnceCell::new(),
            serial: Cell::new(0),
            loaded: Cell::new(false),
            results: RefCell::default(),
        })
    }

    pub fn connect(self: &Rc<Self>, center: &Rc<Center>) {
        self.center.set(Rc::downgrade(center)).unwrap();
        if self.local {
            self.input.connect_search_changed(glib::clone!(
                #[weak(rename_to=browser)]
                self,
                move |_| {
                    if browser.loaded.get() {
                        browser.render();
                    }
                }
            ));
        } else {
            self.source.connect_selected_notify(glib::clone!(
                #[weak(rename_to=browser)]
                self,
                move |_| {
                    if browser.loaded.get() {
                        browser.render();
                    }
                }
            ));
            self.input.connect_changed(glib::clone!(
                #[weak(rename_to=browser)]
                self,
                move |entry| {
                    let empty = entry.text().trim().is_empty();
                    browser.submit.set_sensitive(!empty);
                    if empty || browser.loaded.get() {
                        browser.invalidate();
                        if empty {
                            browser.source.set_selected(0);
                        }
                        browser.welcome();
                    }
                }
            ));
            self.input.connect_activate(glib::clone!(
                #[weak(rename_to=browser)]
                self,
                move |_| browser.reload()
            ));
            self.submit.connect_clicked(glib::clone!(
                #[weak(rename_to=browser)]
                self,
                move |_| browser.reload()
            ));
            self.welcome();
        }
    }

    pub fn focus(&self) {
        self.input.grab_focus();
    }

    pub fn show(self: &Rc<Self>) {
        self.focus();
        if !self.loaded.get() && (self.local || !self.input.text().trim().is_empty()) {
            self.reload();
        }
    }

    pub fn invalidate(&self) {
        self.serial.set(self.serial.get() + 1);
        self.loaded.set(false);
        self.stats.set_visible(false);
    }

    fn clear(&self) {
        while let Some(child) = self.body.first_child() {
            self.body.remove(&child);
        }
    }

    fn welcome(self: &Rc<Self>) {
        self.clear();
        let intro = gtk::Box::new(Vertical, 10);
        intro.set_valign(Align::Center);
        intro.set_halign(Align::Center);
        let svg = glib::Bytes::from_static(include_bytes!("explore.svg"));
        let art = match gtk::gdk::Texture::from_bytes(&svg) {
            Ok(texture) => gtk::Image::from_paintable(Some(&texture)),
            Err(_) => gtk::Image::from_icon_name(super::ID),
        };
        art.set_pixel_size(148);
        intro.append(&art);
        intro.append(&label("Explore o Arch Linux", "title-2"));
        let detail = label(
            "Pesquise nos repositórios e no AUR com o yay.",
            "summary-detail",
        );
        detail.set_justify(gtk::Justification::Center);
        intro.append(&detail);
        let examples = gtk::Box::new(Horizontal, 8);
        examples.set_margin_top(12);
        examples.set_halign(Align::Center);
        for name in ["firefox", "vlc", "blender"] {
            let chip = gtk::Button::builder()
                .css_classes(["pill", "example"])
                .build();
            let content = gtk::Box::new(Horizontal, 6);
            let icon = icons::small(name);
            content.append(&icon);
            content.append(&label(name, "heading"));
            chip.set_child(Some(&content));
            chip.connect_clicked(glib::clone!(
                #[weak(rename_to=browser)]
                self,
                move |_| {
                    browser.input.set_text(name);
                    browser.reload();
                }
            ));
            examples.append(&chip);
        }
        intro.append(&examples);
        self.body.append(&scroll(&intro));
    }

    pub fn reload(self: &Rc<Self>) {
        let query = (!self.local).then(|| self.input.text().trim().to_owned());
        if query.as_deref() == Some("") {
            self.focus();
            return;
        }
        self.invalidate();
        let serial = self.serial.get();
        self.clear();
        let loading = gtk::Box::new(Vertical, 12);
        loading.set_valign(Align::Center);
        loading.set_halign(Align::Center);
        loading.set_vexpand(true);
        loading.append(
            &adw::Spinner::builder()
                .width_request(36)
                .height_request(36)
                .halign(Align::Center)
                .css_classes(["package-activity"])
                .build(),
        );
        loading.append(&label(
            if self.local {
                "Lendo pacotes instalados…"
            } else {
                "Buscando pacotes…"
            },
            "summary-detail",
        ));
        self.body.append(&loading);
        let browser = self.clone();
        glib::spawn_future_local(async move {
            let requested = query.clone();
            let result = gio::spawn_blocking(move || catalog::query(query.as_deref())).await;
            if browser.serial.get() != serial {
                return;
            }
            if let Some(term) = requested
                && browser.input.text().trim() != term
            {
                browser.welcome();
                return;
            }
            match result.unwrap_or_else(|_| Err(anyhow::anyhow!("A consulta foi interrompida."))) {
                Ok(results) => {
                    browser.results.replace(results);
                    browser.loaded.set(true);
                    browser.render();
                }
                Err(error) => {
                    browser.clear();
                    let retry = gtk::Button::builder()
                        .label("Tentar novamente")
                        .css_classes(["pill"])
                        .halign(Align::Center)
                        .build();
                    retry.connect_clicked(glib::clone!(
                        #[weak]
                        browser,
                        move |_| browser.reload()
                    ));
                    let status = adw::StatusPage::builder()
                        .title("Falha na consulta")
                        .icon_name("dialog-warning-symbolic")
                        .description(glib::markup_escape_text(&format!("{error:#}")))
                        .child(&retry)
                        .vexpand(true)
                        .build();
                    browser.body.append(&status);
                }
            }
        });
    }

    fn render(self: &Rc<Self>) {
        self.clear();
        let results = self.results.borrow();
        let query = if self.local {
            self.input.text().trim().to_lowercase()
        } else {
            String::new()
        };
        let source = self.source.selected();
        let indices: Vec<_> = results
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| {
                if (source == 1 && entry.repo == "aur") || (source == 2 && entry.repo != "aur") {
                    return None;
                }
                (query.is_empty()
                    || entry.name.to_lowercase().contains(&query)
                    || entry.description.to_lowercase().contains(&query))
                .then_some(i)
            })
            .collect();
        if !results.warning.is_empty() {
            let notice = label(
                "Resultados parciais. O yay informou um problema na consulta.",
                "notice",
            );
            notice.set_tooltip_text(Some(&results.warning));
            self.body.append(&notice);
        }
        let count = indices.len();
        let heading = if self.local {
            if query.is_empty() && count == 1 {
                "1 instalado".to_owned()
            } else if query.is_empty() {
                format!("{count} instalados")
            } else {
                format!("{count} de {} instalados", results.entries.len())
            }
        } else if count == 1 {
            "1 resultado".to_owned()
        } else {
            format!("{count} resultados")
        };
        self.count.set_text(&heading);
        self.stats.set_visible(true);
        if indices.is_empty() {
            self.body.append(
                &adw::StatusPage::builder()
                    .title("Nenhum pacote encontrado")
                    .description("Tente outro nome ou uma palavra da descrição.")
                    .icon_name("system-search-symbolic")
                    .vexpand(true)
                    .build(),
            );
            return;
        }
        let items = list();
        let rows = gtk::Box::new(Vertical, 12);
        rows.set_margin_start(3);
        rows.set_margin_end(3);
        rows.set_margin_bottom(6);
        rows.append(&items);
        let more = gtk::Button::builder()
            .label("Mostrar mais")
            .halign(Align::Center)
            .css_classes(["pill"])
            .build();
        rows.append(&more);
        self.body.append(&scroll(&rows));
        let offset = Cell::new(0);
        more.connect_clicked(glib::clone!(
            #[weak(rename_to=browser)]
            self,
            move |button| {
                let data = browser.results.borrow();
                let end = (offset.get() + BATCH).min(count);
                for &index in &indices[offset.get()..end] {
                    items.append(&browser.row(&data.entries[index]));
                }
                offset.set(end);
                button.set_visible(end < count);
            }
        ));
        more.emit_clicked();
    }

    fn row(&self, entry: &Entry) -> gtk::ListBoxRow {
        let line = gtk::Box::new(Horizontal, 12);
        line.add_css_class("catalog-row");
        line.append(&icons::package(
            &entry.name,
            &entry.repo,
            &entry.description,
        ));
        let info = gtk::Box::new(Vertical, 3);
        info.set_hexpand(true);
        let heading = gtk::Box::new(Horizontal, 8);
        let name = short_label(&entry.name, "heading");
        heading.append(&name);
        if !self.local {
            let repo = if entry.repo == "aur" {
                "AUR"
            } else {
                &entry.repo
            };
            let badge = label(repo, "repo-badge");
            if entry.repo == "aur" {
                badge.add_css_class("aur");
            }
            heading.append(&badge);
        }
        let version = short_label(
            entry.installed.as_ref().unwrap_or(&entry.version),
            "caption",
        );
        version.add_css_class("dim-label");
        heading.append(&version);
        info.append(&heading);
        let description = short_label(&entry.description, "summary-detail");
        info.append(&description);
        line.append(&info);
        let remove = entry.installed.is_some();
        let action = if remove { "Remover" } else { "Instalar" };
        let button = gtk::Button::builder()
            .valign(Align::Center)
            .tooltip_text(format!("{action} {}", entry.name))
            .build();
        if remove {
            if !self.local {
                let check = gtk::Image::from_icon_name("object-select-symbolic");
                check.add_css_class("success");
                check.set_tooltip_text(Some("Instalado"));
                line.append(&check);
            }
            button.set_icon_name("edit-delete-symbolic");
            button.set_css_classes(&["flat", "circular", "remove-package"]);
        } else {
            button.set_label(action);
            button.set_width_request(82);
            button.set_css_classes(&["pill", "install-package"]);
        }
        button.update_property(&[gtk::accessible::Property::Label(&format!(
            "{action} {}",
            entry.name
        ))]);
        let center = self.center.get().unwrap().clone();
        let entry = entry.clone();
        button.connect_clicked(move |_| {
            if let Some(ui) = center.upgrade() {
                confirm(&ui, &entry);
            }
        });
        line.append(&button);
        gtk::ListBoxRow::builder()
            .activatable(false)
            .selectable(false)
            .child(&line)
            .build()
    }
}

fn short_label(text: &str, class: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .tooltip_text(text)
        .xalign(0.)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes([class])
        .build()
}

fn confirm(ui: &Rc<Center>, entry: &Entry) {
    if ui.state.get() != State::Idle || ui.window.visible_dialog().is_some() {
        return;
    }
    let name = entry.name.clone();
    let repo = entry.repo.clone();
    let (op, verb, body, style) = if let Some(version) = &entry.installed {
        (
            Operation::Remove { name: name.clone() },
            "Remover",
            format!(
                "A versão {version} será removida. As dependências serão mantidas. O pacman bloqueará a remoção se outro pacote precisar dela."
            ),
            adw::ResponseAppearance::Destructive,
        )
    } else {
        let source = if repo == "aur" { "AUR" } else { &repo };
        let mut text = format!(
            "Versão {} · {source}\n\nO yay também instalará as dependências necessárias.",
            entry.version
        );
        if repo == "aur" {
            text.push_str(" O AUR contém scripts da comunidade. Revise o PKGBUILD antes de continuar. O yay vai executá-lo sem revisão interativa.");
        }
        (
            Operation::Install {
                repo: repo.clone(),
                name: name.clone(),
            },
            "Instalar",
            text,
            adw::ResponseAppearance::Suggested,
        )
    };
    let dialog = adw::AlertDialog::builder()
        .heading(format!("{verb} {name}?"))
        .body(body)
        .build();
    if repo == "aur" && entry.installed.is_none() {
        let link = gtk::LinkButton::with_label(
            &format!("https://aur.archlinux.org/packages/{name}"),
            "Ver pacote no AUR",
        );
        dialog.set_extra_child(Some(&link));
    }
    dialog.add_responses(&[("cancel", "Cancelar"), ("apply", verb)]);
    dialog.set_close_response("cancel");
    dialog.set_default_response(Some("cancel"));
    dialog.set_response_appearance("apply", style);
    let pkg = Package {
        name,
        group: repo,
        ..Package::default()
    };
    dialog.connect_response(
        Some("apply"),
        glib::clone!(
            #[weak]
            ui,
            move |_, _| {
                ui.perform(op.clone(), std::slice::from_ref(&pkg));
            }
        ),
    );
    dialog.present(Some(&ui.window));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
        process::Command,
        time::Duration,
    };

    #[track_caller]
    fn wait_for(done: impl Fn() -> bool) {
        for _ in 0..250 {
            if done() {
                return;
            }
            glib::MainContext::default().block_on(glib::timeout_future(Duration::from_millis(20)));
        }
        panic!("A interface não chegou ao estado esperado");
    }

    #[test]
    fn package_workflow() {
        // Isolate GTK in a child process with only test doubles on PATH.
        if std::env::var_os("AUC_MOCK_CATALOG").is_none() {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path();
            symlink("/usr/bin/timeout", dir.join("timeout")).unwrap();
            symlink("/usr/bin/false", dir.join("sudo")).unwrap();
            fs::write(
                dir.join("yay"),
                r#"#!/bin/sh
set -eu
for last do :; done
case "$1" in
    -Ss)
        case "$last" in
            empty) exit 1 ;;
            broken) echo "offline" >&2; exit 2 ;;
        esac
        echo 'aur/demo-git 2-1 (+4 1.1)'
        echo '    Community build'
        echo 'extra/demo 1-1'
        echo '    Demo app' ;;
    -Qs)
        echo 'local/other 1'
        echo '    Other'
        if test -f installed; then
            echo 'local/demo-git 2-1'
            echo '    Demo app'
        fi ;;
    -S)
        test "$last" = aur/demo-git
        echo 'installing demo-git...'
        echo installed > installed ;;
    -R)
        if test "$last" = other; then echo 'required by dependency'; exit 1; fi
        test "$last" = demo-git
        echo 'removing demo-git...'
        /usr/bin/rm installed ;;
    *) exit 99 ;;
esac
"#,
            )
            .unwrap();
            fs::set_permissions(dir.join("yay"), fs::Permissions::from_mode(0o700)).unwrap();
            let status = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "ui::browser::tests::package_workflow",
                    "--nocapture",
                ])
                .current_dir(dir)
                .env("PATH", dir)
                .env("XDG_CACHE_HOME", dir)
                .env("AUC_MOCK_CATALOG", dir)
                .env("GSK_RENDERER", "cairo")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        assert_eq!(
            std::env::var_os("PATH"),
            std::env::var_os("AUC_MOCK_CATALOG")
        );
        if adw::init().is_err() {
            eprintln!("Sem display GTK, teste de pacotes ignorado.");
            return;
        }
        // Dialog transitions should not depend on compositor frames during tests.
        gtk::Settings::default()
            .unwrap()
            .set_gtk_enable_animations(false);
        let app = adw::Application::builder()
            .application_id("io.github.farah.CatalogTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        let ui = Center::new(&app);
        ui.window.present();
        ui.pages.set_visible_child_name("search");
        let search = &ui.search;
        search.input.set_text("empty");
        search.submit.emit_clicked();
        wait_for(|| search.loaded.get());
        assert!(search.results.borrow().entries.is_empty());
        search.input.set_text("broken");
        search.submit.emit_clicked();
        wait_for(|| {
            search
                .body
                .first_child()
                .is_some_and(|w| w.is::<adw::StatusPage>())
        });
        assert!(!search.loaded.get());
        search.input.set_text("demo");
        search.input.emit_by_name::<()>("activate", &[]);
        wait_for(|| search.loaded.get());
        assert_eq!(search.results.borrow().entries[0].name, "demo");
        search.source.set_selected(2);
        assert_eq!(search.count.text(), "1 resultado");

        let button = |browser: &Browser| {
            let scroll = browser
                .body
                .last_child()
                .unwrap()
                .downcast::<gtk::ScrolledWindow>()
                .unwrap();
            let viewport = scroll.child().unwrap().downcast::<gtk::Viewport>().unwrap();
            let list = viewport
                .child()
                .unwrap()
                .first_child()
                .unwrap()
                .downcast::<gtk::ListBox>()
                .unwrap();
            list.row_at_index(0)
                .unwrap()
                .child()
                .unwrap()
                .last_child()
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap()
        };
        let dialog = || {
            ui.window
                .visible_dialog()
                .unwrap()
                .downcast::<adw::AlertDialog>()
                .unwrap()
        };
        button(search).emit_clicked();
        assert!(dialog().heading().unwrap().contains("demo-git"));
        assert!(dialog().body().contains("PKGBUILD"));
        assert_eq!(dialog().default_response().as_deref(), Some("cancel"));
        dialog().close();
        wait_for(|| ui.window.visible_dialog().is_none());
        assert!(ui.state.get() == State::Idle);
        let apply = |browser: &Browser, expected: &str| {
            button(browser).emit_clicked();
            if browser.local {
                assert_eq!(
                    dialog().response_appearance("apply"),
                    adw::ResponseAppearance::Destructive
                );
            }
            dialog().set_close_response("apply");
            dialog().close();
            wait_for(|| ui.state.get() == State::Finished && ui.window.visible_dialog().is_none());
            assert!(!ui.pages.is_visible());
            let heading = ui
                .progress_page
                .first_child()
                .unwrap()
                .last_child()
                .unwrap()
                .first_child()
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            assert_eq!(heading.text(), expected);
            ui.progress_page
                .last_child()
                .unwrap()
                .last_child()
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked();
        };
        apply(search, "Instalação concluída");
        assert!(std::path::Path::new("installed").exists());
        ui.pages.set_visible_child_name("installed");
        let local = &ui.installed;
        wait_for(|| local.loaded.get());
        assert_eq!(local.results.borrow().entries.len(), 2);
        apply(local, "Remoção interrompida");
        wait_for(|| local.loaded.get());
        assert_eq!(local.results.borrow().entries.len(), 2);
        local.input.set_text("DEMO");
        wait_for(|| local.count.text() == "1 de 2 instalados");
        apply(local, "Remoção concluída");
        wait_for(|| local.loaded.get());
        assert!(!std::path::Path::new("installed").exists());
        assert_eq!(local.results.borrow().entries.len(), 1);
        ui.window.destroy();
    }
}
