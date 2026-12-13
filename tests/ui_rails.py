"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Drag and wheel the two scroll rails.
"""

from ui_harness import ROOT
from ui_viewer import RailHelpers, ViewerTests


class AudioRailTests(RailHelpers, ViewerTests):
    fixture = ROOT / "tests/fixtures/audio-overflow.json"

    def test_settings_rail_drags_the_menu_to_the_last_audio_track(self):
        self.click(self.rows[1])
        self.scroll_settings(10000)
        self.assertNotIn("Sound effects", self.audio_labels())
        self.drag_rail_to_end("SelectionSettings::settings-rail")
        self.assertEqual(self.audio_labels()[-1], "Sound effects")
        self.assert_revealed(
            self.audio_track("Sound effects"),
            self.call(
                "get_element_properties",
                elementHandle=self.find("SelectionSettings::settings-scroll"),
            ),
        )

    def test_video_rail_drags_the_list_without_changing_selection(self):
        self.click(self.rows[0])
        selected = self.selected()
        last = self.call("get_element_properties", elementHandle=self.rows[-1])
        viewport = self.call(
            "get_element_properties", elementHandle=self.find("VideoList::list-scroll")
        )
        self.assertGreater(
            last["absolutePosition"]["y"] + last["size"]["height"],
            viewport["absolutePosition"]["y"] + viewport["size"]["height"],
        )
        self.drag_rail_to_end("VideoList::list-rail")
        self.assert_revealed(
            self.call("get_element_properties", elementHandle=self.rows[-1]),
            self.call(
                "get_element_properties",
                elementHandle=self.find("VideoList::list-scroll"),
            ),
        )
        self.assertEqual(self.selected(), selected)

    def test_wheel_over_the_settings_rail_scrolls_the_menu(self):
        self.click(self.rows[1])
        self.scroll_settings(10000)
        rail = self.call(
            "get_element_properties",
            elementHandle=self.find("SelectionSettings::settings-rail"),
        )
        content = self.find("SelectionSettings::settings-content")
        before = self.call("get_element_properties", elementHandle=content)[
            "absolutePosition"
        ]["y"]
        self.call(
            "dispatch_pointer_scroll",
            windowHandle=self.window,
            position={
                "x": rail["absolutePosition"]["x"] + rail["size"]["width"] / 2,
                "y": rail["absolutePosition"]["y"] + rail["size"]["height"] / 2,
            },
            deltaY=-10000,
            deltaX=0,
        )
        self.assertLess(
            self.call("get_element_properties", elementHandle=content)[
                "absolutePosition"
            ]["y"],
            before,
        )
