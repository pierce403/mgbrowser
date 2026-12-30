#!/usr/bin/env python3
"""Check that a successful empty selection or parent wrapper cannot count."""
import os
import subprocess
import unittest
from unittest.mock import patch

import check_butane_stack as stack


class ButaneStack(unittest.TestCase):
    def test_child_names_flags_and_deadlines(self):
        with patch.dict(os.environ, RUST_MIN_STACK="8388608"), patch.object(subprocess, "run") as run:
            for module, case, flag, seconds in stack.PROBES:
                with self.subTest(module=module):
                    path = "runtime" if module == "runtime" else f"runtime::{module}"
                    name = f"{path}::tests::{case}"
                    run.return_value.stdout = f"test {name} ... ok\n"
                    stack.probe("owned", module, case, flag, seconds)
                    self.assertEqual(run.call_args.args[0][1:3], ["--exact", name])
                    options = run.call_args.kwargs
                    self.assertEqual(options["env"][flag], "1")
                    self.assertNotIn("RUST_MIN_STACK", options["env"])
                    self.assertEqual(options["timeout"], 5 if module == "array" else 15)
                    self.assertTrue(options["check"])
            self.assertEqual(run.call_count, 4)
            self.assertEqual(os.environ["RUST_MIN_STACK"], "8388608")

    def test_empty_or_wrong_test_does_not_count(self):
        with patch.object(subprocess, "run") as run:
            for output in ("running 0 tests\ntest result: ok. 0 passed", "test other ... ok"):
                run.return_value.stdout = output
                with self.assertRaisesRegex(RuntimeError, "Missing unique passing test"):
                    stack.probe("owned", *stack.PROBES[0])

    def test_wrong_child_flag_does_not_run_the_parent(self):
        module, case, _, seconds = stack.PROBES[0]
        with patch.object(subprocess, "run") as run:
            with self.assertRaisesRegex(RuntimeError, "Review the child entry point"):
                stack.probe("owned", module, case, "WRONG_FLAG", seconds)
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
