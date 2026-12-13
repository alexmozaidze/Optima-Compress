"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Select rows by click, range and drag, and read the list itself.
"""

import time
from concurrent.futures import ThreadPoolExecutor

from ui_harness import AppWindowTests
from ui_selection_helpers import SelectionHelpers
from ui_settings_helpers import SettingsHelpers


class SelectionRowTests(SelectionHelpers, SettingsHelpers, AppWindowTests):
    def test_video_rows_have_no_action_buttons(self):
        for row in self.rows:
            self.reveal_row(row)
            elements = self.call(
                "get_element_tree", elementHandle=row, maxElements=500
            )["elements"]
            buttons = [
                element
                for element in elements
                if element.get("accessibleRole") == "Button"
            ]
            self.assertEqual(buttons, [])

    def test_keyboard_activation_keeps_video_row_focus(self):
        for key in [" ", "\n"]:
            with self.subTest(key=key):
                self.click(self.rows[0])
                self.click(self.rows[1], control=True)
                self.assertEqual(self.selected(), [True, True, False])
                self.call("dispatch_key_event", windowHandle=self.window, text=key)
                self.assertEqual(self.selected(), [False, True, False])
                self.call("dispatch_key_event", windowHandle=self.window, text="\u001b")
                self.assertEqual(self.selected(), [False, False, False])
                self.call("dispatch_key_event", windowHandle=self.window, text=key)
                self.assertEqual(self.selected(), [False, True, False])

    def test_keyboard_activation_toggles_the_focused_audio_row(self):
        for key in [" ", "\n"]:
            with self.subTest(key=key):
                self.click(self.rows[1])
                track = self.audio_track("Party chat")
                self.assertFalse(track.get("accessibleChecked", False))
                self.click(track["handle"])
                self.assertTrue(
                    self.audio_track("Party chat").get("accessibleChecked", False)
                )
                self.call("dispatch_key_event", windowHandle=self.window, text=key)
                self.assertFalse(
                    self.audio_track("Party chat").get("accessibleChecked", False)
                )

    def test_plain_click_and_control_toggle(self):
        self.click(self.rows[0])
        self.assertEqual(self.selected(), [True, False, False])
        self.assertIn("1 of 3 videos selected", self.labels())
        self.click(self.rows[2], control=True)
        self.assertEqual(self.selected(), [True, False, True])
        self.assertIn("2 of 3 videos selected", self.labels())
        self.click(self.rows[0], control=True)
        self.assertEqual(self.selected(), [False, False, True])
        self.click(self.rows[1])
        self.assertEqual(self.selected(), [False, True, False])

    def test_shift_range_preserves_anchor(self):
        self.click(self.rows[2])
        self.click(self.rows[0], shift=True)
        self.assertEqual(self.selected(), [True, True, True])
        self.click(self.rows[1], shift=True)
        self.assertEqual(self.selected(), [False, True, True])

    def test_control_shift_adds_a_range(self):
        self.click(self.rows[0])
        self.click(self.rows[2], control=True)
        self.click(self.rows[1], control=True, shift=True)
        self.assertEqual(self.selected(), [True, True, True])

    def test_reverse_box_and_control_box_toggle(self):
        self.box()
        self.assertEqual(self.selected(), [False, True, True])
        self.box(start=self.rows[2], target_x=5, control=True)
        self.assertEqual(self.selected(), [False, False, False])

    def sample_selection(self, observed_counts):
        labels = self.labels(self.find("AppWindow::selection-toolbar"))
        total = len(self.rows)
        for count in [1, 2, 3]:
            label = f"{count} of {total} videos selected"
            if label in labels:
                observed_counts.add(count)

    def test_settings_follow_selection_before_box_drag_finishes(self):
        self.assertNotIn("videos selected", self.labels())
        observed_counts = set()
        with ThreadPoolExecutor(max_workers=1) as executor:
            drag = executor.submit(self.box, target_row=self.rows[0])
            while not drag.done():
                self.sample_selection(observed_counts)
                time.sleep(0.02)
            drag.result()
        self.sample_selection(observed_counts)
        self.assertEqual(observed_counts, {1, 2, 3})
        self.assertEqual(self.selected(), [True, True, True])
        self.assertIn("3 of 3 videos selected", self.labels())

    def test_shift_box_adds_without_clearing(self):
        self.click(self.rows[0])
        self.box(start=self.rows[1], target_row=self.rows[2], target_x=5, shift=True)
        self.assertEqual(self.selected(), [True, True, True])

    def test_clear_button_and_escape(self):
        self.click(self.rows[0])
        self.click(self.find("HeaderToolbar::clear-touch"))
        self.assertEqual(self.selected(), [False, False, False])
        self.click(self.rows[1])
        self.call("dispatch_key_event", windowHandle=self.window, text="\u001b")
        self.assertEqual(self.selected(), [False, False, False])

    def test_escape_clears_selection_after_settings_take_focus(self):
        self.click(self.rows[0])
        self.choose("SettingsOptions::codec-bar", "Quality (AV1)")
        self.call("dispatch_key_event", windowHandle=self.window, text="\u001b")
        self.assertEqual(self.selected(), [False, False, False])
        self.click(self.rows[0])
        self.choose("SettingsOptions::size-bar", "Custom")
        self.click(self.find("SettingsOptions::size-input"))
        self.call("dispatch_key_event", windowHandle=self.window, text="\u001b")
        self.assertEqual(self.selected(), [False, False, False])
        self.click(self.rows[0])
        self.assert_encoding(self.rows[0], "AV1", "720p", "8 MB")

    def test_populated_list_never_shows_the_empty_notice(self):
        self.assertNotIn("No videos selected", self.labels())
        self.click(self.rows[0])
        self.assertNotIn("No videos selected", self.labels())
        self.click(self.find("HeaderToolbar::clear-touch"))
        self.assert_no_segmented_selection()

    def test_row_selection_highlight_fades_in_and_out(self):
        elements = self.call(
            "get_element_tree", elementHandle=self.rows[0], maxElements=100
        )["elements"]
        highlight = next(
            entry["handle"]
            for entry in elements
            if any(
                item.get("id") == "ClipRow::selection-highlight"
                for item in entry.get("typeNamesAndIds", [])
            )
        )
        self.wait_for_opacity(highlight, 0)
        self.click(self.rows[0])
        entering = self.wait_for_partial_opacity(highlight)
        self.assertGreater(entering, 0)
        self.assertLess(entering, 1)
        self.assertEqual(self.selected(), [True, False, False])
        self.wait_for_opacity(highlight, 1)
        self.click(self.rows[0], control=True)
        leaving = self.wait_for_partial_opacity(highlight)
        self.assertGreater(leaving, 0)
        self.assertLess(leaving, 1)
        self.assertEqual(self.selected(), [False, False, False])
        self.wait_for_opacity(highlight, 0)

    def test_menu_leaves_the_video_list_scrollable(self):
        videos = self.call(
            "get_element_properties", elementHandle=self.find("AppWindow::video-list")
        )
        self.assertGreater(videos["size"]["height"], 0)
        self.call(
            "scroll_element",
            elementHandle=self.find("VideoList::list-scroll"),
            deltaY=-10000,
            deltaX=0,
        )
        last = self.call("get_element_properties", elementHandle=self.rows[-1])
        self.assertLessEqual(
            last["absolutePosition"]["y"] + last["size"]["height"],
            videos["absolutePosition"]["y"] + videos["size"]["height"],
        )
