"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Load fixture data into the standalone viewer on a virtual display.
"""

import json
import os
import shutil
from pathlib import Path

from ui_harness import AppWindowTests, start_virtual_display, stop_virtual_display
from ui_selection_helpers import SelectionHelpers
from ui_settings_helpers import SettingsHelpers


class ViewerTests(SelectionHelpers, SettingsHelpers, AppWindowTests):
    fixture = None
    startup_timeout = 20

    def expected_window_size(self):
        data = json.loads(Path(self.fixture).read_text())

        return {
            "width": data["viewport-width"],
            "height": data["viewport-height"],
        }

    def command(self):
        return [
            "slint-viewer",
            "--auto-reload",
            "--load-data",
            str(self.fixture),
            "ui/app-window.slint",
        ]

    def environment(self, port):
        environment = {
            key: value
            for key, value in os.environ.items()
            if key not in ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
        }
        environment.update(
            DISPLAY=self.display,
            SLINT_BACKEND="winit-software",
            SLINT_MCP_PORT=str(port),
            SLINT_STYLE="cosmic-dark",
        )
        return environment

    def setUp(self):
        if shutil.which("slint-viewer") is None or shutil.which("Xvfb") is None:
            self.skipTest("Needs slint-viewer and Xvfb to load fixture data")
        display, self.display = start_virtual_display()
        self.addCleanup(stop_virtual_display, display)
        super().setUp()


class RailHelpers:
    def rail_thumb(self, rail_id):
        elements = self.call(
            "get_element_tree", elementHandle=self.find(rail_id), maxElements=100
        )["elements"]
        return next(
            element
            for element in elements
            if any(
                item.get("id") == "ScrollRail::thumb"
                for item in element.get("typeNamesAndIds", [])
            )
        )

    def drag_rail_to_end(self, rail_id):
        rail = self.call("get_element_properties", elementHandle=self.find(rail_id))
        self.call(
            "drag_element",
            elementHandle=self.rail_thumb(rail_id)["handle"],
            target={
                "x": rail["absolutePosition"]["x"] + rail["size"]["width"] / 2,
                "y": rail["absolutePosition"]["y"] + rail["size"]["height"] - 1,
            },
        )

    def assert_revealed(self, element, viewport):
        bottom = viewport["absolutePosition"]["y"] + viewport["size"]["height"]
        self.assertLessEqual(
            element["absolutePosition"]["y"] + element["size"]["height"],
            bottom + 0.5,
            f"{element.get('accessibleLabel')} stays below the viewport",
        )

    def audio_labels(self):
        return [
            control["accessibleLabel"]
            for control in self.menu_controls()
            if control.get("accessibleRole") == "Checkbox"
        ]
