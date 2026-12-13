"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Follow the selection state in the settings panel.
"""

from ui_harness import AppWindowTests
from ui_selection_helpers import SelectionHelpers
from ui_settings_helpers import SettingsHelpers


class SettingsStateTests(SelectionHelpers, SettingsHelpers, AppWindowTests):
    def test_deselection_dims_settings_without_hiding_or_resizing_them(self):
        panel = self.find("AppWindow::settings-panel")
        initial = self.call("get_element_properties", elementHandle=panel)
        scroll = self.find("SelectionSettings::settings-scroll")
        self.assertAlmostEqual(
            self.call("get_element_properties", elementHandle=scroll)[
                "computedOpacity"
            ],
            0.45,
        )
        self.click(self.rows[0])
        self.assertEqual(
            self.call("get_element_properties", elementHandle=scroll)[
                "computedOpacity"
            ],
            1,
        )
        self.click(self.find("HeaderToolbar::clear-touch"))
        self.assertAlmostEqual(
            self.call("get_element_properties", elementHandle=scroll)[
                "computedOpacity"
            ],
            0.45,
        )
        self.assert_no_segmented_selection()
        shown = self.call("get_element_properties", elementHandle=panel)
        self.assertEqual(shown["size"], initial["size"])
        self.assertEqual(shown["absolutePosition"], initial["absolutePosition"])

    def test_empty_selection_hides_segmented_indicators_without_resetting_options(self):
        self.assert_no_segmented_selection()
        self.click(self.rows[0])
        options = [
            ("codec-bar", "Quality (AV1)"),
            ("size-bar", "25 MB"),
            ("resolution-bar", "1080p"),
        ]
        for bar, label in options:
            self.choose(f"SettingsOptions::{bar}", label)
        for method in ["clear-button", "escape", "control-click"]:
            with self.subTest(method=method):
                if method == "clear-button":
                    self.click(self.find("HeaderToolbar::clear-touch"))
                elif method == "escape":
                    self.call(
                        "dispatch_key_event", windowHandle=self.window, text="\u001b"
                    )
                else:
                    self.click(self.rows[0], control=True)
                self.assert_no_segmented_selection()
                self.click(self.rows[0])
                for bar, label in options:
                    self.assertEqual(
                        self.checked_options(f"SettingsOptions::{bar}"), [label]
                    )

    def test_empty_selection_keeps_settings_visible_and_disabled(self):
        window = self.call("get_element_properties", elementHandle=self.root)
        panel = self.find("AppWindow::settings-panel")
        shown = self.call("get_element_properties", elementHandle=panel)
        self.assertAlmostEqual(
            shown["absolutePosition"]["y"] + shown["size"]["height"],
            window["size"]["height"],
            delta=0.1,
        )
        self.assertEqual(shown.get("computedOpacity", 0), 1)
        self.assertEqual(shown.get("absolutePosition", {}).get("x", 0), 0)
        self.assertEqual(shown["size"]["width"], window["size"]["width"])
        self.assert_no_segmented_selection()
        self.assertFalse(
            self.call(
                "find_elements_by_id",
                windowHandle=self.window,
                elementsId="HeaderToolbar::clear-touch",
            ).get("elementHandles", [])
        )
        for label in ["CODEC", "TARGET SIZE", "RESOLUTION", "AUDIO"]:
            self.assertIn(label, self.labels())
        self.choose("SettingsOptions::codec-bar", "Quality (AV1)")
        self.click(self.rows[0])
        self.assertEqual(
            self.checked_options("SettingsOptions::codec-bar"),
            ["Compatibility (H.264)"],
        )

    def test_selection_enables_custom_fields_and_keeps_the_menu_anchored(self):
        panel = self.find("AppWindow::settings-panel")
        initial = self.call("get_element_properties", elementHandle=panel)
        self.click(self.rows[0])
        self.wait_for_opacity(self.find("AppWindow::settings-menu"), 1)
        shown = self.call("get_element_properties", elementHandle=panel)
        self.assertEqual(shown["absolutePosition"], initial["absolutePosition"])
        self.assertEqual(shown["size"], initial["size"])
        scroll = self.find("SelectionSettings::settings-scroll")
        self.assertEqual(
            self.call("get_element_properties", elementHandle=scroll)[
                "computedOpacity"
            ],
            1,
        )
        self.choose("SettingsOptions::size-bar", "Custom")
        self.choose("SettingsOptions::resolution-bar", "Custom")
        fields = [
            self.find(f"SettingsOptions::{identifier}")
            for identifier in ["size-input", "custom-width", "custom-height"]
        ]
        self.click(self.find("HeaderToolbar::clear-touch"))
        self.assertEqual(self.selected(), [False, False, False])
        self.assertEqual(self.find("AppWindow::settings-panel"), panel)
        self.assert_no_segmented_selection()
        expanded = self.call("get_element_properties", elementHandle=panel)
        self.assertEqual(expanded["size"]["width"], initial["size"]["width"])
        self.assertGreater(expanded["size"]["height"], 0)
        self.assertAlmostEqual(
            expanded["absolutePosition"]["y"] + expanded["size"]["height"],
            initial["absolutePosition"]["y"] + initial["size"]["height"],
        )
        self.click(self.rows[0])
        for field in fields:
            self.assertFalse(
                self.call("get_element_properties", elementHandle=field).get(
                    "accessibleReadOnly", False
                )
            )
        for control in self.menu_controls():
            self.assertTrue(control.get("accessibleEnabled", False), control)
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::size-input"),
            value="16",
        )
        self.assert_encoding(self.rows[0], "H.264", "1920 × 1080", "16 MB")
        self.assert_encoding(self.rows[1], "H.264", "720p", "20 MB")

    def test_long_audio_scrolls_without_resizing_the_menu(self):
        panel = self.find("AppWindow::settings-panel")
        self.click(self.rows[1])
        shown = self.call("get_element_properties", elementHandle=panel)
        content = self.find("SelectionSettings::settings-content")
        before = self.call("get_element_properties", elementHandle=content)
        self.scroll_settings(-10000)
        after = self.call("get_element_properties", elementHandle=content)
        self.assertLess(after["absolutePosition"]["y"], before["absolutePosition"]["y"])
        self.assertEqual(
            self.call("get_element_properties", elementHandle=panel)["size"],
            shown["size"],
        )
