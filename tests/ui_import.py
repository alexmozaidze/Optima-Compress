"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Present and dismiss import feedback.
"""

from ui_harness import ROOT
from ui_viewer import ViewerTests


class ImportFeedbackTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/import-feedback.json"
    expected_row_count = 0

    def test_rejections_are_visible_and_dismiss_without_changing_the_list(self):
        feedback = self.find("AppWindow::import-feedback")
        labels = self.labels(feedback)
        self.assertIn(
            "not-a-video.mp4: Not a video.\naudio.wav: No video stream.\n"
            "still.png: Still images are not videos.\n"
            "Cannot copy the output path: denied",
            labels,
        )
        videos = self.find("AppWindow::video-list")
        before = self.call("get_element_properties", elementHandle=videos)
        self.click(self.find("ImportFeedback::dismiss-touch"))
        self.assertNotIn("not-a-video.mp4: Not a video.", "\n".join(self.labels()))
        after = self.call("get_element_properties", elementHandle=videos)
        self.assertLess(after["absolutePosition"]["y"], before["absolutePosition"]["y"])
        self.assertIn(
            "No videos yet", self.labels(self.find("AppWindow::selection-toolbar"))
        )
        self.assertIn("Add videos", self.labels(videos))


class ImportBusyTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/import-busy.json"
    expected_row_count = 0

    def test_discovery_status_does_not_offer_to_dismiss_an_active_import(self):
        labels = self.labels(self.find("AppWindow::import-feedback"))
        self.assertIn("Checking videos…", labels)
        self.assertNotIn("Dismiss import errors", labels)
        self.assertIn(
            "No videos yet", self.labels(self.find("AppWindow::selection-toolbar"))
        )


class ImportFeedbackNarrowTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/import-feedback-narrow.json"
    expected_row_count = 0

    def command(self):
        return [
            "slint-viewer",
            "--auto-reload",
            "--load-data",
            str(self.fixture),
            "tests/fixtures/footer-window.slint",
        ]

    def test_all_rejection_reasons_are_scrollable_without_moving_dismiss(self):
        scroll = self.find("ImportFeedback::feedback-scroll")
        label = self.find("ImportFeedback::feedback-label")
        dismiss = self.find("ImportFeedback::dismiss-touch")
        viewport = self.call("get_element_properties", elementHandle=scroll)
        before = self.call("get_element_properties", elementHandle=label)
        dismiss_before = self.call("get_element_properties", elementHandle=dismiss)
        self.assertGreater(before["size"]["height"], viewport["size"]["height"])
        self.call("scroll_element", elementHandle=scroll, deltaY=-10000, deltaX=0)
        after = self.call("get_element_properties", elementHandle=label)
        self.assertLess(after["absolutePosition"]["y"], before["absolutePosition"]["y"])
        self.assertAlmostEqual(
            after["absolutePosition"]["y"] + after["size"]["height"],
            viewport["absolutePosition"]["y"] + viewport["size"]["height"],
            delta=1,
        )
        dismiss_after = self.call("get_element_properties", elementHandle=dismiss)
        self.assertEqual(
            dismiss_after["absolutePosition"], dismiss_before["absolutePosition"]
        )
        self.click(dismiss)
        self.assertNotIn("No video stream.", "\n".join(self.labels()))
