"""Run after SLINT_EMIT_DEBUG_INFO=1 cargo build --features slint/mcp,test-clips.

Each scenario module registers its own cases with unittest; the viewer modules skip
when slint-viewer or Xvfb is missing.
"""

import unittest

import ui_audio_names
import ui_audio_overflow
import ui_audio_selection
import ui_entries
import ui_footer
import ui_footer_responsive
import ui_import
import ui_menu_height
import ui_rails
import ui_row_actions
import ui_row_selection
import ui_settings_conflicts
import ui_settings_editing
import ui_settings_state
import ui_toolbar
import ui_viewer_actions

MODULES = [
    ui_row_selection,
    ui_toolbar,
    ui_row_actions,
    ui_settings_editing,
    ui_settings_state,
    ui_settings_conflicts,
    ui_audio_selection,
    ui_audio_overflow,
    ui_rails,
    ui_viewer_actions,
    ui_footer,
    ui_footer_responsive,
    ui_menu_height,
    ui_entries,
    ui_import,
    ui_audio_names,
]


def module_tests(module):
    loader = unittest.TestLoader()
    suite = unittest.TestSuite()
    for name in dir(module):
        value = getattr(module, name)
        if (
            isinstance(value, type)
            and issubclass(value, unittest.TestCase)
            and value.__module__ == module.__name__
        ):
            suite.addTests(loader.loadTestsFromTestCase(value))

    return suite


def main():
    suite = unittest.TestSuite(module_tests(module) for module in MODULES)
    result = unittest.TextTestRunner(verbosity=2).run(suite)

    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
