"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Read the per-video footer of a clip row.
"""

from ui_harness import ROOT
from ui_viewer import ViewerTests


class FooterTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/audio-overflow.json"

    def row_elements(self, row):
        self.reveal_row(row)
        return self.call("get_element_tree", elementHandle=row, maxElements=300)[
            "elements"
        ]

    def badges(self, row):
        return [
            element
            for element in self.row_elements(row)
            if element.get("accessibleLabel", "").startswith("Audio track ")
        ]

    def test_initial_enabled_tracks_do_not_also_say_audio_is_off(self):
        self.assertIn("No audio", self.labels(self.rows[0]))
        self.assertEqual(
            [badge["accessibleLabel"] for badge in self.badges(self.rows[1])],
            [
                "Audio track 1: Game audio",
                "Audio track 2: Microphone",
                "Audio track 8: Voice chat",
            ],
        )
        for row in self.rows[1:]:
            labels = self.labels(row)
            self.assertNotIn("Off", labels)
            self.assertNotIn("No audio", labels)

    def test_audio_badges_share_one_line_when_the_desktop_footer_has_room(self):
        elements = self.row_elements(self.rows[1])
        codec = next(
            element for element in elements if element.get("accessibleLabel") == "H.264"
        )
        badges = self.badges(self.rows[1])
        self.assertEqual(len(badges), 3)
        centers = [
            element["absolutePosition"]["y"] + element["size"]["height"] / 2
            for element in [codec, *badges]
        ]
        self.assertLess(max(centers) - min(centers), 1)

    def test_clicking_an_audio_badge_still_selects_its_video(self):
        self.click(self.badges(self.rows[1])[0]["handle"])
        self.assertEqual(self.selected(), [False, True, False])
        self.click(self.badges(self.rows[2])[0]["handle"], control=True)
        self.assertEqual(self.selected(), [False, True, True])

    def test_audio_badges_follow_edits_without_changing_other_videos(self):
        self.click(self.rows[1])
        self.click(self.audio_track("Music")["handle"])
        self.assertEqual(
            [badge["accessibleLabel"] for badge in self.badges(self.rows[1])],
            [
                "Audio track 1: Game audio",
                "Audio track 2: Microphone",
                "Audio track 4: Music",
                "Audio track 8: Voice chat",
            ],
        )
        self.assertEqual(
            [badge["accessibleLabel"] for badge in self.badges(self.rows[2])],
            ["Audio track 1: Game audio"],
        )
        self.click(self.rows[2])
        self.click(self.audio_track("Game audio")["handle"])
        self.assertEqual(self.badges(self.rows[2]), [])
        self.assertIn("Off", self.labels(self.rows[2]))
        self.click(self.audio_track("Game audio")["handle"])
        self.assertEqual(
            [badge["accessibleLabel"] for badge in self.badges(self.rows[2])],
            ["Audio track 1: Game audio"],
        )
        self.assertNotIn("Off", self.labels(self.rows[2]))

    def test_footer_shows_per_video_custom_frame_rates(self):
        self.click(self.rows[0])
        self.choose("SettingsOptions::frame-rate-bar", "Custom")
        self.call(
            "set_element_value",
            elementHandle=self.find("SettingsOptions::frame-rate-input"),
            value="48",
        )
        self.assert_encoding(self.rows[0], "H.264", "720p", "20 MB", "48 FPS")
        self.assert_encoding(self.rows[1], "H.264", "720p", "20 MB", "60 FPS")
        self.click(self.rows[1], control=True)
        self.choose("SettingsOptions::frame-rate-bar", "30")
        for row in self.rows[:2]:
            self.assert_encoding(row, "H.264", "720p", "20 MB", "30 FPS")
        self.assert_encoding(self.rows[2], "H.264", "720p", "20 MB", "60 FPS")

    def assert_last_audio_track_keeps_row_height(self):
        self.click(self.rows[2])
        tracks = self.audio_tracks()
        self.assertTrue(tracks)
        for track in tracks[:-1]:
            if track.get("accessibleChecked", False):
                self.click(track["handle"])
        self.assertEqual(len(self.badges(self.rows[2])), 1)
        before = self.call("get_element_properties", elementHandle=self.rows[2])["size"]
        self.click(tracks[-1]["handle"])
        off_size = self.call("get_element_properties", elementHandle=self.rows[2])[
            "size"
        ]
        self.assertIn("Off", self.labels(self.rows[2]))
        self.assertEqual(self.badges(self.rows[2]), [])
        self.assertEqual(off_size, before)
        self.click(tracks[-1]["handle"])
        on_size = self.call("get_element_properties", elementHandle=self.rows[2])[
            "size"
        ]
        self.assertEqual(len(self.badges(self.rows[2])), 1)
        self.assertEqual(on_size, before)

    test_last_audio_track_toggle_does_not_resize_the_video_row = (
        assert_last_audio_track_keeps_row_height
    )
