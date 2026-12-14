"""Run after SLINT_EMIT_DEBUG_INFO=1 cargo build --features slint/mcp,test-clips.

Each tests/ui_*.py scenario module registers its own cases with unittest; the viewer
modules skip when slint-viewer or Xvfb is missing.
"""

import importlib
import sys
import unittest
from pathlib import Path

TESTS = Path(__file__).resolve().parent


def scenario_modules():
    for path in sorted(TESTS.glob("ui_*.py")):
        if path.stem == Path(__file__).stem:
            continue
        yield importlib.import_module(path.stem)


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
    sys.path.insert(0, str(TESTS))
    suite = unittest.TestSuite(module_tests(module) for module in scenario_modules())
    result = unittest.TextTestRunner(verbosity=2).run(suite)

    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
