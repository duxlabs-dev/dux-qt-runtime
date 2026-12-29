import unittest
from types import SimpleNamespace

import walk


class Targets(unittest.TestCase):
    def test_missing_target_names_the_request(self):
        app = SimpleNamespace(dump=lambda: [], **dict.fromkeys("key type say hold let ask".split()))
        with self.assertRaisesRegex(walk.MissingTarget, "Documents"):
            walk.Walker(app).find("Documents", nth=-1)

    def test_only_the_same_missing_target_is_excused(self):
        def step(problem=""):
            return [{"step": "open", "problem": problem}]
        missing = step("MissingTarget: Documents")
        self.assertFalse(walk.failed(missing, missing))
        self.assertFalse(walk.failed(missing, step()))
        self.assertTrue(walk.failed(step(), missing))
        self.assertTrue(walk.failed(step("MissingTarget: Home"), missing))
        self.assertTrue(walk.failed(step("IndexError"), step("IndexError")))
        self.assertTrue(walk.failed(step(), []))

    def test_drag_modifier_does_not_query_the_target_twice(self):
        from files_drop import drop
        from unittest.mock import Mock

        app = Mock(at=(100, 50))
        walker = walk.Walker(app)
        walker.find = Mock(side_effect=[(20, 10), (100, 50)])
        _, drag = next(drop("copy", "source", "folder", late="ctrl"))
        drag(walker)
        app.move.assert_called_with(105, 50, 4)

    def test_bounded_panel_uses_its_screen_origin_for_clicks(self):
        from rig import App
        app = SimpleNamespace(sway_msg=lambda _: [], windows=lambda: [])
        panel = {"size": [904, 594], "global": [0, 0], "layerOrigin": [508, 10]}
        self.assertEqual(App.layer(app, panel), [508, 10])
        self.assertEqual(App.layer(app, {"size": [904, 594], "global": [7, 9]}), [7, 9])

    def test_calendar_today_uses_the_sandbox_clock(self):
        import datetime
        import tempfile
        from pathlib import Path
        from unittest.mock import patch
        import specs

        with tempfile.TemporaryDirectory() as folder, patch.object(specs, "datetime", wraps=datetime) as clock:
            clock.datetime.now.return_value = datetime.datetime(2027, 1, 1, 1, tzinfo=datetime.timezone.utc)
            clock.date.today.return_value = datetime.date(2026, 12, 31)
            clock.timedelta = datetime.timedelta
            clock.timezone = datetime.timezone
            home = Path(folder)
            specs.calendar(home)
            clock.datetime.now.assert_called_once_with(datetime.timezone.utc)
            self.assertIn("DTSTART:20270101T080000Z", (home / "cal/Home/all.ics").read_text())

    def test_calendar_overflow_with_extra_events(self):
        from moves import today_overflow
        self.assertTrue(today_overflow({"text": "+4 more"}))
        self.assertTrue(today_overflow({"text": "+6 more"}))
        self.assertFalse(today_overflow({"text": "+1 more"}))
        self.assertFalse(today_overflow({"text": "Show more"}))

    def test_file_menu_dismisses_popups_but_preserves_explicit_selection(self):
        from unittest.mock import Mock
        import files_use
        steps = dict(files_use.MENUS)
        w = Mock()
        steps["duplicate"](w)
        w.keys.assert_called_with("esc")
        w.reset_mock()
        steps["menu of all"](w)
        w.keys.assert_called_once_with("ctrl+a")

    def test_many_returns_to_first_visible_row(self):
        from unittest.mock import Mock, call
        import files_pad
        w = Mock()
        files_pad.VIEWS[0][1](w)
        self.assertEqual(w.keys.call_args_list, [call("alt+home"), call("home")])
        w.click.assert_called_with("Many", times=2)

    def test_calendar_notes_targets_the_multiline_field_in_the_dialog(self):
        from cal_typing import PARTS
        from unittest.mock import Mock
        def field(height):
            return {"kind": "field", "box": [56, 472, 480, height]}
        app = Mock()
        app.dump.return_value = [{"title": "New event", "where": "EventDetailsModal:11",
                                  "items": [field(24), field(96)], "focus": field(96)}]
        app.origin.return_value = (680, 272)
        PARTS["notes-424"][0][1](walk.Walker(app))
        app.move.assert_called_with(976, 792, 4)

    def test_calendar_edits_use_the_dialog_even_when_parent_is_first(self):
        from unittest.mock import Mock
        import cal_activation
        import cal_text
        app = Mock()
        app.dump.return_value = [
            {"title": "Main", "where": "CalendarWindow:11",
             "items": [{"text": "Work today 1", "box": [500, 300, 100, 20]}]},
            {"title": "New event", "where": "EventDetailsModal:11",
             "items": [{"kind": "field", "box": [56, 472, 480, 96]}]},
        ]
        app.origin.side_effect = lambda name: (680, 272) if name == "New event" else (0, 0)
        w = walk.Walker(app)
        dict(cal_text.FIELD)["title"](w)
        app.move.assert_called_with(880, 364, 4)
        dict(cal_text.AREA)["area"](w)
        app.move.assert_called_with(976, 792, 4)
        dict(cal_activation.PARTS["event"])["event"](w)
        app.move.assert_called_with(550, 310, 4)

    def test_control_centre_stays_open_after_edit_escape(self):
        from unittest.mock import Mock
        import shell_pointer
        import shell_use
        w = Mock()
        steps = dict(shell_pointer.CONTROL)
        steps["control"](w)
        w.over.assert_called_with("lan")
        steps["edit"](w)
        w.click.assert_called_with("dashboard_2_edit")
        names = list(dict(shell_use.CONTROL))
        self.assertEqual(names[names.index("edit left") + 1], "slider")

    def test_preview_copy_checks_the_real_selection_on_both_channels(self):
        from unittest.mock import MagicMock
        import files_use
        w = MagicMock()
        w.a.dump.return_value = [{"active": True, "focus": {"sel": "x\nx"}}]
        w.a.client.side_effect = [b"x\nx", b"stale"]
        with self.assertRaises(AssertionError):
            dict(files_use.PREVIEW)["text held"](w)
        w.a.dump.return_value[0]["focus"]["sel"] = ""
        with self.assertRaises(AssertionError):
            dict(files_use.PREVIEW)["text held"](w)

    def test_keyboard_copy_preserves_primary(self):
        from unittest.mock import MagicMock
        import files_text
        w = MagicMock()
        w.a.client.return_value = b"wrong"
        with self.assertRaises(AssertionError):
            dict(files_text.FIELD)["outside primary"](w)
