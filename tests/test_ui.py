import unittest
from unittest.mock import patch

from main import Adw, Gdk, Gio, UpdateCenter


PACKAGES = [
    ("linux", "1", "2", "core", "Core"),
    ("mesa", "1", "2", "extra", "Extra"),
    ("custom", "1", "2", "other", "Local"),
]


@unittest.skipUnless(Gdk.Display.get_default(), "GTK display required")
class InterfaceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        Adw.init()
        cls.app = UpdateCenter()
        cls.app.set_flags(Gio.ApplicationFlags.NON_UNIQUE)
        cls.app.register()
        cls.app.window = Adw.ApplicationWindow(application=cls.app)
        cls.app._install_styles()
        cls.app.build_ui()

    @classmethod
    def tearDownClass(cls):
        cls.app.window.destroy()

    def setUp(self):
        self.show_packages()

    def show_packages(self):
        self.app.awaiting_refresh = False
        self.app.search.set_text("")
        self.app.set_notice()
        self.app._show_updates(PACKAGES, "", 0)

    def test_search_preserves_full_upgrade(self):
        app = self.app
        self.assertTrue(app.restart_hint.get_visible())
        self.assertFalse(app.notice.get_visible())
        app.search.set_text("LOCAL")
        app.filter_packages()
        self.assertEqual(app.count.get_label(), "1 de 3")
        self.assertFalse(app.groups["Core"][0].get_visible())
        self.assertEqual(app.apply_button.get_label(), "Instalar tudo")
        self.assertEqual(len(app.packages), 3)
        app.search.set_text("missing")
        app.filter_packages()
        self.assertTrue(app.package_placeholder.get_visible())

    def test_status_pages(self):
        app = self.app
        with patch("main.threading.Thread"):
            app.refresh()
        self.assertTrue(app.loading_spinner.get_visible())
        self.assertFalse(app.bottom_box.get_visible())
        app._show_updates([], "Erro <AUR>", 1)
        self.assertFalse(app.query_ok)
        self.assertEqual(app.status_detail.get_label(), "Erro <AUR>")
        self.assertTrue(app.retry.get_visible())
        app._show_updates([], "", 0)
        self.assertEqual(app.status_title.get_label(), "Sistema atualizado")
        self.assertFalse(app.bottom_box.get_visible())

    @patch("main.shutil.which", return_value="/mock")
    @patch("main.UpdateSession")
    def test_progress_and_retry(self, session, which):
        app = self.app
        app._begin_update()
        session.return_value.start.assert_called_once()
        app._append_operation_output("upgrading linux...\nupgrading mesa...\n")
        self.assertAlmostEqual(app.operation_progress.get_fraction(), 1 / 3)
        app.operation_log_toggle.set_active(True)
        self.assertTrue(app.operation_log_revealer.get_reveal_child())
        app._operation_finished(1)
        self.assertEqual(app.operation_package_rows["mesa"]["row"].operation_state, "failed")
        self.assertTrue(app.awaiting_refresh)
        self.assertTrue(app.apply_button.get_visible())
        self.show_packages()
        app._begin_update()
        self.assertTrue(app.operation_progress.get_visible())
        app._append_operation_output("upgrading linux...\n")
        with patch.object(app, "_request_indicator_refresh"), patch.object(app, "_offer_restart") as restart:
            app._operation_finished(0)
            restart.assert_called_once()
        self.assertEqual(app.page_subtitle.get_label(), "1 pacote concluído")
