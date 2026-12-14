"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Fit the footer at narrow widths and large text sizes.
"""

import json
import tempfile
import time
from pathlib import Path
from typing import ClassVar

from ui_footer import FooterTests
from ui_harness import ROOT
from ui_viewer import ViewerTests


class FooterResponsiveTests(ViewerTests):
    fixture = ROOT / "tests/fixtures/three-clips.json"
    # NOTE: the shared clip payload stays in one file; a viewport or text-size change is an override.
    fixture_overrides: ClassVar[dict] = {}

    def setUp(self):
        self.use_composed_fixture()
        super().setUp()
        self.window_size = self.expected_window_size()
        deadline = time.monotonic() + self.startup_timeout
        while True:
            window = self.call("get_element_properties", elementHandle=self.root)
            if window["size"] == self.window_size:
                break
            self.assertLess(
                time.monotonic(),
                deadline,
                f"Viewer did not reach {self.window_size}: {window['size']}",
            )
            time.sleep(0.02)
        self.call(
            "drag_element",
            elementHandle=self.find("AppWindow::settings-resize"),
            target={
                "x": window["size"]["width"] / 2,
                "y": window["size"]["height"] * 0.8,
            },
        )

    def use_composed_fixture(self):
        if not self.fixture_overrides:
            return

        directory = tempfile.TemporaryDirectory(prefix="ui-fixture-")
        self.addCleanup(directory.cleanup)
        data = json.loads(self.fixture.read_text())
        data.update(self.fixture_overrides)
        composed = Path(directory.name) / "fixture.json"
        composed.write_text(json.dumps(data))
        self.fixture = composed

    def command(self):
        return [
            "slint-viewer",
            "--auto-reload",
            "--load-data",
            str(self.fixture),
            "tests/fixtures/footer-window.slint",
        ]

    row_elements = FooterTests.row_elements
    badges = FooterTests.badges

    def assert_footer_contents_fit(self, row_index=1, expected_badge_count=3):
        self.assert_encoding(self.rows[row_index], "H.264", "720p", "20 MB")
        elements = self.row_elements(self.rows[row_index])
        footer = next(
            element
            for element in elements
            if any(
                item.get("typeName") == "EncodingFooter"
                for item in element.get("typeNamesAndIds", [])
            )
        )
        contents = self.call(
            "get_element_tree", elementHandle=footer["handle"], maxElements=300
        )["elements"]
        left = footer["absolutePosition"].get("x", 0)
        top = footer["absolutePosition"]["y"]
        right = left + footer["size"]["width"]
        bottom = top + footer["size"]["height"]
        for element in contents:
            if not element.get("accessibleLabel"):
                continue
            with self.subTest(label=element["accessibleLabel"]):
                self.assertGreaterEqual(
                    element["absolutePosition"].get("x", 0), left - 0.5
                )
                self.assertGreaterEqual(element["absolutePosition"]["y"], top - 0.5)
                self.assertLessEqual(
                    element["absolutePosition"].get("x", 0) + element["size"]["width"],
                    right + 0.5,
                )
                self.assertLessEqual(
                    element["absolutePosition"]["y"] + element["size"]["height"],
                    bottom + 0.5,
                )
        badges = self.badges(self.rows[row_index])
        self.assertEqual(len(badges), expected_badge_count)
        for badge in badges:
            children = self.call(
                "get_element_tree", elementHandle=badge["handle"], maxElements=20
            )["elements"]
            number = next(
                element
                for element in children
                if element.get("accessibleLabel", "").isdigit()
            )
            self.assertLess(number["size"]["height"], badge["size"]["height"])
            self.assertLess(number["size"]["width"], badge["size"]["width"])


class FooterNarrowTests(FooterResponsiveTests):
    fixture_overrides = {"viewport-width": 320}

    test_footer_values_and_audio_numbers_stay_inside_the_card = (
        FooterResponsiveTests.assert_footer_contents_fit
    )

    def test_selection_actions_stay_on_one_row_at_narrow_width(self):
        self.click(self.rows[0])
        self.assert_selection_actions(
            "Compress selected videos", "Delete selected videos"
        )
        actions = list(self.selection_actions().values())
        centers = [
            action["absolutePosition"]["y"] + action["size"]["height"] / 2
            for action in actions
        ]
        self.assertLess(max(centers) - min(centers), 1)
        for action in actions:
            self.assertGreaterEqual(action["absolutePosition"].get("x", 0), 0)
            self.assertLessEqual(
                action["absolutePosition"].get("x", 0) + action["size"]["width"],
                self.window_size["width"],
            )


class FooterLargeTextTests(FooterResponsiveTests):
    fixture_overrides = {"viewport-height": 1300, "text-size": 28}

    test_footer_values_and_audio_numbers_stay_inside_the_card = (
        FooterResponsiveTests.assert_footer_contents_fit
    )


class FooterAllAudioTracksTests(FooterResponsiveTests):
    fixture = ROOT / "tests/fixtures/footer-all-audio.json"
    expected_row_count = 1

    def test_all_selected_audio_tracks_wrap_without_clipping_the_card(self):
        self.assert_footer_contents_fit(row_index=0, expected_badge_count=9)
