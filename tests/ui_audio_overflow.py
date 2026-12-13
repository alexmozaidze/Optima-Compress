"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Hold a long audio list inside the fixed-height menu.
"""

from ui_harness import AUDIO_ROW_HEIGHT, ROOT
from ui_viewer import ViewerTests


class AudioOverflowTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/audio-overflow.json"

    def test_audio_area_holds_every_track_inside_a_fixed_five_row_menu(self):
        heights = []
        for index, count in [(0, 0), (2, 1), (1, 9)]:
            with self.subTest(track_count=count):
                self.click(self.rows[index])
                self.scroll_settings(-10000)
                audio = self.call(
                    "get_element_properties",
                    elementHandle=self.find("AudioSection::audio-list"),
                )
                expected_rows = max(5, count)
                self.assertAlmostEqual(
                    audio["size"]["height"],
                    expected_rows * AUDIO_ROW_HEIGHT + expected_rows - 1,
                    delta=0.1,
                )
                heights.append(
                    self.call(
                        "get_element_properties",
                        elementHandle=self.find("AppWindow::settings-panel"),
                    )["size"]["height"]
                )
        self.assertAlmostEqual(max(heights), min(heights), delta=1)

    def test_menu_setup_scroll_reaches_both_ends_and_clamps(self):
        self.click(self.rows[1])
        viewport = self.call(
            "get_element_properties",
            elementHandle=self.find("SelectionSettings::settings-scroll"),
        )
        content = self.find("SelectionSettings::settings-content")
        menu = self.call("get_element_properties", elementHandle=content)
        self.assertGreater(
            menu["size"]["height"],
            viewport["size"]["height"],
            "The fixture must make the menu taller than its viewport",
        )
        self.scroll_settings(10000)
        top_aligned = self.call("get_element_properties", elementHandle=content)[
            "absolutePosition"
        ]["y"]
        self.assertAlmostEqual(
            top_aligned, viewport["absolutePosition"]["y"], delta=0.5
        )
        self.scroll_settings(-10000)
        bottom_aligned = self.call("get_element_properties", elementHandle=content)[
            "absolutePosition"
        ]["y"]
        self.assertLess(bottom_aligned, top_aligned)
        self.assertAlmostEqual(
            bottom_aligned,
            viewport["absolutePosition"]["y"]
            + viewport["size"]["height"]
            - menu["size"]["height"],
            delta=1,
        )
        self.scroll_settings(10000)
        restored = self.call("get_element_properties", elementHandle=content)[
            "absolutePosition"
        ]["y"]
        self.assertAlmostEqual(restored, top_aligned, delta=0.5)
        self.scroll_settings(10000)
        self.assertAlmostEqual(
            self.call("get_element_properties", elementHandle=content)[
                "absolutePosition"
            ]["y"],
            restored,
            delta=0.5,
        )

    def test_wheel_over_audio_scrolls_the_menu_not_the_tracks_within_the_section(self):
        self.click(self.rows[1])
        self.scroll_settings(10000)
        audio_handle = self.find("AudioSection::audio-list")
        rows_handle = self.find("AudioSection::audio-rows")
        content_handle = self.find("SelectionSettings::settings-content")
        audio = self.call("get_element_properties", elementHandle=audio_handle)
        rows = self.call("get_element_properties", elementHandle=rows_handle)
        content = self.call("get_element_properties", elementHandle=content_handle)
        viewport = self.call(
            "get_element_properties",
            elementHandle=self.find("SelectionSettings::settings-scroll"),
        )
        top = max(audio["absolutePosition"]["y"], viewport["absolutePosition"]["y"])
        bottom = min(
            audio["absolutePosition"]["y"] + audio["size"]["height"],
            viewport["absolutePosition"]["y"] + viewport["size"]["height"],
        )
        self.assertGreater(bottom, top)
        self.call(
            "dispatch_pointer_scroll",
            windowHandle=self.window,
            position={
                "x": audio["absolutePosition"]["x"] + audio["size"]["width"] / 2,
                "y": (top + bottom) / 2,
            },
            deltaY=-10000,
            deltaX=0,
        )
        audio_after = self.call("get_element_properties", elementHandle=audio_handle)
        rows_after = self.call("get_element_properties", elementHandle=rows_handle)
        content_after = self.call(
            "get_element_properties", elementHandle=content_handle
        )
        self.assertLess(
            content_after["absolutePosition"]["y"], content["absolutePosition"]["y"]
        )
        self.assertLess(
            audio_after["absolutePosition"]["y"], audio["absolutePosition"]["y"]
        )
        self.assertAlmostEqual(
            rows_after["absolutePosition"]["y"] - audio_after["absolutePosition"]["y"],
            rows["absolutePosition"]["y"] - audio["absolutePosition"]["y"],
            delta=0.1,
        )
        tracks = [
            element
            for element in self.menu_controls()
            if element.get("accessibleRole") == "Checkbox"
        ]
        self.assertEqual(tracks[-1]["accessibleLabel"], "Sound effects")

    def test_toggling_partly_visible_tracks_preserves_menu_scroll_position(self):
        self.click(self.rows[1])
        window = self.call("get_element_properties", elementHandle=self.root)
        self.call(
            "drag_element",
            elementHandle=self.find("AppWindow::settings-resize"),
            target={
                "x": window["size"]["width"] / 2,
                "y": window["size"]["height"] - 5 * AUDIO_ROW_HEIGHT,
            },
        )
        scroll = self.find("SelectionSettings::settings-scroll")
        for offset in [0, AUDIO_ROW_HEIGHT / 3]:
            with self.subTest(scroll_offset=offset):
                self.audio_tracks()
                self.scroll_settings(-offset)
                viewport = self.call("get_element_properties", elementHandle=scroll)
                top = viewport["absolutePosition"]["y"]
                bottom = top + viewport["size"]["height"]
                tracks = [
                    element
                    for element in self.menu_controls()
                    if element.get("accessibleRole") == "Checkbox"
                ]
                clipped = [
                    track
                    for track in tracks
                    if top
                    < track["absolutePosition"]["y"] + track["size"]["height"] / 2
                    < bottom
                    and (
                        track["absolutePosition"]["y"] < top
                        or track["absolutePosition"]["y"] + track["size"]["height"]
                        > bottom
                    )
                ]
                self.assertTrue(
                    clipped,
                    "The fixture must expose a clickable, partly clipped audio row",
                )
                track = clipped[0]
                rows = self.find("AudioSection::audio-rows")
                settings = self.find("SelectionSettings::settings-content")
                rows_before = self.call("get_element_properties", elementHandle=rows)[
                    "absolutePosition"
                ]["y"]
                settings_before = self.call(
                    "get_element_properties", elementHandle=settings
                )["absolutePosition"]["y"]
                self.click(track["handle"])
                changed = self.call(
                    "get_element_properties", elementHandle=track["handle"]
                )
                self.assertNotEqual(
                    changed.get("accessibleChecked", False),
                    track.get("accessibleChecked", False),
                )
                self.assertAlmostEqual(
                    self.call("get_element_properties", elementHandle=rows)[
                        "absolutePosition"
                    ]["y"],
                    rows_before,
                    delta=0.1,
                )
                self.assertAlmostEqual(
                    self.call("get_element_properties", elementHandle=settings)[
                        "absolutePosition"
                    ]["y"],
                    settings_before,
                    delta=0.1,
                )

    def test_menu_scrolls_and_edits_audio_beyond_five_tracks(self):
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
        self.assertFalse(commentary.get("accessibleChecked", False))
        self.click(commentary["handle"])
        self.assertTrue(self.audio_track("Commentary")["accessibleChecked"])
        self.click(self.rows[2])
        self.assertEqual(
            [track["accessibleLabel"] for track in self.audio_tracks()], ["Game audio"]
        )
