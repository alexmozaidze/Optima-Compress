"""Run through tests/ui_selection.py after SLINT_EMIT_DEBUG_INFO=1 cargo build
with --features slint/mcp,test-clips.

Query the selection toolbar and drag a selection box.
"""

import time


class SelectionHelpers:
    def selection_action(self, label):
        elements = self.call(
            "get_element_tree", elementHandle=self.root, maxElements=1000
        )["elements"]
        return next(
            entry
            for entry in elements
            if entry.get("accessibleRole") == "Button"
            and entry.get("accessibleLabel") == label
        )

    def press_selection_action(self, label):
        self.click(self.selection_action(label)["handle"])

    def selection_actions(self):
        handles = self.call(
            "find_elements_by_id",
            windowHandle=self.window,
            elementsId="HeaderToolbar::selection-actions",
        ).get("elementHandles", [])
        if not handles:
            return {}
        elements = self.call(
            "get_element_tree", elementHandle=handles[0], maxElements=100
        )["elements"]
        return {
            entry["accessibleLabel"]: entry
            for entry in elements
            if entry.get("accessibleRole") == "Button"
        }

    def selection_action_labels(self):
        return list(self.selection_actions())

    def selection_action_states(self):
        return {
            label: self.call(
                "get_element_properties",
                elementHandle=action["handle"],
            ).get("accessibleEnabled", False)
            for label, action in self.selection_actions().items()
        }

    def assert_selection_actions(self, *enabled_labels):
        self.assertEqual(self.selection_action_labels(), self.selection_action_names)
        self.assertEqual(
            self.selection_action_states(),
            {label: label in enabled_labels for label in self.selection_action_names},
        )

    def press_control_a(self):
        self.call(
            "dispatch_key_event", windowHandle=self.window, text="\u0011", eventType=1
        )
        self.call("dispatch_key_event", windowHandle=self.window, text="a")
        self.call(
            "dispatch_key_event", windowHandle=self.window, text="\u0011", eventType=2
        )

    def labels(self, element=None):
        if element in self.rows:
            self.reveal_row(element)
        elements = self.call(
            "get_element_tree", elementHandle=element or self.root, maxElements=1000
        )["elements"]
        return [entry.get("accessibleLabel", "") for entry in elements]

    def horizontal_center(self, element):
        return (
            element.get("absolutePosition", {}).get("x", 0)
            + element["size"]["width"] / 2
        )

    def wait_for_opacity(self, element, opacity):
        deadline = time.monotonic() + 2
        while True:
            properties = self.call("get_element_properties", elementHandle=element)
            if properties.get("computedOpacity", 0) == opacity:
                return properties
            self.assertLess(
                time.monotonic(), deadline, f"Element opacity did not reach {opacity}"
            )
            time.sleep(0.02)

    def box(self, start=None, target_row=None, target_x=400, **modifiers):
        start = start or self.rows[2]
        self.reveal_row(start)
        target = self.call(
            "get_element_properties", elementHandle=target_row or self.rows[1]
        )
        viewport = self.call(
            "get_element_properties", elementHandle=self.find("VideoList::list-scroll")
        )
        top = target["absolutePosition"]["y"]
        bottom = top + target["size"]["height"]
        target_y = top + target["size"]["height"] / 2
        if bottom < viewport["absolutePosition"]["y"]:
            target_y = bottom - 1
        if top > viewport["absolutePosition"]["y"] + viewport["size"]["height"]:
            target_y = top + 1
        self.call(
            "drag_element",
            elementHandle=start,
            target={"x": target_x, "y": target_y},
            modifiers=modifiers,
        )
