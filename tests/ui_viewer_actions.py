"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Depress the toolbar buttons inside the standalone viewer.
"""

import shlex
import tempfile
import time
from pathlib import Path

from ui_harness import ROOT
from ui_viewer import ViewerTests


class SelectionActionViewerTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/selection-actions.json"

    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="selection-actions-")
        self.addCleanup(directory.cleanup)
        self.copy_request = Path(directory.name) / "copy-request"
        super().setUp()

    def command(self):
        copy_command = f'printf %s "$1" > {shlex.quote(str(self.copy_request))}'
        handler = f"sh -c {shlex.quote(copy_command)}"
        return [
            "slint-viewer",
            "--style",
            "cosmic-dark",
            "--auto-reload",
            "--load-data",
            str(self.fixture),
            "--on",
            "copy-requested",
            handler,
            "ui/app-window.slint",
        ]

    def test_copy_action_copies_every_selected_output_path(self):
        self.press_control_a()
        self.press_selection_action("Copy selected videos")
        deadline = time.monotonic() + 2
        while not self.copy_request.exists():
            self.assertLess(
                time.monotonic(),
                deadline,
                "Copy action did not invoke the viewer callback",
            )
            time.sleep(0.02)
        self.assertEqual(
            self.copy_request.read_text(),
            "/tmp/first.mp4\n/tmp/second.mp4\n/tmp/third.mp4",
        )


class SelectionHostCallbackViewerTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/audio-overflow.json"

    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="selection-host-callbacks-")
        self.addCleanup(directory.cleanup)
        self.requests = Path(directory.name)
        super().setUp()

    def command(self):
        handlers = []
        for name in ["compress-requested", "cancel-requested", "delete-requested"]:
            destination = self.requests / name
            handler = f"sh -c {shlex.quote(f'printf requested > {shlex.quote(str(destination))}')}"
            handlers.extend(["--on", name, handler])
        return [
            "slint-viewer",
            "--style",
            "cosmic-dark",
            "--auto-reload",
            "--load-data",
            str(self.fixture),
            *handlers,
            "ui/app-window.slint",
        ]

    def assert_requested(self, name):
        request = self.requests / name
        deadline = time.monotonic() + 2
        while not request.exists():
            self.assertLess(
                time.monotonic(), deadline, f"{name} did not invoke the viewer callback"
            )
            time.sleep(0.02)
        self.assertEqual(request.read_text(), "requested")

    def test_compress_callback_preserves_the_viewer_state_transition(self):
        self.click(self.rows[0])
        self.press_selection_action("Compress selected videos")
        self.assert_requested("compress-requested")
        self.assertIn("Compressing · 0%", self.labels(self.rows[0]))
        self.assertEqual(self.selected(), [True, False, False])

    def test_cancel_callback_preserves_the_viewer_state_transition(self):
        self.click(self.rows[0])
        self.press_selection_action("Compress selected videos")
        self.press_selection_action("Cancel selected videos")
        self.assert_requested("cancel-requested")
        self.assertIn("Waiting for compression", self.labels(self.rows[0]))
        self.assertEqual(self.selected(), [True, False, False])

    def test_delete_callback_runs_before_the_viewer_removes_the_row(self):
        self.click(self.rows[0])
        self.press_selection_action("Delete selected videos")
        self.assert_requested("delete-requested")
        self.assertEqual(
            self.visible_file_names(), ["Many_Tracks.mp4", "Single_Track.mp4"]
        )
