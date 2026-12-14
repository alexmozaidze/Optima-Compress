"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Drive the header toolbar and the picker probe.
"""

import sys
import unittest
from pathlib import Path
from unittest import mock

from ui_harness import AppWindowTests
from ui_selection_helpers import SelectionHelpers
from ui_settings_helpers import SettingsHelpers


class ToolbarTests(SelectionHelpers, SettingsHelpers, AppWindowTests):
    def environment(self, port):
        environment = super().environment(port)
        if self._testMethodName in {
            "test_row_selection_highlight_fades_in_and_out",
            "test_highlight_still_slides_between_selected_options",
        }:
            environment["SLINT_SLOW_ANIMATIONS"] = "4"
        return environment

    def test_picker_spawn_failure_reports_feedback_and_allows_retry(self):
        import resource

        status = dict(
            line.split(":", 1)
            for line in Path(f"/proc/{self.process.pid}/status")
            .read_text()
            .splitlines()
        )
        effective_uid = int(status["Uid"].split()[1])
        effective_capabilities = int(status["CapEff"], 16)
        cap_sys_admin = 1 << 21
        cap_sys_resource = 1 << 24
        is_privileged = effective_uid == 0 or effective_capabilities & (
            cap_sys_admin | cap_sys_resource
        )
        if is_privileged:
            self.skipTest(
                "RLIMIT_NPROC cannot safely prevent a privileged process from opening a "
                "real chooser"
            )

        limit = resource.prlimit(self.process.pid, resource.RLIMIT_NPROC)
        core_limit = resource.prlimit(self.process.pid, resource.RLIMIT_CORE)
        resource.prlimit(self.process.pid, resource.RLIMIT_CORE, (0, core_limit[1]))
        resource.prlimit(self.process.pid, resource.RLIMIT_NPROC, (1, limit[1]))
        try:
            for _ in range(2):
                self.call(
                    "invoke_accessibility_action",
                    elementHandle=self.find("HeaderToolbar::add-touch"),
                    action="Default_",
                )
                self.assertTrue(
                    any("Cannot open file chooser" in label for label in self.labels())
                )
                self.click(self.find("ImportFeedback::dismiss-touch"))
                self.assertFalse(
                    any("Cannot open file chooser" in label for label in self.labels())
                )
        finally:
            if self.process.poll() is None:
                resource.prlimit(self.process.pid, resource.RLIMIT_NPROC, limit)

    def test_clear_is_accessible_and_its_default_action_clears(self):
        self.click(self.rows[0])
        clear = self.find("HeaderToolbar::clear-touch")
        properties = self.call("get_element_properties", elementHandle=clear)
        self.assertEqual(properties.get("accessibleRole"), "Button")
        self.assertEqual(properties.get("accessibleLabel"), "Clear selection")
        self.call("invoke_accessibility_action", elementHandle=clear, action="Default_")
        self.assertEqual(self.selected(), [False, False, False])

    def test_unselected_toolbar_offers_selection_shortcuts(self):
        toolbar = self.find("AppWindow::selection-toolbar")
        elements = self.call(
            "get_element_tree", elementHandle=toolbar, maxElements=100
        )["elements"]
        buttons = [
            entry for entry in elements if entry.get("accessibleRole") == "Button"
        ]
        self.assertEqual(
            [button["accessibleLabel"] for button in buttons],
            ["Select all videos", "Add videos"],
        )
        self.assertEqual(self.selection_action_labels(), [])

    def test_selection_actions_match_selected_video_states(self):
        self.assertEqual(self.selection_action_labels(), [])
        self.click(self.rows[0])
        self.assert_selection_actions(
            "Compress selected videos", "Delete selected videos"
        )
        self.click(self.rows[1], control=True)
        self.assert_selection_actions(
            "Compress selected videos",
            "Cancel selected videos",
            "Delete selected videos",
        )
        self.click(self.rows[2], control=True)
        self.assert_selection_actions(*self.selection_action_names)
        self.click(self.find("HeaderToolbar::clear-touch"))
        self.assertEqual(self.selection_action_labels(), [])

    def test_ctrl_a_selects_all_videos_and_plain_a_does_not(self):
        self.press_control_a()
        self.assertEqual(self.selected(), [True, True, True])
        self.call("dispatch_key_event", windowHandle=self.window, text="\u001b")
        self.call("dispatch_key_event", windowHandle=self.window, text="a")
        self.assertEqual(self.selected(), [False, False, False])

    def test_select_all_button_selects_every_video(self):
        self.click(self.find("HeaderToolbar::select-all-touch"))
        self.assertEqual(self.selected(), [True, True, True])
        self.assertIn("3 of 3 videos selected", self.labels())
        self.assertEqual(self.selection_action_labels(), self.selection_action_names)

    def test_toolbar_offers_add_videos(self):
        toolbar = self.find("AppWindow::selection-toolbar")
        elements = self.call(
            "get_element_tree", elementHandle=toolbar, maxElements=200
        )["elements"]
        add = next(
            entry
            for entry in elements
            if entry.get("accessibleLabel") == "Add videos"
            and entry.get("accessibleRole") == "Button"
        )
        self.assertTrue(add.get("accessibleEnabled", True))
        self.assertIn("3 videos", self.labels(toolbar))

    def test_selection_actions_share_the_toolbar_row(self):
        self.click(self.rows[1])
        toolbar = self.find("AppWindow::selection-toolbar")
        actions = self.find("HeaderToolbar::selection-actions")
        toolbar_bounds = self.call("get_element_properties", elementHandle=toolbar)
        action_bounds = self.call("get_element_properties", elementHandle=actions)
        videos = self.call(
            "get_element_properties", elementHandle=self.find("AppWindow::video-list")
        )
        toolbar_top = toolbar_bounds["absolutePosition"].get("y", 0)
        toolbar_bottom = toolbar_top + toolbar_bounds["size"]["height"]
        self.assertGreaterEqual(
            action_bounds["absolutePosition"].get("y", 0), toolbar_top
        )
        self.assertLessEqual(
            action_bounds["absolutePosition"].get("y", 0)
            + action_bounds["size"]["height"],
            toolbar_bottom + 0.1,
        )
        self.assertAlmostEqual(
            videos["absolutePosition"]["y"], toolbar_bottom, delta=0.1
        )
        self.assertIn("1 of 3 videos selected", self.labels(toolbar))
        self.assertIn("Clear", self.labels(toolbar))
        panel = self.find("AppWindow::settings-panel")
        self.assertNotIn("1 of 3 videos selected", self.labels(panel))
        self.assertNotIn("Changes apply only to selected videos", self.labels())
        self.click(self.find("HeaderToolbar::clear-touch"))
        self.assert_no_segmented_selection()


@unittest.skipUnless(sys.platform == "linux", "Needs Linux per-process resource limits")
class PickerFailureSafetyTests(AppWindowTests):
    def test_privileged_picker_failure_probe_stops_before_any_app_action(self):
        for status in [
            "Uid:\t0\t0\t0\t0\nCapEff:\t0000000000000000\n",
            "Uid:\t1000\t1000\t1000\t1000\nCapEff:\t0000000000200000\n",
            "Uid:\t1000\t1000\t1000\t1000\nCapEff:\t0000000001000000\n",
        ]:
            with self.subTest(status=status):
                app_call = mock.patch.object(
                    self,
                    "call",
                    side_effect=AssertionError(
                        "A privileged probe must not invoke the app"
                    ),
                )
                path_text = mock.patch.object(Path, "read_text", return_value=status)
                with path_text, app_call, self.assertRaises(unittest.SkipTest):
                    ToolbarTests.test_picker_spawn_failure_reports_feedback_and_allows_retry(
                        self
                    )
