"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Depress the toolbar buttons inside the standalone viewer.
"""

import shlex
import tempfile
import time
from pathlib import Path

from ui_harness import ROOT
from ui_row_actions import RowActionTests
from ui_row_selection import SelectionRowTests
from ui_settings_editing import SettingsEditingTests
from ui_settings_state import SettingsStateTests
from ui_toolbar import ToolbarTests
from ui_viewer import ViewerTests


class ViewerSelectionStateTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/audio-overflow.json"

    test_frame_rate_sits_to_the_right_of_codec = (
        SettingsEditingTests.test_frame_rate_sits_to_the_right_of_codec
    )
    test_frame_rate_edits_persist_per_video_and_only_share_the_edited_field = (
        SettingsEditingTests.test_frame_rate_edits_persist_per_video_and_only_share_the_edited_field
    )
    test_populated_list_never_shows_the_empty_notice = (
        SelectionRowTests.test_populated_list_never_shows_the_empty_notice
    )
    test_deselection_dims_settings_without_hiding_or_resizing_them = (
        SettingsStateTests.test_deselection_dims_settings_without_hiding_or_resizing_them
    )
    test_empty_selection_keeps_settings_visible_and_disabled = (
        SettingsStateTests.test_empty_selection_keeps_settings_visible_and_disabled
    )
    test_video_rows_have_no_action_buttons = (
        SelectionRowTests.test_video_rows_have_no_action_buttons
    )
    test_clear_is_accessible_and_its_default_action_clears = (
        ToolbarTests.test_clear_is_accessible_and_its_default_action_clears
    )
    test_unselected_toolbar_offers_selection_shortcuts = (
        ToolbarTests.test_unselected_toolbar_offers_selection_shortcuts
    )
    test_ctrl_a_selects_all_videos_and_plain_a_does_not = (
        ToolbarTests.test_ctrl_a_selects_all_videos_and_plain_a_does_not
    )
    test_select_all_button_selects_every_video = (
        ToolbarTests.test_select_all_button_selects_every_video
    )
    test_deleting_every_video_reaches_the_empty_state = (
        RowActionTests.test_deleting_every_video_reaches_the_empty_state
    )
    test_escape_clears_selection_after_settings_take_focus = (
        SelectionRowTests.test_escape_clears_selection_after_settings_take_focus
    )
    test_mixed_segment_options_announce_mixed_values = (
        SettingsEditingTests.test_mixed_segment_options_announce_mixed_values
    )
    test_invalid_numeric_drafts_do_not_replace_clip_options = (
        SettingsEditingTests.test_invalid_numeric_drafts_do_not_replace_clip_options
    )
    test_deselected_empty_custom_field_does_not_announce_a_validation_error = (
        SettingsEditingTests.test_deselected_empty_custom_field_does_not_announce_a_validation_error
    )
    test_plain_click_and_control_toggle = (
        SelectionRowTests.test_plain_click_and_control_toggle
    )
    test_keyboard_activation_keeps_video_row_focus = (
        SelectionRowTests.test_keyboard_activation_keeps_video_row_focus
    )
    test_keyboard_activation_toggles_the_focused_audio_row = (
        SelectionRowTests.test_keyboard_activation_toggles_the_focused_audio_row
    )
    test_shift_range_preserves_anchor = (
        SelectionRowTests.test_shift_range_preserves_anchor
    )
    test_control_shift_adds_a_range = SelectionRowTests.test_control_shift_adds_a_range
    test_reverse_box_and_control_box_toggle = (
        SelectionRowTests.test_reverse_box_and_control_box_toggle
    )
    test_shift_box_adds_without_clearing = (
        SelectionRowTests.test_shift_box_adds_without_clearing
    )
    test_settings_follow_selection_before_box_drag_finishes = (
        SelectionRowTests.test_settings_follow_selection_before_box_drag_finishes
    )
    sample_selection = SelectionRowTests.sample_selection

    def test_delete_action_removes_only_the_selected_video(self):
        self.click(self.rows[0])
        self.press_selection_action("Delete selected videos")
        self.assertEqual(
            self.visible_file_names(), ["Many_Tracks.mp4", "Single_Track.mp4"]
        )
        self.assertEqual(self.selection_action_labels(), [])

    def test_compress_action_starts_the_selected_video(self):
        self.click(self.rows[0])
        self.press_selection_action("Compress selected videos")
        self.assertIn("Compressing · 0%", self.labels(self.rows[0]))
        self.assertIn("Waiting for compression", self.labels(self.rows[1]))
        self.assertIn("Waiting for compression", self.labels(self.rows[2]))
        self.assertEqual(self.selected(), [True, False, False])


class SelectionActionViewerTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/selection-actions.json"

    def setUp(self):
        directory = tempfile.TemporaryDirectory(
            prefix="selection-actions-", dir=Path.home() / "tmp/agents"
        )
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
        directory = tempfile.TemporaryDirectory(
            prefix="selection-host-callbacks-", dir=Path.home() / "tmp/agents"
        )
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
