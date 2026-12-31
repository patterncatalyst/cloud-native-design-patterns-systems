#!/usr/bin/env python3
"""Unit tests for scripts/ci_changed_projects.py (stdlib unittest, runs in content.yml).

They pin the Docker build context rule and the selection of a project from a change to
a shared file, against the real example tree."""
from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ci_changed_projects as ccp  # noqa: E402


class CppContext(unittest.TestCase):
    def test_single_service_uses_its_own_directory(self) -> None:
        d = "examples/01-cloud-native-principles/cpp"
        self.assertEqual(ccp.cpp_context(d), d)

    def test_multi_service_uses_the_language_directory(self) -> None:
        self.assertEqual(ccp.cpp_context("examples/02-communications/cpp/order-service"),
                         "examples/02-communications/cpp")

    def test_shared_proto_uses_the_example_root(self) -> None:
        self.assertEqual(ccp.cpp_context("examples/16-websockets/cpp/ws-server"),
                         "examples/16-websockets")


class Selection(unittest.TestCase):
    def test_shared_proto_change_selects_the_ws_server(self) -> None:
        sel = ccp.select_for_changes(["examples/16-websockets/proto/envelope.proto"])
        self.assertIn("examples/16-websockets/cpp/ws-server", sel["cpp"])

    def test_server_source_change_selects_only_that_project(self) -> None:
        sel = ccp.select_for_changes(["examples/16-websockets/cpp/ws-server/src/main.cpp"])
        self.assertEqual(sel["cpp"], {"examples/16-websockets/cpp/ws-server"})


if __name__ == "__main__":
    unittest.main()
