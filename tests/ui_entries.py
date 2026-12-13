"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Add videos from the trailing entry and the empty list.
"""

import shlex
import tempfile
import time
from pathlib import Path

from ui_harness import ROOT
from ui_viewer import ViewerTests


class EmptyVideoListTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/empty-video-list.json"
    expected_row_count = 0

    def setUp(self):
        super().setUp()
        deadline = time.monotonic() + self.startup_timeout
        while self.call("get_element_properties", elementHandle=self.root)["size"] != {
            "width": 1141,
            "height": 762,
        }:
            self.assertLess(
                time.monotonic(),
                deadline,
                "Viewer did not reach the fixture window size",
            )
            time.sleep(0.02)

    def test_empty_list_offers_an_add_entry_without_covering_settings(self):
        videos = self.call(
            "get_element_properties", elementHandle=self.find("AppWindow::video-list")
        )
        entry = self.find("VideoList::add-videos-entry")
        shown = self.call("get_element_properties", elementHandle=entry)
        self.assertIn("Add videos", self.labels(entry))
        self.assertAlmostEqual(
            self.horizontal_center(shown), self.horizontal_center(videos), delta=1
        )
        self.assertGreaterEqual(
            shown["absolutePosition"]["y"], videos["absolutePosition"]["y"]
        )
        self.assertLessEqual(
            shown["absolutePosition"]["y"] + shown["size"]["height"],
            videos["absolutePosition"]["y"] + videos["size"]["height"],
        )
        panel_labels = self.labels(self.find("AppWindow::settings-panel"))
        self.assertNotIn("No videos selected", panel_labels)
        for label in ["CODEC", "TARGET SIZE", "RESOLUTION", "AUDIO"]:
            self.assertIn(label, panel_labels)
        controls = self.menu_controls()
        self.assertTrue(controls)
        self.assertTrue(
            all(not control.get("accessibleEnabled", False) for control in controls)
        )


class AddVideoEntryWindow(ViewerTests):
    fixture = ROOT / "tests/fixtures/audio-overflow.json"

    def setUp(self):
        directory = tempfile.TemporaryDirectory(
            prefix="add-video-entry-", dir=Path.home() / "tmp/agents"
        )
        self.addCleanup(directory.cleanup)
        self.requests = Path(directory.name) / "chooser-requests"
        super().setUp()

    def command(self):
        return [
            "slint-viewer",
            "--style",
            "cosmic-dark",
            "--auto-reload",
            "--load-data",
            str(self.fixture),
            "--on",
            "add-videos-requested",
            f"sh -c {shlex.quote(f'echo requested >> {shlex.quote(str(self.requests))}')}",
            "ui/app-window.slint",
        ]

    def assert_entry_opens_chooser(self):
        self.call(
            "scroll_element",
            elementHandle=self.find("VideoList::list-scroll"),
            deltaY=-10000,
            deltaX=0,
        )
        entry = self.find("AddVideosEntry::add-videos-touch")
        properties = self.call(
            "get_element_properties",
            elementHandle=self.find("VideoList::add-videos-entry"),
        )
        self.assertEqual(properties["accessibleRole"], "Button")
        self.assertTrue(properties.get("accessibleEnabled", True))
        before = (
            self.requests.read_text().splitlines() if self.requests.exists() else []
        )
        self.click(entry)
        deadline = time.monotonic() + 2
        while (
            not self.requests.exists()
            or len(self.requests.read_text().splitlines()) != len(before) + 1
        ):
            self.assertLess(
                time.monotonic(), deadline, "The entry did not request the file chooser"
            )
            time.sleep(0.02)


class AddVideoEntryTests(AddVideoEntryWindow):
    def test_trailing_entry_is_video_sized_and_requests_chooser_without_selecting(self):
        self.click(self.rows[0])
        selected = self.selected()
        row = self.call("get_element_properties", elementHandle=self.rows[0])
        self.assert_entry_opens_chooser()
        entry = self.call(
            "get_element_properties",
            elementHandle=self.find("VideoList::add-videos-entry"),
        )
        self.assertAlmostEqual(entry["size"]["width"], row["size"]["width"], delta=1)
        self.assertGreaterEqual(entry["size"]["height"], row["size"]["height"] * 0.8)
        self.assertLessEqual(entry["size"]["height"], row["size"]["height"] * 1.2)
        self.assertEqual(self.selected(), selected)
        self.assert_entry_opens_chooser()

    def test_entry_remains_clickable_after_deleting_every_video(self):
        self.press_control_a()
        self.press_selection_action("Delete selected videos")
        self.assertIn(
            "No videos yet", self.labels(self.find("AppWindow::selection-toolbar"))
        )
        self.assert_entry_opens_chooser()


class EmptyAddVideoEntryTests(AddVideoEntryWindow):
    fixture = ROOT / "tests/fixtures/empty-video-list.json"
    expected_row_count = 0

    def test_empty_entry_requests_chooser_and_keeps_settings_disabled(self):
        self.assert_entry_opens_chooser()
        entry = self.call(
            "get_element_properties",
            elementHandle=self.find("VideoList::add-videos-entry"),
        )
        videos = self.call(
            "get_element_properties", elementHandle=self.find("AppWindow::video-list")
        )
        panel = self.call(
            "get_element_properties",
            elementHandle=self.find("AppWindow::settings-panel"),
        )
        self.assertGreaterEqual(
            entry["absolutePosition"]["y"], videos["absolutePosition"]["y"]
        )
        self.assertLessEqual(
            entry["absolutePosition"]["y"] + entry["size"]["height"],
            panel["absolutePosition"]["y"],
        )
        self.assertTrue(
            all(
                not control.get("accessibleEnabled", False)
                for control in self.menu_controls()
            )
        )
