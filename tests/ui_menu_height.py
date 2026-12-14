"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Cap the settings menu at five audio rows.
"""

import time

from ui_footer_responsive import FooterResponsiveTests


class MenuHeightTests(FooterResponsiveTests):
    def wait_for_reveal(self, reveal_id, fields_id):
        reveal = self.find(f"SettingsOptions::{reveal_id}")
        fields = self.call(
            "get_element_properties",
            elementHandle=self.find(f"SettingsOptions::{fields_id}"),
        )
        expected_height = fields["size"]["height"]
        self.assertGreater(expected_height, 0)
        deadline = time.monotonic() + 2
        while True:
            height = self.call("get_element_properties", elementHandle=reveal)[
                "size"
            ].get("height", 0)
            if abs(height - expected_height) < 0.1:
                return
            self.assertLess(
                time.monotonic(),
                deadline,
                f"{reveal_id} did not fully open: {height} / {expected_height}",
            )
            time.sleep(0.02)

    def expand_menu(self):
        window = self.call("get_element_properties", elementHandle=self.root)
        videos = self.call(
            "get_element_properties", elementHandle=self.find("AppWindow::video-list")
        )
        window_limit = (
            window["size"]["height"] - videos["absolutePosition"]["y"]
        ) * 0.8
        self.call(
            "drag_element",
            elementHandle=self.find("AppWindow::settings-resize"),
            target={
                "x": window["size"]["width"] / 2,
                "y": window["size"]["height"] - window_limit,
            },
        )
        return self.call(
            "get_element_properties",
            elementHandle=self.find("AppWindow::settings-panel"),
        )

    def test_resize_maximum_stops_at_five_audio_rows(self):
        heights = []
        for index in [2, 1]:
            self.click(self.rows[index])
            heights.append(self.expand_menu()["size"]["height"])
        self.assertAlmostEqual(heights[1], heights[0], delta=1)
        content = self.call(
            "get_element_properties",
            elementHandle=self.find("SelectionSettings::settings-content"),
        )
        self.assertGreater(content["size"]["height"], heights[1])

    def test_resize_maximum_includes_revealed_custom_fields(self):
        self.click(self.rows[2])
        initial = self.expand_menu()
        for bar, reveal, fields in [
            ("frame-rate-bar", "frame-rate-reveal", "frame-rate-fields"),
            ("size-bar", "size-reveal", "size-fields"),
            ("resolution-bar", "resolution-reveal", "resolution-fields"),
        ]:
            self.choose(f"SettingsOptions::{bar}", "Custom")
            self.wait_for_reveal(reveal, fields)
        expanded = self.expand_menu()
        self.assertGreater(expanded["size"]["height"], initial["size"]["height"])


class MenuHeightWindowLimitTests(MenuHeightTests):
    fixture_overrides = {"viewport-height": 762}
