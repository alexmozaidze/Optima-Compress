"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Degrade audio rows whose names differ across videos.
"""

import time

from ui_harness import ROOT
from ui_viewer import ViewerTests


class AudioNameMismatchTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/audio-name-mismatch.json"

    def test_differing_names_degrade_to_a_positional_row(self):
        self.click(self.rows[0])
        self.click(self.rows[1], control=True)
        tracks = self.audio_tracks()
        self.assertEqual(
            [track["accessibleLabel"] for track in tracks],
            [
                "Different audio, track 1",
                "Microphone",
                "Party chat",
                "Different audio, track 4",
            ],
        )
        self.assertEqual(tracks[0]["accessibleDescription"], "2 different names")
        self.assertEqual(tracks[1].get("accessibleDescription", ""), "")
        self.assertEqual(
            tracks[3]["accessibleDescription"], "2 different names; mixed values"
        )
        self.assertIn("2 names", self.labels())
        self.assertTrue(
            any(
                label.startswith("Track names differ between videos")
                for label in self.labels()
            )
        )

    def test_more_than_two_names_drop_the_count(self):
        self.click(self.rows[0])
        self.click(self.rows[1], control=True)
        self.click(self.rows[2], control=True)
        tracks = self.audio_tracks()
        self.assertEqual(tracks[0]["accessibleDescription"], "Different names")
        self.assertEqual(
            tracks[3]["accessibleDescription"], "Different names; mixed values"
        )
        self.assertIn("Names differ", self.labels())
        self.assertNotIn("2 names", self.labels())

    def test_differing_names_still_apply_by_position(self):
        self.click(self.rows[0])
        self.click(self.rows[1], control=True)
        tracks = self.audio_tracks()
        self.click(tracks[0]["handle"])
        self.click(self.rows[0])
        self.assertFalse(self.audio_track("Game audio").get("accessibleChecked", False))
        self.click(self.rows[1])
        self.assertFalse(
            self.audio_track("Desktop audio").get("accessibleChecked", False)
        )


class AudioNameOverflowTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/audio-name-overflow.json"
    expected_row_count = 2

    def track_positions(self):
        return [
            round(track["absolutePosition"]["y"], 1)
            for track in self.menu_controls()
            if track.get("accessibleRole") == "Checkbox"
        ]

    def panel_top(self):
        return self.call(
            "get_element_properties",
            elementHandle=self.find("AppWindow::settings-panel"),
        )["absolutePosition"]["y"]

    def content_height(self):
        return self.call(
            "get_element_properties",
            elementHandle=self.find("SelectionSettings::settings-content"),
        )["size"]["height"]

    def wait_for_content_height(self, predicate):
        deadline = time.monotonic() + 2
        while True:
            height = self.content_height()
            if predicate(height):
                return height
            self.assertLess(
                time.monotonic(), deadline, f"Content height stayed {height}"
            )
            time.sleep(0.02)

    def test_warning_appearing_keeps_the_audio_rows_in_place(self):
        self.click(self.rows[0])
        self.call(
            "scroll_element",
            elementHandle=self.find("SelectionSettings::settings-scroll"),
            deltaY=-10000,
            deltaX=0,
        )
        self.assertLess(
            self.call(
                "get_element_properties",
                elementHandle=self.find("SelectionSettings::settings-content"),
            )["absolutePosition"]["y"],
            self.call(
                "get_element_properties",
                elementHandle=self.find("SelectionSettings::settings-scroll"),
            )["absolutePosition"]["y"],
        )
        before = self.track_positions()
        panel = self.panel_top()
        shorter = self.content_height()
        self.click(self.rows[1], control=True)
        taller = self.wait_for_content_height(lambda height: height > shorter)
        labels = [
            track["accessibleLabel"]
            for track in self.menu_controls()
            if track.get("accessibleRole") == "Checkbox"
        ]
        self.assertIn("Different audio, track 1", labels)
        self.assertEqual(self.track_positions(), before)
        self.assertAlmostEqual(self.panel_top(), panel, delta=0.5)
        self.click(self.rows[1], control=True)
        self.wait_for_content_height(lambda height: height < taller)
        self.assertNotIn(
            "Different audio, track 1",
            [
                track["accessibleLabel"]
                for track in self.menu_controls()
                if track.get("accessibleRole") == "Checkbox"
            ],
        )
        self.assertEqual(self.track_positions(), before)

    def test_toggling_a_track_leaves_the_menu_where_it_is(self):
        self.click(self.rows[0])
        self.click(self.rows[1], control=True)
        self.wait_for_content_height(lambda height: height > 0)
        self.call(
            "scroll_element",
            elementHandle=self.find("SelectionSettings::settings-scroll"),
            deltaY=-45,
            deltaX=0,
        )
        content = self.find("SelectionSettings::settings-content")
        before = self.call("get_element_properties", elementHandle=content)
        track = next(
            control
            for control in self.menu_controls()
            if control.get("accessibleRole") == "Checkbox"
            and control["accessibleLabel"] == "Microphone"
        )
        self.call(
            "invoke_accessibility_action",
            elementHandle=track["handle"],
            action="Default_",
        )
        deadline = time.monotonic() + 2
        while self.call("get_element_properties", elementHandle=track["handle"]).get(
            "accessibleChecked", False
        ):
            self.assertLess(time.monotonic(), deadline, "The track did not toggle")
            time.sleep(0.02)
        after = self.call("get_element_properties", elementHandle=content)
        self.assertEqual(
            after["absolutePosition"]["y"], before["absolutePosition"]["y"]
        )
        self.assertEqual(after["size"]["height"], before["size"]["height"])
