"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Run the bulk actions against the selected rows.
"""

from ui_harness import AppWindowTests
from ui_selection_helpers import SelectionHelpers
from ui_settings_helpers import SettingsHelpers


class RowActionTests(SelectionHelpers, SettingsHelpers, AppWindowTests):
    def test_delete_action_removes_only_selected_videos(self):
        toolbar = self.find("AppWindow::selection-toolbar")
        self.assertNotIn("video selected", self.labels(toolbar))
        self.click(self.rows[0])
        self.press_selection_action("Delete selected videos")
        self.assertEqual(
            self.visible_file_names(), ["Ranked_Highlights.mp4", "Friend_Clip.mp4"]
        )
        self.assertIn("2 videos", self.labels(toolbar))
        self.assertEqual(self.selection_action_labels(), [])

    def test_deleting_selected_videos_removes_the_whole_selection(self):
        toolbar = self.find("AppWindow::selection-toolbar")
        self.click(self.rows[0])
        self.click(self.rows[1], control=True)
        self.assertIn("2 of 3 videos selected", self.labels(toolbar))
        self.press_selection_action("Delete selected videos")
        self.assertIn("1 video", self.labels(toolbar))
        self.assertEqual(self.visible_file_names(), ["Friend_Clip.mp4"])
        self.assertEqual(self.selection_action_labels(), [])

    def test_deleting_every_video_reaches_the_empty_state(self):
        self.press_control_a()
        self.press_selection_action("Delete selected videos")
        self.assertEqual(self.visible_file_names(), [])
        self.assertIn("Add videos", self.labels(self.find("AppWindow::video-list")))
        self.assertEqual(self.selection_action_labels(), [])
        self.assertIn(
            "No videos yet", self.labels(self.find("AppWindow::selection-toolbar"))
        )

    def test_compress_action_starts_only_the_selected_waiting_video(self):
        self.click(self.rows[0])
        self.press_selection_action("Compress selected videos")
        self.assertIn("Compressing · 0%", self.labels(self.rows[0]))
        self.assertIn("Compressing · 58%", self.labels(self.rows[1]))
        self.assertIn("Ready to copy", self.labels(self.rows[2]))
        self.assertEqual(self.selected(), [True, False, False])
        self.assert_selection_actions(
            "Cancel selected videos", "Delete selected videos"
        )

    def test_cancel_action_returns_the_selected_video_to_waiting(self):
        self.click(self.rows[1])
        self.press_selection_action("Cancel selected videos")
        self.assertIn("Waiting for compression", self.labels(self.rows[1]))
        self.assertIn("Waiting for compression", self.labels(self.rows[0]))
        self.assertEqual(self.selected(), [False, True, False])
        self.assert_selection_actions(
            "Compress selected videos", "Delete selected videos"
        )

    def test_finished_selection_offers_copy_instead_of_compress(self):
        self.click(self.rows[2])
        self.assert_selection_actions("Copy selected videos", "Delete selected videos")
        self.assertIn("Ready to copy", self.labels(self.rows[2]))
        self.assertIn("Waiting for compression", self.labels(self.rows[0]))

    def test_bulk_state_actions_apply_to_every_matching_selected_video(self):
        self.press_control_a()
        self.press_selection_action("Compress selected videos")
        self.assertIn("Compressing · 0%", self.labels(self.rows[0]))
        self.assertIn("Compressing · 58%", self.labels(self.rows[1]))
        self.assertIn("Ready to copy", self.labels(self.rows[2]))
        self.assertEqual(self.selected(), [True, True, True])
        self.assert_selection_actions(
            "Cancel selected videos",
            "Copy selected videos",
            "Delete selected videos",
        )
        self.press_selection_action("Cancel selected videos")
        self.assertIn("Waiting for compression", self.labels(self.rows[0]))
        self.assertIn("Waiting for compression", self.labels(self.rows[1]))
        self.assertIn("Ready to copy", self.labels(self.rows[2]))
        self.assert_selection_actions(
            "Compress selected videos",
            "Copy selected videos",
            "Delete selected videos",
        )
