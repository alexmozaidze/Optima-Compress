"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Read and drive the encoding settings and audio rows.
"""

import time


class SettingsHelpers:
    def assert_encoding(self, row, codec, resolution, size, frame_rate="60 FPS"):
        labels = self.labels(row)
        for value in [codec, frame_rate, resolution, size]:
            self.assertIn(value, labels)

    def choose(self, bar, label):
        self.scroll_settings(10000)
        elements = self.call(
            "get_element_tree", elementHandle=self.find(bar), maxElements=100
        )["elements"]
        option = next(
            entry for entry in elements if entry.get("accessibleLabel") == label
        )
        self.click(option["handle"])

    def checked_options(self, bar):
        elements = self.call(
            "get_element_tree", elementHandle=self.find(bar), maxElements=100
        )["elements"]
        return [
            entry["accessibleLabel"]
            for entry in elements
            if entry.get("accessibleRole") == "RadioButton"
            and entry.get("accessibleChecked", False)
        ]

    def assert_no_segmented_selection(self):
        controls = self.menu_controls()
        self.assertTrue(controls)
        for control in controls:
            self.assertFalse(control.get("accessibleEnabled", False), control)
            self.assertFalse(control.get("accessibleChecked", False), control)
        self.assertNotIn("No videos selected", self.labels())
        for bar in ["codec-bar", "frame-rate-bar", "size-bar", "resolution-bar"]:
            self.assertEqual(self.checked_options(f"SettingsOptions::{bar}"), [])

    def value(self, identifier):
        return self.call(
            "get_element_properties", elementHandle=self.find(identifier)
        ).get("accessibleValue", "")

    def codec_highlight(self):
        elements = self.call(
            "get_element_tree",
            elementHandle=self.find("SettingsOptions::codec-bar"),
            maxElements=100,
        )["elements"]
        pill = next(
            entry
            for entry in elements
            if any(
                item.get("id") == "SegmentedBar::selection-pill"
                for item in entry.get("typeNamesAndIds", [])
            )
        )
        selected = next(
            (
                entry
                for entry in elements
                if entry.get("accessibleRole") == "RadioButton"
                and entry.get("accessibleChecked", False)
            ),
            None,
        )
        return pill, selected

    def menu_controls(self):
        elements = self.call(
            "get_element_tree",
            elementHandle=self.find("AppWindow::settings-panel"),
            maxElements=1000,
        )["elements"]
        return [
            entry
            for entry in elements
            if entry.get("accessibleRole") in ["RadioButton", "Checkbox", "TextInput"]
        ]

    def scroll_settings(self, delta):
        self.call(
            "scroll_element",
            elementHandle=self.find("SelectionSettings::settings-scroll"),
            deltaY=delta,
            deltaX=0,
        )

    def audio_tracks(self):
        self.scroll_settings(-10000)
        audio = self.call(
            "get_element_properties",
            elementHandle=self.find("AudioSection::audio-list"),
        )
        viewport = self.call(
            "get_element_properties",
            elementHandle=self.find("SelectionSettings::settings-scroll"),
        )
        if audio["absolutePosition"]["y"] < viewport["absolutePosition"]["y"]:
            self.scroll_settings(
                viewport["absolutePosition"]["y"] - audio["absolutePosition"]["y"]
            )
        return [
            control
            for control in self.menu_controls()
            if control.get("accessibleRole") == "Checkbox"
        ]

    def audio_track(self, label):
        tracks = self.audio_tracks()
        viewport = self.call(
            "get_element_properties",
            elementHandle=self.find("SelectionSettings::settings-scroll"),
        )
        deadline = time.monotonic() + 2
        while True:
            match = next(
                (track for track in tracks if track.get("accessibleLabel") == label),
                None,
            )
            if match is not None:
                return match
            self.assertLess(
                time.monotonic(),
                deadline,
                f"Audio track did not become visible: {label}",
            )
            self.scroll_settings(-viewport["size"]["height"] / 2)
            tracks = [
                control
                for control in self.menu_controls()
                if control.get("accessibleRole") == "Checkbox"
            ]

    def assert_audio_menu_scrolling(self, expected_labels):
        self.scroll_settings(10000)
        codec = self.find("SettingsOptions::codec-bar")
        audio = self.find("AudioSection::audio-list")
        rows = self.find("AudioSection::audio-rows")
        first = [
            control
            for control in self.menu_controls()
            if control.get("accessibleRole") == "Checkbox"
        ]
        self.assertEqual(
            [track["accessibleLabel"] for track in first], expected_labels[: len(first)]
        )
        self.assertEqual(first[0]["accessibleLabel"], expected_labels[0])
        section = self.call("get_element_properties", elementHandle=audio)
        rows_before = self.call("get_element_properties", elementHandle=rows)
        viewport = self.call(
            "get_element_properties",
            elementHandle=self.find("SelectionSettings::settings-scroll"),
        )
        codec_position = self.call("get_element_properties", elementHandle=codec)[
            "absolutePosition"
        ]
        top = max(section["absolutePosition"]["y"], viewport["absolutePosition"]["y"])
        bottom = min(
            section["absolutePosition"]["y"] + section["size"]["height"],
            viewport["absolutePosition"]["y"] + viewport["size"]["height"],
        )
        position = {
            "x": section["absolutePosition"].get("x", 0) + section["size"]["width"] / 2,
            "y": (top + bottom) / 2,
        }
        self.call(
            "dispatch_pointer_scroll",
            windowHandle=self.window,
            position=position,
            deltaY=-10000,
            deltaX=0,
        )
        last = [
            control
            for control in self.menu_controls()
            if control.get("accessibleRole") == "Checkbox"
        ]
        self.assertEqual(
            [track["accessibleLabel"] for track in last], expected_labels[-len(last) :]
        )
        self.assertEqual(last[-1]["accessibleLabel"], expected_labels[-1])
        self.assertNotEqual(
            [
                (track["accessibleLabel"], track["absolutePosition"]["y"])
                for track in first
            ],
            [
                (track["accessibleLabel"], track["absolutePosition"]["y"])
                for track in last
            ],
        )
        self.assertLess(
            self.call("get_element_properties", elementHandle=codec)[
                "absolutePosition"
            ]["y"],
            codec_position["y"],
        )
        section_after = self.call("get_element_properties", elementHandle=audio)
        rows_after = self.call("get_element_properties", elementHandle=rows)
        self.assertEqual(section_after["size"], section["size"])
        self.assertAlmostEqual(
            rows_after["absolutePosition"]["y"]
            - section_after["absolutePosition"]["y"],
            rows_before["absolutePosition"]["y"] - section["absolutePosition"]["y"],
            delta=0.1,
        )

    def wait_for_partial_opacity(self, element):
        deadline = time.monotonic() + 2
        while True:
            opacity = self.call("get_element_properties", elementHandle=element).get(
                "computedOpacity", 0
            )
            if 0 < opacity < 1:
                return opacity
            self.assertLess(
                time.monotonic(),
                deadline,
                f"No intermediate opacity observed: {opacity}",
            )
            time.sleep(0.02)
