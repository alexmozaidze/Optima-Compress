"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Show and edit the options a mixed selection disagrees about.
"""

import time

from ui_harness import AppWindowTests
from ui_selection_helpers import SelectionHelpers
from ui_settings_helpers import SettingsHelpers


class SettingsConflictTests(SelectionHelpers, SettingsHelpers, AppWindowTests):
    def test_edits_only_change_selected_videos_and_survive_deselection(self):
        self.click(self.rows[0])
        self.click(self.rows[2], control=True)
        self.choose("SettingsOptions::codec-bar", "Quality (AV1)")
        self.choose("SettingsOptions::size-bar", "Custom")
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::size-input"),
            value="12",
        )
        self.assert_encoding(self.rows[0], "AV1", "720p", "12 MB")
        self.assert_encoding(self.rows[1], "H.264", "720p", "20 MB")
        self.assert_encoding(self.rows[2], "AV1", "720p", "12 MB")
        self.click(self.rows[1])
        self.click(self.rows[2], control=True)
        self.assertEqual(self.checked_options("SettingsOptions::codec-bar"), [])
        self.assertEqual(
            self.checked_options("SettingsOptions::resolution-bar"), ["720p"]
        )
        self.choose("SettingsOptions::resolution-bar", "1080p")
        self.assert_encoding(self.rows[0], "AV1", "720p", "12 MB")
        self.assert_encoding(self.rows[1], "H.264", "1080p", "20 MB")
        self.assert_encoding(self.rows[2], "AV1", "1080p", "12 MB")

    def test_conflicting_segments_are_unselected_without_clearing_shared_settings(self):
        self.click(self.rows[0])
        self.choose("SettingsOptions::codec-bar", "Quality (AV1)")
        self.choose("SettingsOptions::size-bar", "25 MB")
        self.choose("SettingsOptions::resolution-bar", "1080p")
        self.click(self.rows[1], control=True)
        for bar in ["codec-bar", "size-bar", "resolution-bar"]:
            self.assertEqual(self.checked_options(f"SettingsOptions::{bar}"), [])
        self.click(self.rows[2], control=True)
        for bar in ["codec-bar", "size-bar", "resolution-bar"]:
            self.assertEqual(self.checked_options(f"SettingsOptions::{bar}"), [])
        self.click(self.rows[2], control=True)
        self.assert_encoding(self.rows[0], "AV1", "1080p", "25 MB")
        self.assert_encoding(self.rows[1], "H.264", "720p", "20 MB")
        self.choose("SettingsOptions::codec-bar", "Compatibility (H.264)")
        self.assertEqual(
            self.checked_options("SettingsOptions::codec-bar"),
            ["Compatibility (H.264)"],
        )
        self.assertEqual(self.checked_options("SettingsOptions::size-bar"), [])
        self.assertEqual(self.checked_options("SettingsOptions::resolution-bar"), [])
        self.click(self.rows[1], control=True)
        self.assertEqual(self.checked_options("SettingsOptions::size-bar"), ["25 MB"])
        self.assertEqual(
            self.checked_options("SettingsOptions::resolution-bar"), ["1080p"]
        )
        self.click(self.rows[1])
        self.assertEqual(self.checked_options("SettingsOptions::size-bar"), ["20 MB"])
        self.assertEqual(
            self.checked_options("SettingsOptions::resolution-bar"), ["720p"]
        )

    def test_matching_segments_remain_selected_in_a_mixed_selection(self):
        self.click(self.rows[2])
        self.choose("SettingsOptions::codec-bar", "Quality (AV1)")
        self.click(self.rows[0], control=True)
        self.assertEqual(self.checked_options("SettingsOptions::codec-bar"), [])
        self.assertEqual(self.checked_options("SettingsOptions::size-bar"), ["20 MB"])
        self.assertEqual(
            self.checked_options("SettingsOptions::resolution-bar"), ["720p"]
        )

    def test_highlight_appears_at_selected_option_after_mixed_selection(self):
        self.click(self.rows[0])
        self.choose("SettingsOptions::codec-bar", "Quality (AV1)")
        self.click(self.rows[1], control=True)
        deadline = time.monotonic() + 2
        while self.codec_highlight()[0].get("computedOpacity", 0) > 0:
            self.assertLess(
                time.monotonic(),
                deadline,
                "Mixed selection highlight did not disappear",
            )
            time.sleep(0.02)
        self.choose("SettingsOptions::codec-bar", "Compatibility (H.264)")
        pill, selected = self.codec_highlight()
        self.assertIsNotNone(selected)
        self.assertAlmostEqual(
            self.horizontal_center(pill), self.horizontal_center(selected), delta=1
        )

    def test_highlight_still_slides_between_selected_options(self):
        self.click(self.rows[0])
        pill, selected = self.codec_highlight()
        self.wait_for_opacity(pill["handle"], 1)
        self.choose("SettingsOptions::codec-bar", "Quality (AV1)")
        pill, selected = self.codec_highlight()
        self.assertIsNotNone(selected)
        self.assertGreater(
            abs(self.horizontal_center(pill) - self.horizontal_center(selected)), 1
        )
        deadline = time.monotonic() + 2
        while abs(self.horizontal_center(pill) - self.horizontal_center(selected)) > 1:
            self.assertLess(
                time.monotonic(),
                deadline,
                "Highlight did not reach the selected option",
            )
            time.sleep(0.02)
            pill, selected = self.codec_highlight()

    def test_conflicting_custom_values_are_blank_and_edits_preserve_other_values(self):
        self.click(self.rows[0])
        self.click(self.rows[1], control=True)
        self.choose("SettingsOptions::size-bar", "Custom")
        self.choose("SettingsOptions::resolution-bar", "Custom")
        self.click(self.rows[0])
        for identifier, value in [
            ("size-input", "12"),
            ("custom-width", "1280"),
            ("custom-height", "720"),
        ]:
            self.call(
                "set_element_value",
                elementHandle=self.find(f"SettingsOptions::{identifier}"),
                value=value,
            )
        self.click(self.rows[1], control=True)
        self.assertEqual(self.checked_options("SettingsOptions::size-bar"), ["Custom"])
        self.assertEqual(
            self.checked_options("SettingsOptions::resolution-bar"), ["Custom"]
        )
        for identifier in ["size-input", "custom-width", "custom-height"]:
            self.assertEqual(self.value(f"SettingsOptions::{identifier}"), "")
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::custom-width"),
            value="1600",
        )
        self.assertEqual(self.value("SettingsOptions::custom-width"), "1600")
        self.assertEqual(self.value("SettingsOptions::custom-height"), "")
        self.assert_encoding(self.rows[0], "H.264", "1600 × 720", "12 MB")
        self.assert_encoding(self.rows[1], "H.264", "1600 × 1080", "8 MB")
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::size-input"),
            value="16",
        )
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::custom-height"),
            value="900",
        )
        for row in self.rows[:2]:
            self.assert_encoding(row, "H.264", "1600 × 900", "16 MB")
