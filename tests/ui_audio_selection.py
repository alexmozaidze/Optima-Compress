"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Follow the audio rows of the selected videos.
"""

from ui_harness import AUDIO_ROW_HEIGHT, AppWindowTests
from ui_selection_helpers import SelectionHelpers
from ui_settings_helpers import SettingsHelpers


class AudioSelectionTests(SelectionHelpers, SettingsHelpers, AppWindowTests):
    def test_initial_audio_viewport_matches_the_selected_video(self):
        for index, labels in [
            (0, []),
            (
                1,
                [
                    "Game audio",
                    "Microphone",
                    "Party chat",
                    "Music",
                    "Commentary",
                    "System audio",
                    "Alerts",
                    "Voice chat",
                    "Sound effects",
                ],
            ),
            (2, ["Desktop audio", "Microphone"]),
        ]:
            with self.subTest(video=index):
                self.click(self.rows[index])
                visible = [track["accessibleLabel"] for track in self.audio_tracks()]
                self.assertEqual(visible, labels[: len(visible)])
                self.assertEqual(bool(visible), bool(labels))
                self.assertIn("AUDIO", self.labels())

    def test_audio_list_remains_visible_for_a_selected_video_without_tracks(self):
        self.click(self.rows[0])
        self.assertIn("AUDIO", self.labels())
        audio = self.find("AudioSection::audio-list")
        empty = self.call("get_element_properties", elementHandle=audio)
        self.assertGreater(empty["size"]["height"], 0)
        self.assertEqual(self.audio_tracks(), [])
        self.click(self.rows[0])
        self.assertIn("AUDIO", self.labels())
        self.assertEqual(self.audio_tracks(), [])
        self.assertEqual(
            self.call("get_element_properties", elementHandle=audio)["size"],
            empty["size"],
        )
        self.click(self.rows[1])
        self.assertTrue(self.audio_tracks())
        self.assertGreater(
            self.call("get_element_properties", elementHandle=audio)["size"]["height"],
            empty["size"]["height"],
        )
        self.click(self.find("HeaderToolbar::clear-touch"))
        self.assertIn("AUDIO", self.labels())
        self.assert_no_segmented_selection()

    def test_audio_scrolls_with_the_menu(self):
        self.click(self.rows[1])
        self.assert_audio_menu_scrolling(
            [
                "Game audio",
                "Microphone",
                "Party chat",
                "Music",
                "Commentary",
                "System audio",
                "Alerts",
                "Voice chat",
                "Sound effects",
            ]
        )
        commentary = self.audio_track("Commentary")
        self.click(commentary["handle"])
        self.assertTrue(self.audio_track("Commentary")["accessibleChecked"])

    def test_custom_fields_do_not_reduce_the_five_row_audio_minimum(self):
        self.click(self.rows[0])
        audio = self.find("AudioSection::audio-list")
        for bar in ["frame-rate-bar", "size-bar", "resolution-bar"]:
            self.choose(f"SettingsOptions::{bar}", "Custom")
            size = self.call("get_element_properties", elementHandle=audio)["size"]
            self.assertAlmostEqual(size["height"], 5 * AUDIO_ROW_HEIGHT + 4, delta=0.1)

    def test_menu_scroll_reaches_the_last_audio_track_with_bottom_padding(self):
        self.click(self.rows[1])
        self.scroll_settings(-10000)
        audio = self.call(
            "get_element_properties",
            elementHandle=self.find("AudioSection::audio-list"),
        )
        settings = self.call(
            "get_element_properties",
            elementHandle=self.find("SelectionSettings::settings-scroll"),
        )
        bottom = settings["absolutePosition"]["y"] + settings["size"]["height"]
        self.assertAlmostEqual(
            bottom - audio["absolutePosition"]["y"] - audio["size"]["height"],
            32,
            delta=0.5,
        )
        tracks = [
            control
            for control in self.menu_controls()
            if control.get("accessibleRole") == "Checkbox"
        ]
        self.assertTrue(tracks)
        self.assertEqual(tracks[-1]["accessibleLabel"], "Sound effects")
        for track in tracks:
            self.assertAlmostEqual(track["size"]["height"], AUDIO_ROW_HEIGHT, delta=0.1)

    def test_mixed_audio_only_compares_videos_that_have_the_track(self):
        self.click(self.rows[2])
        self.click(self.audio_track("Microphone")["handle"])
        self.click(self.rows[0], control=True)
        track = self.audio_track("Microphone")
        self.assertFalse(track.get("accessibleChecked", False))
        self.assertNotEqual(track.get("accessibleDescription"), "Mixed values")
        self.click(self.rows[1], control=True)
        track = self.audio_track("Microphone")
        self.assertFalse(track.get("accessibleChecked", False))
        self.assertEqual(track.get("accessibleDescription"), "Mixed values")
        self.click(track["handle"])
        self.assertTrue(self.audio_track("Microphone")["accessibleChecked"])
        for index in [1, 2]:
            self.click(self.rows[index])
            self.assertTrue(self.audio_track("Microphone")["accessibleChecked"])

    def test_audio_row_size_and_spacing_stay_consistent(self):
        measurements = []
        for row in self.rows[1:]:
            self.click(row)
            self.scroll_settings(10000)
            resolution = self.call(
                "get_element_properties",
                elementHandle=self.find("SettingsOptions::resolution-bar"),
            )
            scroll = self.call(
                "get_element_properties",
                elementHandle=self.find("SelectionSettings::settings-scroll"),
            )
            self.scroll_settings(
                scroll["absolutePosition"]["y"] - resolution["absolutePosition"]["y"]
            )
            resolution = self.call(
                "get_element_properties",
                elementHandle=self.find("SettingsOptions::resolution-bar"),
            )
            track = next(
                control
                for control in self.menu_controls()
                if control.get("accessibleRole") == "Checkbox"
            )
            gap = (
                track["absolutePosition"]["y"]
                - resolution["absolutePosition"]["y"]
                - resolution["size"]["height"]
            )
            measurements.append((track["size"]["height"], gap))
        self.assertEqual(measurements[0][0], measurements[1][0])
        self.assertAlmostEqual(measurements[0][1], measurements[1][1], delta=0.01)

    def test_audio_edits_preserve_availability_and_other_track_choices(self):
        self.click(self.rows[1])
        self.click(self.audio_track("Party chat")["handle"])
        self.click(self.rows[0], control=True)
        self.click(self.rows[2], control=True)
        self.assertGreaterEqual(len(self.audio_tracks()), 4)
        self.assertTrue(self.audio_track("Party chat")["accessibleChecked"])
        self.assertNotEqual(
            self.audio_track("Party chat").get("accessibleDescription"), "Mixed values"
        )
        self.click(self.audio_track("Music")["handle"])
        self.choose("SettingsOptions::codec-bar", "Quality (AV1)")
        self.click(self.rows[0])
        self.assertEqual(self.audio_tracks(), [])
        self.click(self.rows[2])
        self.assertEqual(
            [track["accessibleLabel"] for track in self.audio_tracks()],
            ["Desktop audio", "Microphone"],
        )
        self.click(self.rows[1])
        self.assertTrue(self.audio_track("Music")["accessibleChecked"])
        self.assertTrue(self.audio_track("Party chat")["accessibleChecked"])
