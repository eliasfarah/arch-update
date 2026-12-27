#!/usr/bin/python3
"""A small GTK 4 front end for complete Arch Linux system upgrades."""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
from datetime import datetime

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gdk, Gio, GLib, Gtk, Pango
from update_backend import UpdateSession


APP_ID = "io.github.farah.archupdatecenter"
APP_VERSION = "0.5.0"
APP_STYLES = """
.summary-title { font-size: 1.65rem; font-weight: 750; letter-spacing: -0.6px; }
.summary-detail, .package-status-pending, .package-status-skipped { color: alpha(currentColor, 0.68); }
.repository { font-weight: 650; }
.repository-count { font-variant-numeric: tabular-nums; }
.packages row { padding: 3px 6px; }
.packages .subtitle { font-variant-numeric: tabular-nums; }
.package-icon { color: var(--accent-color); background: alpha(var(--accent-color), 0.09);
                padding: 9px; border-radius: 11px; }
.package-status-done { color: var(--success-color); }
.package-status-failed { color: var(--error-color); font-weight: 600; }
.package-activity { color: var(--accent-color); }
.status-icon { padding: 22px; border-radius: 50%; color: var(--accent-color);
               background: alpha(var(--accent-color), 0.1); }
.status-icon.success { color: var(--success-color); background: alpha(var(--success-color), 0.1); }
.status-icon.error { color: var(--error-color); background: alpha(var(--error-color), 0.1); }
.notice { background: alpha(var(--warning-color), 0.09); padding: 10px 14px; border-radius: 12px; }
.notice image { color: var(--warning-color); }
searchentry { border-radius: 12px; padding: 6px 10px; min-height: 26px; }
.terminal, .terminal text { background: #16191f; color: #edf1fa; }
"""

PACMAN_ACTION = re.compile(
    r"(?:\(\s*\d+\s*/\s*\d+\)\s+)?"
    r"(upgrading|installing|reinstalling|downgrading|removing)\s+"
    r"([^\s]+?)(?:\.{3,})?\s*$",
    re.IGNORECASE,
)
PACMAN_ACTION_LABELS = {
    "upgrading": "Atualizando",
    "installing": "Instalando",
    "reinstalling": "Reinstalando",
    "downgrading": "Revertendo",
    "removing": "Removendo",
}


def requires_restart(name):
    return name in {"linux", "linux-lts", "linux-zen", "linux-hardened",
                    "linux-cachyos", "linux-xanmod", "linux-tkg", "amd-ucode", "intel-ucode"}


class UpdateCenter(Adw.Application):
    def __init__(self):
        super().__init__(application_id=APP_ID, flags=Gio.ApplicationFlags.DEFAULT_FLAGS)
        self.connect("activate", self.on_activate)
        self.packages = []
        self.busy = False
        self.query_ok = False
        self.awaiting_refresh = False
        self.operation_active = False
        self.session = None
        self.password_dialog = None
        self.password_request = None
        self.operation_package_rows = {}
        self.operation_finished_view = False
        self.operation_parse_buffer = ""
        self.operation_current_package = None
        self.operation_current_action = "installing"

    def on_activate(self, _app):
        if hasattr(self, "window"):
            self.window.present()
            if not self.busy:
                self.refresh()
            return
        self.window = Adw.ApplicationWindow(application=self, title="Atualizações do sistema")
        self._install_styles()
        self.window.set_default_size(760, 680)
        self.window.set_size_request(420, 480)
        self.window.connect("close-request", self._on_close_request)
        self.build_ui()
        self.window.present()
        self.refresh()

    def _install_styles(self):
        display = Gdk.Display.get_default()
        if display is None:
            return
        self.style_provider = Gtk.CssProvider()
        self.style_provider.load_from_string(APP_STYLES)
        Gtk.StyleContext.add_provider_for_display(
            display,
            self.style_provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION,
        )

    def build_ui(self):
        root = Adw.ToolbarView()
        self.window.set_content(root)
        header = Adw.HeaderBar()
        header.set_title_widget(Adw.WindowTitle(title="Atualizações do sistema"))
        about_action = Gio.SimpleAction.new("about", None)
        about_action.connect("activate", self._show_about)
        self.add_action(about_action)
        menu = Gio.Menu()
        menu.append("Sobre a Central de atualizações", "app.about")
        menu_button = Gtk.MenuButton(icon_name="open-menu-symbolic", tooltip_text="Menu principal")
        menu_button.set_menu_model(menu)
        header.pack_end(menu_button)
        self.refresh_button = Gtk.Button(icon_name="view-refresh-symbolic", tooltip_text="Procurar atualizações")
        self.refresh_button.add_css_class("flat")
        self.refresh_button.connect("clicked", lambda *_: self.refresh())
        header.pack_start(self.refresh_button)
        root.add_top_bar(header)
        self.set_accels_for_action("app.refresh", ["<Control>r", "F5"])
        refresh_action = Gio.SimpleAction.new("refresh", None)
        refresh_action.connect("activate", lambda *_: self.refresh())
        self.add_action(refresh_action)

        page = Adw.Clamp(maximum_size=740, tightening_threshold=520)
        root.set_content(page)
        content = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=16,
                          margin_start=24, margin_end=24, margin_top=14, margin_bottom=22)
        page.set_child(content)

        self.summary = Gtk.Box(spacing=16, margin_bottom=4)
        theme = Gtk.IconTheme.get_for_display(self.window.get_display())
        theme.add_search_path(os.path.join(os.path.dirname(__file__), "data/icons"))
        icon = Gtk.Image(icon_name=APP_ID, pixel_size=76)
        self.summary.append(icon)
        titles = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4, valign=Gtk.Align.CENTER)
        self.page_title = Gtk.Label(xalign=0, wrap=True, css_classes=["summary-title"])
        self.page_subtitle = Gtk.Label(xalign=0, wrap=True, css_classes=["summary-detail"])
        titles.append(self.page_title)
        titles.append(self.page_subtitle)
        self.restart_hint = Gtk.Box(spacing=5, visible=False, css_classes=["summary-detail"],
                                    tooltip_text="Reinicie o computador após instalar estas atualizações.")
        self.restart_hint.append(Gtk.Image(icon_name="system-reboot-symbolic", pixel_size=14))
        self.restart_hint.append(Gtk.Label(label="Reinício necessário", css_classes=["caption"]))
        titles.append(self.restart_hint)
        self.summary.append(titles)
        content.append(self.summary)

        self.notice = Gtk.Box(spacing=10, visible=False, css_classes=["notice"])
        self.notice_icon = Gtk.Image(icon_name="dialog-warning-symbolic")
        self.notice_label = Gtk.Label(xalign=0, wrap=True, wrap_mode=Pango.WrapMode.WORD_CHAR)
        self.notice.append(self.notice_icon)
        self.notice.append(self.notice_label)
        content.append(self.notice)

        self.pages = Gtk.Stack(vexpand=True, vhomogeneous=False, hhomogeneous=False,
                               transition_type=Gtk.StackTransitionType.CROSSFADE)
        content.append(self.pages)
        self.package_page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        self.pages.add_named(self.package_page, "packages")
        search_bar = Gtk.Box(spacing=12)
        self.search = Gtk.SearchEntry(placeholder_text="Buscar pacote ou repositório", hexpand=True)
        self.search.connect("search-changed", self.filter_packages)
        self.count = Gtk.Label(css_classes=["caption", "dim-label"])
        search_bar.append(self.search)
        search_bar.append(self.count)
        self.package_page.append(search_bar)

        self.groups = {}
        self.package_list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=16,
                                    margin_start=3, margin_end=3, margin_top=8, margin_bottom=6)
        self.package_placeholder = Adw.StatusPage(title="Nenhum resultado",
                                                 description="Tente outro nome ou repositório.",
                                                 icon_name="system-search-symbolic")
        self.package_scroller = self._scroller(self.package_list)
        self.package_page.append(self.package_scroller)
        self.package_page.append(self.package_placeholder)

        status = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12,
                         halign=Gtk.Align.CENTER, valign=Gtk.Align.CENTER)
        self.pages.add_named(self._scroller(status), "status")
        self.loading_spinner = Adw.Spinner(width_request=52, height_request=52,
                                           css_classes=["package-activity"], halign=Gtk.Align.CENTER)
        self.status_icon = Gtk.Image(pixel_size=44, halign=Gtk.Align.CENTER)
        self.status_title = Gtk.Label(css_classes=["summary-title"], margin_top=10,
                                      wrap=True, justify=Gtk.Justification.CENTER)
        self.status_detail = Gtk.Label(css_classes=["summary-detail"], wrap=True, selectable=True,
                                       wrap_mode=Pango.WrapMode.WORD_CHAR, max_width_chars=54,
                                       justify=Gtk.Justification.CENTER)
        self.retry = Gtk.Button(halign=Gtk.Align.CENTER, margin_top=14, css_classes=["pill"])
        self.retry.connect("clicked", lambda *_: self.refresh())
        for widget in (self.loading_spinner, self.status_icon, self.status_title, self.status_detail, self.retry):
            status.append(widget)

        self.operation_page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        self.pages.add_named(self.operation_page, "operation")
        self.operation_progress_label = Gtk.Label(xalign=0, ellipsize=Pango.EllipsizeMode.END)
        self.operation_page.append(self.operation_progress_label)
        self.operation_progress = Gtk.ProgressBar(margin_bottom=6)
        self.operation_page.append(self.operation_progress)
        self.operation_package_placeholder = Gtk.Label(wrap=True, margin_top=18, margin_bottom=18,
                                                       css_classes=["dim-label"])
        self.operation_package_list = self._new_list()
        self.operation_package_list.set_placeholder(self.operation_package_placeholder)
        self.operation_package_list.set_filter_func(self._filter_operation_package)
        self.operation_package_list.set_valign(Gtk.Align.START)
        self.operation_page.append(self._scroller(self.operation_package_list))

        self.operation_log_toggle = Gtk.ToggleButton(label="Ver terminal", css_classes=["flat"])
        self.operation_log = Gtk.TextView(editable=False, cursor_visible=False,
                                         wrap_mode=Gtk.WrapMode.WORD_CHAR, monospace=True,
                                         top_margin=12, bottom_margin=12, left_margin=12, right_margin=12)
        log_scroller = Gtk.ScrolledWindow(vexpand=False, min_content_height=115, max_content_height=190,
                                          hscrollbar_policy=Gtk.PolicyType.NEVER)
        log_scroller.add_css_class("card")
        log_scroller.set_child(self.operation_log)
        self.operation_log_revealer = Gtk.Revealer(transition_type=Gtk.RevealerTransitionType.SLIDE_DOWN)
        self.operation_log_revealer.set_reveal_child(False)
        self.operation_log_revealer.set_child(log_scroller)
        self.operation_page.append(self.operation_log_revealer)
        self.operation_log_toggle.connect("toggled", self._toggle_operation_log)

        self.operation_log.add_css_class("terminal")
        self.bottom_box = Gtk.Box(spacing=12)
        content.append(self.bottom_box)
        self.bottom_label = Gtk.Label(xalign=0, wrap=True, hexpand=True,
                                      css_classes=["caption", "summary-detail"])
        self.bottom_box.append(self.operation_log_toggle)
        self.bottom_box.append(self.bottom_label)
        self.apply_button = Gtk.Button(css_classes=["suggested-action", "pill"], valign=Gtk.Align.CENTER)
        self.apply_button.connect("clicked", self.on_primary_action)
        self.bottom_box.append(self.apply_button)

    @staticmethod
    def _scroller(child):
        return Gtk.ScrolledWindow(child=child, vexpand=True, min_content_height=100,
                                  hscrollbar_policy=Gtk.PolicyType.NEVER)

    @staticmethod
    def _new_list():
        return Gtk.ListBox(selection_mode=Gtk.SelectionMode.NONE, css_classes=["boxed-list", "packages"])

    def _show_status(self, state, title, detail):
        self.summary.set_visible(False)
        self.bottom_box.set_visible(False)
        self.pages.set_visible_child_name("status")
        loading = state == "loading"
        self.loading_spinner.set_visible(loading)
        self.status_icon.set_visible(not loading)
        self.status_icon.set_from_icon_name("emblem-ok-symbolic" if state == "success" else "dialog-warning-symbolic")
        self.status_icon.set_css_classes(["status-icon", state])
        self.status_title.set_label(title)
        self.status_detail.set_label(detail)
        self.retry.set_visible(not loading)
        self.retry.set_label("Verificar novamente" if state == "success" else "Tentar novamente")

    def _show_about(self, *_):
        dialog = Adw.AboutDialog(
            application_name="Central de atualizações do Arch",
            application_icon=APP_ID,
            version=APP_VERSION,
            developer_name="Elias Farah",
            website="https://github.com/eliasfarah/arch-update",
            issue_url="https://github.com/eliasfarah/arch-update/issues",
            comments="Consulte e instale atualizações do Arch Linux e do AUR.",
        )
        dialog.present(self.window)

    def set_busy(self, busy):
        self.busy = busy
        self.refresh_button.set_sensitive(not busy)
        self.apply_button.set_visible(not busy)
        self.operation_log_toggle.set_visible(self.operation_active or self.awaiting_refresh)
        self.bottom_label.set_visible(not self.operation_active and not self.awaiting_refresh)
        self.apply_button.set_hexpand(self.awaiting_refresh)
        self.apply_button.set_halign(Gtk.Align.END)
        self.apply_button.set_label("Conferir atualizações" if self.awaiting_refresh else "Instalar tudo")

    def filter_packages(self, *_):
        query = self.search.get_text().strip().casefold()
        total = 0
        for section, _, count, rows in self.groups.values():
            visible = 0
            for row in rows:
                match = query in row.search_text
                row.set_visible(match)
                visible += match
            section.set_visible(bool(visible))
            count.set_label(str(visible))
            total += visible
        self.count.set_visible(bool(query))
        self.count.set_label(f"{total} de {len(self.packages)}")
        self.package_placeholder.set_visible(not total)
        self.package_scroller.set_visible(bool(total))

    def set_notice(self, text=""):
        self.notice_label.set_label(text)
        self.notice.set_visible(bool(text))

    def refresh(self):
        if self.busy:
            return
        self.awaiting_refresh = False
        self.query_ok = False
        self.set_busy(True)
        self.set_notice()
        self._show_status("loading", "Buscando atualizações", "Consultando os repositórios do Arch Linux e o AUR…")
        self.search.set_text("")
        threading.Thread(target=self._check_worker, daemon=True).start()

    def _check_worker(self):
        checker = os.path.join(os.path.dirname(os.path.abspath(__file__)), "update_checker.py")
        if not os.path.isfile(checker):
            GLib.idle_add(self._show_updates, [], "O componente de consulta está ausente. Reinstale o aplicativo.", 1)
            return
        try:
            result = subprocess.run(
                [sys.executable, checker, "--force"],
                capture_output=True,
                text=True,
                timeout=360,
            )
            data = json.loads(result.stdout)
            entries = [
                (item["name"], item["oldVersion"], item["newVersion"], item["group"], item["source"])
                for item in data.get("updates", [])
            ]
            error = data.get("error", "")
            GLib.idle_add(self._show_updates, entries, error, result.returncode)
        except Exception as exc:
            GLib.idle_add(self._show_updates, [], str(exc), 1)

    def _show_updates(self, entries, err, code):
        self.packages = entries
        self.query_ok = not err and code == 0
        self.set_busy(False)
        timestamp = datetime.now().strftime("%H:%M")
        if not self.query_ok:
            self._show_status("error", "Falha na consulta", err or "Confira sua conexão e tente novamente.")
        elif not entries:
            self._show_status("success", "Sistema atualizado", f"Última verificação às {timestamp}")
        else:
            self._populate_packages(entries)
            self.summary.set_visible(True)
            self.bottom_box.set_visible(True)
            self.pages.set_visible_child_name("packages")
            total = len(entries)
            self.page_title.set_label("1 atualização disponível" if total == 1 else f"{total} atualizações disponíveis")
            self.page_subtitle.set_label(f"Arch Linux  ·  Verificado às {timestamp}")
            self.bottom_label.set_label("A lista pode mudar ao sincronizar os repositórios.")
            self.restart_hint.set_visible(any(requires_restart(item[0]) for item in entries))
        return GLib.SOURCE_REMOVE

    def _populate_packages(self, entries):
        for section, _, _, _ in self.groups.values():
            self.package_list.remove(section)
        self.groups.clear()
        for name, old, new, group, source in entries:
            if source not in self.groups:
                section = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
                heading = Gtk.Box(spacing=8, margin_start=4)
                heading.append(Gtk.Label(label=source, css_classes=["repository"]))
                count = Gtk.Label(css_classes=["repository-count", "dim-label", "caption"])
                heading.append(count)
                section.append(heading)
                packages = self._new_list()
                section.append(packages)
                self.package_list.append(section)
                self.groups[source] = section, packages, count, []
            _, packages, _, rows = self.groups[source]
            row = self._package_row(name, old, new, group)
            row.search_text = f"{name} {source}".casefold()
            packages.append(row)
            rows.append(row)
        self.filter_packages()
        self.package_scroller.get_vadjustment().set_value(0)

    @staticmethod
    def _package_row(name, old, new, group):
        row = Adw.ActionRow(title=name, use_markup=False, title_lines=1, subtitle_lines=2,
                            subtitle_selectable=True, activatable=False, selectable=False)
        if old or new:
            row.set_subtitle(f"{old}   →   {new}")
        icon = {"core": "preferences-system-symbolic", "aur": "system-users-symbolic",
                "multilib": "applications-engineering-symbolic"}.get(group, "package-x-generic-symbolic")
        row.add_prefix(Gtk.Image(icon_name=icon, valign=Gtk.Align.CENTER, css_classes=["package-icon"]))
        return row

    def on_primary_action(self, *_):
        if self.awaiting_refresh:
            self.refresh()
        else:
            self._begin_update()

    def _toggle_operation_log(self, button):
        visible = button.get_active()
        self.operation_log_revealer.set_reveal_child(visible)
        button.set_label("Ocultar terminal" if visible else "Ver terminal")

    def _clear_operation_packages(self):
        self.operation_package_list.remove_all()
        self.operation_package_placeholder.set_label("Aguardando pacotes…")
        self.operation_package_rows.clear()
        self.operation_finished_view = False
        self.operation_package_list.invalidate_filter()
        self.operation_current_package = None
        self.operation_current_action = "installing"
        self.operation_parse_buffer = ""

    def _add_operation_package(self, name, old="", new="", group="other", source=""):
        if name in self.operation_package_rows:
            return self.operation_package_rows[name]
        row = self._package_row(name, old, new, group)
        row.operation_state = "pending"
        status_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        status_box.set_valign(Gtk.Align.CENTER)
        spinner = Gtk.Spinner()
        spinner.set_size_request(24, 24)
        spinner.add_css_class("package-activity")
        spinner.set_visible(False)
        status_box.append(spinner)
        status = Gtk.Label(label="Aguardando", css_classes=["caption", "package-status-pending"])
        status_box.append(status)
        check = Gtk.Image.new_from_icon_name("emblem-ok-symbolic")
        check.add_css_class("package-status-done")
        check.set_visible(False)
        status_box.append(check)
        row.add_suffix(status_box)
        self.operation_package_list.append(row)
        self.operation_package_rows[name] = {
            "row": row, "spinner": spinner, "status": status, "check": check,
        }
        return self.operation_package_rows[name]

    def _filter_operation_package(self, row):
        return not self.operation_finished_view or getattr(row, "operation_state", "pending") in ("done", "failed")

    def _set_operation_package_status(self, name, state, action="installing"):
        widgets = self.operation_package_rows.get(name)
        if not widgets:
            widgets = self._add_operation_package(name)
        spinner = widgets["spinner"]
        status = widgets["status"]
        check = widgets["check"]
        widgets["row"].operation_state = state
        spinner.stop()
        spinner.set_visible(state == "running")
        if state == "running":
            spinner.start()
            status.set_label(PACMAN_ACTION_LABELS.get(action, "Processando"))
            status.set_css_classes(["caption"])
            check.set_visible(False)
        elif state == "done":
            status.set_label("Concluído")
            status.set_css_classes(["caption"])
            check.set_visible(True)
        elif state == "failed":
            status.set_label("Falhou")
            status.set_css_classes(["caption", "package-status-failed"])
            check.set_visible(False)
        elif state == "skipped":
            status.set_label("Não foi necessário")
            status.set_css_classes(["caption", "package-status-skipped"])
            check.set_visible(False)
        else:
            status.set_label("Aguardando")
            status.set_css_classes(["caption", "package-status-pending"])
            check.set_visible(False)
        self._update_operation_progress()

    def _update_operation_progress(self):
        total = len(self.operation_package_rows)
        completed = sum(
            1 for item in self.operation_package_rows.values()
            if item["check"].get_visible()
        )
        running = self.operation_current_package
        if total:
            action_label = PACMAN_ACTION_LABELS.get(self.operation_current_action, "Processando")
            self.operation_progress_label.set_label(
                f"{completed} de {total} concluídos"
                + (f" · {action_label} {running}" if running else "")
            )
            self.operation_progress.set_fraction(min(completed / total, 1.0))
            self.operation_progress.set_text(f"{completed} de {total}")
        else:
            self.operation_progress_label.set_label("Aguardando os pacotes do yay…")
            self.operation_progress.set_fraction(0)
            self.operation_progress.set_text("")

    def _track_operation_output(self, text):
        self.operation_parse_buffer += text.replace("\r", "\n")
        lines = self.operation_parse_buffer.split("\n")
        self.operation_parse_buffer = lines.pop()
        for line in lines:
            match = PACMAN_ACTION.search(line)
            if not match:
                continue
            action, name = match.groups()
            if self.operation_current_package and self.operation_current_package != name:
                self._set_operation_package_status(self.operation_current_package, "done")
            self.operation_current_package = name
            self.operation_current_action = action.casefold()
            self._set_operation_package_status(name, "running", self.operation_current_action)

    def _begin_update(self):
        if self.busy or not self.query_ok:
            return
        yay = shutil.which("yay")
        sudo = shutil.which("sudo")
        if not yay or not sudo:
            self.set_notice("Preciso encontrar yay e sudo para continuar.")
            return

        command = [yay, "-Syyu", "--sudo", sudo, "--sudoflags=-A", "--sudoloop=false",
                   "--noconfirm", "--answerupgrade", "None", "--answerclean", "None",
                   "--answerdiff", "None", "--answeredit", "None", "--cleanmenu=false",
                   "--diffmenu=false", "--editmenu=false", "--noremovemake",
                   "--combinedupgrade=false", "--useask=false", "--color=never", "--noprogressbar"]
        self.operation_active = True
        self.awaiting_refresh = False
        self.pages.set_visible_child_name("operation")
        self.restart_hint.set_visible(False)
        self.page_title.set_label("Atualizando o sistema")
        self.page_subtitle.set_label("Mantenha o computador ligado até terminar.")
        self.set_notice()
        self.operation_progress_label.set_visible(True)
        self.operation_progress.set_visible(True)
        self.operation_log.get_buffer().set_text("")
        self.operation_log_toggle.set_active(False)
        self.operation_log_revealer.set_reveal_child(False)
        self.operation_log_toggle.set_label("Ver terminal")
        self._clear_operation_packages()
        for name, old, new, group, source in self.packages:
            self._add_operation_package(name, old, new, group, source)
        self._update_operation_progress()
        self.set_busy(True)
        try:
            self.session = UpdateSession(
                command,
                on_output=lambda text: GLib.idle_add(self._append_operation_output, text),
                on_authentication=lambda request: GLib.idle_add(self._show_password_dialog, request),
                on_exit=lambda code: GLib.idle_add(self._operation_finished, code),
            )
            self.session.start()
        except Exception as exc:
            self.operation_active = False
            self.pages.set_visible_child_name("packages")
            self.restart_hint.set_visible(any(requires_restart(item[0]) for item in self.packages))
            self.page_title.set_label("Não foi possível iniciar")
            self.page_subtitle.set_label("Confira os detalhes e tente novamente.")
            self.set_busy(False)
            self.set_notice(str(exc))

    def _append_operation_output(self, text):
        text = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07]*(?:\x07|\x1b\\)", "", text)
        self._track_operation_output(text)
        text = text.replace("\r", "\n")
        if not text:
            return GLib.SOURCE_REMOVE
        buffer = self.operation_log.get_buffer()
        buffer.insert(buffer.get_end_iter(), text)
        if buffer.get_char_count() > 250000:
            buffer.delete(buffer.get_start_iter(), buffer.get_iter_at_offset(buffer.get_char_count() - 200000))
        self.operation_log.scroll_to_iter(buffer.get_end_iter(), 0.0, False, 0.0, 1.0)
        return GLib.SOURCE_REMOVE

    def _show_password_dialog(self, request):
        if not self.operation_active:
            request.respond(None)
            return GLib.SOURCE_REMOVE
        dialog = Adw.AlertDialog(heading="Autenticação necessária",
                                 body="Digite sua senha de administrador para continuar a atualização.")
        password = Gtk.PasswordEntry(show_peek_icon=True, placeholder_text="Senha")
        dialog.set_extra_child(password)
        dialog.add_response("cancel", "Cancelar")
        dialog.add_response("authenticate", "Continuar")
        dialog.set_response_appearance("authenticate", Adw.ResponseAppearance.SUGGESTED)
        dialog.set_default_response("authenticate")
        dialog.set_close_response("cancel")
        self.password_dialog = dialog
        self.password_request = request

        def respond(_dialog, response):
            value = password.get_text() if response == "authenticate" else None
            password.set_text("")
            self.password_dialog = None
            self.password_request = None
            request.respond(value)

        def authenticate(_entry):
            dialog.set_close_response("authenticate")
            dialog.close()

        dialog.connect("response", respond)
        password.connect("activate", authenticate)
        dialog.present(self.window)
        password.grab_focus()
        return GLib.SOURCE_REMOVE

    def _operation_finished(self, code):
        if self.operation_parse_buffer:
            match = PACMAN_ACTION.search(self.operation_parse_buffer)
            if match:
                action, name = match.groups()
                self.operation_current_package = name
                self.operation_current_action = action.casefold()
                self._set_operation_package_status(name, "running", self.operation_current_action)
            self.operation_parse_buffer = ""
        if code == 0:
            if self.operation_current_package:
                self._set_operation_package_status(self.operation_current_package, "done")
            self.operation_current_package = None
            self._update_operation_progress()
            for name, widgets in self.operation_package_rows.items():
                if not widgets["check"].get_visible():
                    self._set_operation_package_status(name, "skipped")
        elif self.operation_current_package:
            self._set_operation_package_status(self.operation_current_package, "failed")
            self.operation_current_package = None
            self._update_operation_progress()
        if self.password_dialog:
            self.password_dialog.force_close()
        self.operation_active = False
        self.operation_finished_view = True
        self.operation_package_list.invalidate_filter()
        completed = sum(item["row"].operation_state == "done" for item in self.operation_package_rows.values())
        self.operation_package_placeholder.set_label("Nenhum pacote foi processado nesta operação.")
        self.session = None
        self.awaiting_refresh = True
        self.set_busy(False)
        self.operation_progress.set_visible(False)
        self.operation_progress_label.set_visible(False)
        self.page_title.set_label("Atualização concluída" if code == 0 else "Atualização interrompida")
        self.page_subtitle.set_label("1 pacote concluído" if completed == 1 else f"{completed} pacotes concluídos")
        if code == 0:
            self._request_indicator_refresh()
            self.set_notice()
            if any(requires_restart(name) and item["row"].operation_state == "done"
                   for name, item in self.operation_package_rows.items()):
                self._offer_restart()
        else:
            self.set_notice("Alguns pacotes podem ter sido atualizados. Confira o terminal antes de tentar novamente.")
        return GLib.SOURCE_REMOVE

    def _offer_restart(self):
        dialog = Adw.AlertDialog(heading="Reiniciar agora?",
                                 body="Algumas atualizações precisam de uma reinicialização. Salve seu trabalho antes de continuar.")
        dialog.add_response("later", "Mais tarde")
        dialog.add_response("restart", "Reiniciar")
        dialog.set_response_appearance("restart", Adw.ResponseAppearance.SUGGESTED)
        dialog.set_default_response("later")
        dialog.set_close_response("later")

        def respond(_dialog, response):
            if response == "restart":
                try:
                    Gio.DBusProxy.new_for_bus_sync(Gio.BusType.SESSION, Gio.DBusProxyFlags.NONE, None,
                        "org.gnome.SessionManager", "/org/gnome/SessionManager", "org.gnome.SessionManager", None
                    ).call("Reboot", None, Gio.DBusCallFlags.NONE, -1, None, None, None)
                except GLib.Error as exc:
                    self.set_notice(f"Não foi possível solicitar o reinício: {exc.message}")
        dialog.connect("response", respond)
        dialog.present(self.window)

    def _request_indicator_refresh(self):
        cache_dir = os.path.join(GLib.get_user_cache_dir(), "arch-update-center")
        temporary_path = None
        try:
            os.makedirs(cache_dir, mode=0o700, exist_ok=True)
            fd, temporary_path = tempfile.mkstemp(prefix=".refresh-", dir=cache_dir)
            with os.fdopen(fd, "w", encoding="utf-8") as marker:
                marker.write("Atualização concluída\n")
            os.replace(temporary_path, os.path.join(cache_dir, "refresh-request"))
        except OSError as exc:
            if temporary_path:
                try:
                    os.unlink(temporary_path)
                except OSError:
                    pass
            print(f"Não foi possível solicitar atualização do indicador: {exc}", file=sys.stderr)

    def _on_close_request(self, *_):
        if not self.operation_active:
            return False
        dialog = Adw.AlertDialog(heading="Atualização em andamento",
                                 body="Aguarde a atualização terminar antes de fechar a Central.")
        dialog.add_response("ok", "Entendi")
        dialog.set_close_response("ok")
        dialog.present(self.window)
        return True


if __name__ == "__main__":
    UpdateCenter().run()
