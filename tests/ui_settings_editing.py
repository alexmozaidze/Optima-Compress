"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Edit each encoding option and keep the draft values honest.
"""

from ui_harness import AppWindowTests
from ui_selection_helpers import SelectionHelpers
from ui_settings_helpers import SettingsHelpers


class SettingsEditingTests(SelectionHelpers, SettingsHelpers, AppWindowTests):
    def test_mixed_segment_options_announce_mixed_values(self):
        self.click(self.rows[0])
        self.choose("SettingsOptions::codec-bar", "Quality (AV1)")
        self.click(self.rows[1], control=True)
        elements = self.call(
            "get_element_tree",
            elementHandle=self.find("SettingsOptions::codec-bar"),
            maxElements=100,
        )["elements"]
        radios = [
            element
            for element in elements
            if element.get("accessibleRole") == "RadioButton"
        ]
        self.assertTrue(radios)
        self.assertTrue(
            all(
                element.get("accessibleDescription") == "Mixed values"
                for element in radios
            ),
            radios,
        )

    def test_invalid_numeric_drafts_do_not_replace_clip_options(self):
        self.click(self.rows[0])
        for bar in ["frame-rate-bar", "size-bar", "resolution-bar"]:
            self.choose(f"SettingsOptions::{bar}", "Custom")
        for identifier in [
            "frame-rate-input",
            "size-input",
            "custom-width",
            "custom-height",
        ]:
            field = self.find(f"SettingsOptions::{identifier}")
            for value in ["abc", "-5", "0", "", "inf", "NaN", "1e999"]:
                with self.subTest(field=identifier, value=value):
                    self.call("set_element_value", elementHandle=field, value=value)
                    self.assert_encoding(
                        self.rows[0], "H.264", "1920 × 1080", "8 MB", "60 FPS"
                    )
                    properties = self.call(
                        "get_element_properties", elementHandle=field
                    )
                    self.assertEqual(
                        properties.get("accessibleDescription"),
                        "Enter a positive, finite number.",
                    )
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::frame-rate-input"),
            value="59.94",
        )
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::size-input"),
            value="16",
        )
        self.assert_encoding(self.rows[0], "H.264", "1920 × 1080", "16 MB", "59.94 FPS")

    def test_deselected_empty_custom_field_does_not_announce_a_validation_error(self):
        self.click(self.rows[0])
        self.choose("SettingsOptions::size-bar", "Custom")
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::size-input"),
            value="16",
        )
        self.click(self.rows[1])
        self.choose("SettingsOptions::size-bar", "Custom")
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::size-input"),
            value="24",
        )
        self.click(self.rows[0], control=True)
        field = self.find("SettingsOptions::size-input")
        mixed = self.call("get_element_properties", elementHandle=field)
        self.assertEqual(mixed.get("accessibleValue", ""), "")
        self.assertEqual(mixed.get("accessibleDescription"), "Mixed values")
        self.call("dispatch_key_event", windowHandle=self.window, text="\u001b")
        inactive = self.call("get_element_properties", elementHandle=field)
        self.assertFalse(inactive.get("accessibleEnabled", False))
        self.assertEqual(inactive.get("accessibleDescription", ""), "")

    def test_frame_rate_sits_to_the_right_of_codec(self):
        self.click(self.rows[0])
        self.scroll_settings(10000)
        codec = self.call(
            "get_element_properties",
            elementHandle=self.find("SettingsOptions::codec-bar"),
        )
        frame_rate = self.call(
            "get_element_properties",
            elementHandle=self.find("SettingsOptions::frame-rate-bar"),
        )
        self.assertAlmostEqual(
            codec["absolutePosition"]["y"], frame_rate["absolutePosition"]["y"], delta=1
        )
        self.assertGreater(
            frame_rate["absolutePosition"]["x"],
            codec["absolutePosition"].get("x", 0) + codec["size"]["width"],
        )
        self.assertEqual(
            self.checked_options("SettingsOptions::frame-rate-bar"), ["60"]
        )

    def test_frame_rate_edits_persist_per_video_and_only_share_the_edited_field(self):
        self.click(self.rows[0])
        panel = self.find("AppWindow::settings-panel")
        initial = self.call("get_element_properties", elementHandle=panel)
        self.choose("SettingsOptions::frame-rate-bar", "15")
        self.assertEqual(
            self.checked_options("SettingsOptions::frame-rate-bar"), ["15"]
        )
        self.click(self.rows[1])
        self.assertEqual(
            self.checked_options("SettingsOptions::frame-rate-bar"), ["60"]
        )
        self.click(self.rows[0], control=True)
        self.assertEqual(self.checked_options("SettingsOptions::frame-rate-bar"), [])
        self.choose("SettingsOptions::codec-bar", "Quality (AV1)")
        self.assertEqual(self.checked_options("SettingsOptions::frame-rate-bar"), [])
        self.choose("SettingsOptions::frame-rate-bar", "Custom")
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::frame-rate-input"),
            value="45",
        )
        self.click(self.rows[0])
        shown = self.call("get_element_properties", elementHandle=panel)
        self.assertEqual(shown["size"]["width"], initial["size"]["width"])
        self.assertAlmostEqual(
            shown["absolutePosition"]["y"] + shown["size"]["height"],
            initial["absolutePosition"]["y"] + initial["size"]["height"],
            delta=1,
        )
        self.assertEqual(
            self.checked_options("SettingsOptions::frame-rate-bar"), ["Custom"]
        )
        self.assertEqual(self.value("SettingsOptions::frame-rate-input"), "45")
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::frame-rate-input"),
            value="48",
        )
        self.click(self.rows[1], control=True)
        self.assertEqual(
            self.checked_options("SettingsOptions::frame-rate-bar"), ["Custom"]
        )
        self.assertEqual(self.value("SettingsOptions::frame-rate-input"), "")
        self.choose("SettingsOptions::size-bar", "25 MB")
        self.assertEqual(self.value("SettingsOptions::frame-rate-input"), "")
        self.click(self.rows[0])
        self.assertEqual(self.value("SettingsOptions::frame-rate-input"), "48")
        self.click(self.rows[1])
        self.assertEqual(self.value("SettingsOptions::frame-rate-input"), "45")
        self.choose("SettingsOptions::frame-rate-bar", "60")
        self.assertEqual(
            self.checked_options("SettingsOptions::frame-rate-bar"), ["60"]
        )
        self.click(self.find("HeaderToolbar::clear-touch"))
        self.assert_no_segmented_selection()
        self.click(self.rows[0])
        self.assertEqual(
            self.checked_options("SettingsOptions::frame-rate-bar"), ["Custom"]
        )
        self.assertEqual(self.value("SettingsOptions::frame-rate-input"), "48")
