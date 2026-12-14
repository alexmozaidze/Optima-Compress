"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Drive one headless app instance and answer element queries for it.
"""

import json
import os
import socket
import subprocess
import time
import unittest
import urllib.error
import urllib.request
from pathlib import Path
from typing import ClassVar

ROOT = Path(__file__).resolve().parents[1]

# NOTE: 3.15rem at the 14px base font size.
AUDIO_ROW_HEIGHT = 44.1
# The app window's preferred size, used where a fixture loads no viewport.
DEFAULT_WINDOW_SIZE = {"width": 1141, "height": 762}


def decode_tool_result(body):
    """Split a tool-call response body into its error state and its JSON payload."""
    result = json.loads(body)["result"]
    if result.get("isError"):
        return result, None

    return None, json.loads(result["content"][0]["text"])


def start_virtual_display():
    read_descriptor, write_descriptor = os.pipe()
    process = subprocess.Popen(
        [
            "Xvfb",
            "-displayfd",
            str(write_descriptor),
            "-screen",
            "0",
            "1280x900x24",
            "-nolisten",
            "tcp",
        ],
        pass_fds=[write_descriptor],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    os.close(write_descriptor)
    with os.fdopen(read_descriptor) as stream:
        number = stream.readline().strip()
    if not number:
        process.kill()
        process.wait(timeout=5)
        raise unittest.SkipTest("Xvfb did not report a display")
    return process, f":{number}"


def stop_virtual_display(process):
    process.terminate()
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=5)


class AppWindowTests(unittest.TestCase):
    startup_timeout = 10
    expected_row_count = 3
    # NOTE: these scenarios assert a mid-animation frame, so the loop must not skip past it.
    slow_animation_tests: ClassVar[set[str]] = {
        "test_row_selection_highlight_fades_in_and_out",
        "test_highlight_still_slides_between_selected_options",
    }
    selection_action_names: ClassVar[list[str]] = [
        "Compress selected videos",
        "Cancel selected videos",
        "Copy selected videos",
        "Delete selected videos",
    ]

    def command(self):
        return [ROOT / "target/debug/ui-test-app"]

    def environment(self, port):
        environment = {
            key: value
            for key, value in os.environ.items()
            if key not in {"DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET"}
        }
        environment.update(SLINT_BACKEND="headless", SLINT_MCP_PORT=str(port))
        if self._testMethodName in self.slow_animation_tests:
            environment["SLINT_SLOW_ANIMATIONS"] = "4"

        return environment

    def setUp(self):
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        self.url = f"http://127.0.0.1:{port}/mcp"
        self.process = subprocess.Popen(
            self.command(),
            cwd=ROOT,
            env=self.environment(port),
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        self.addCleanup(self.stop_app)
        deadline = time.monotonic() + self.startup_timeout
        while True:
            if self.process.poll() is not None:
                self.fail(self.process.stderr.read().decode())
            try:
                self.window = self.call("list_windows")["windowHandles"][0]
                break
            except (urllib.error.URLError, TimeoutError):
                if time.monotonic() >= deadline:
                    raise
                time.sleep(0.02)
        self.root = self.call("get_window_properties", windowHandle=self.window)[
            "rootElementHandle"
        ]
        self.rows = self.wait_for_rows()

    def wait_for_rows(self):
        deadline = time.monotonic() + self.startup_timeout
        rows = []
        while True:
            elements = self.call(
                "get_element_tree", elementHandle=self.root, maxElements=1000
            )["elements"]
            for element in elements:
                if (
                    element.get("accessibleRole") == "ListItem"
                    and element["handle"] not in rows
                ):
                    rows.append(element["handle"])
            if len(rows) == self.expected_row_count:
                self.call(
                    "scroll_element",
                    elementHandle=self.find("VideoList::list-scroll"),
                    deltaY=10000,
                    deltaX=0,
                )
                return rows
            if time.monotonic() >= deadline:
                self.fail(
                    f"Expected {self.expected_row_count} video rows, found {len(rows)}"
                )
            if rows:
                viewport = self.find("VideoList::list-scroll")
                height = self.call("get_element_properties", elementHandle=viewport)[
                    "size"
                ]["height"]
                self.call(
                    "scroll_element",
                    elementHandle=viewport,
                    deltaY=-height / 2,
                    deltaX=0,
                )
            time.sleep(0.02)

    def stop_app(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)
        self.process.stderr.close()

    def call(self, name, **arguments):
        payload = {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        }
        request = urllib.request.Request(
            self.url,
            data=json.dumps(payload).encode(),
            headers={
                "Content-Type": "application/json",
                "Accept": "application/json, text/event-stream",
            },
        )
        timeout = 30 if name == "drag_element" else 10
        with urllib.request.urlopen(request, timeout=timeout) as response:
            body = response.read()
        error, payload = decode_tool_result(body)
        self.assertFalse(error, error)
        return payload

    def find(self, identifier):
        deadline = time.monotonic() + 2
        while True:
            handles = self.call(
                "find_elements_by_id", windowHandle=self.window, elementsId=identifier
            ).get("elementHandles", [])
            if handles:
                return handles[0]
            if time.monotonic() >= deadline:
                self.fail(f"Element did not become available: {identifier}")
            time.sleep(0.02)

    def reveal_row(self, element):
        row = self.call("get_element_properties", elementHandle=element)
        viewport = self.call(
            "get_element_properties", elementHandle=self.find("VideoList::list-scroll")
        )
        top = viewport["absolutePosition"]["y"]
        bottom = top + viewport["size"]["height"]
        row_top = row["absolutePosition"]["y"]
        row_bottom = row_top + row["size"]["height"]
        delta = top - row_top if row_top < top else min(0, bottom - row_bottom)
        if delta:
            self.call(
                "dispatch_pointer_scroll",
                windowHandle=self.window,
                position={"x": 1, "y": top + 1},
                deltaY=delta,
                deltaX=0,
            )

    def click(self, element, **modifiers):
        if element in self.rows:
            self.reveal_row(element)
        self.call("click_element", elementHandle=element, modifiers=modifiers)

    def selected(self):
        return [
            self.call("get_element_properties", elementHandle=row).get(
                "accessibleItemSelected", False
            )
            for row in self.rows
        ]

    def visible_file_names(self):
        elements = self.call(
            "get_element_tree", elementHandle=self.root, maxElements=1000
        )["elements"]
        return [
            entry["accessibleLabel"]
            for entry in elements
            if entry.get("accessibleRole") == "ListItem"
        ]
