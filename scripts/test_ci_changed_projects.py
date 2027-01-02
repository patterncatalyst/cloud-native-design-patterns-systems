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


RUST_05 = "examples/05-event-driven/rust"
RUST_01 = "examples/01-cloud-native-principles/rust"
RUST_04 = "examples/04-data/rust"
RUST_02 = "examples/02-communications/rust"


class RustSelection(unittest.TestCase):
    def test_member_source_change_selects_the_workspace_and_no_cpp(self) -> None:
        sel = ccp.select_for_changes([f"{RUST_05}/order-service/src/main.rs"])
        self.assertEqual(sel["rust"], {RUST_05})
        self.assertEqual(sel["cpp"], set())

    def test_cargo_lock_change_selects_the_workspace(self) -> None:
        self.assertEqual(ccp.select_for_changes([f"{RUST_05}/Cargo.lock"])["rust"], {RUST_05})

    def test_containerfile_and_toolchain_select_the_workspace(self) -> None:
        for name in ("Containerfile", "rust-toolchain.toml"):
            with self.subTest(name=name):
                self.assertEqual(ccp.select_for_changes([f"{RUST_01}/{name}"])["rust"], {RUST_01})

    def test_cpp_source_change_selects_no_rust(self) -> None:
        sel = ccp.select_for_changes(["examples/05-event-driven/cpp/order-service/src/main.cpp"])
        self.assertEqual(sel["rust"], set())

    def test_select_everything_holds_all_workspaces(self) -> None:
        self.assertEqual(ccp.select_everything()["rust"], {RUST_01, RUST_02, RUST_04, RUST_05})

    def test_rust_targets_lists_binaries_in_member_order(self) -> None:
        self.assertEqual(ccp.rust_targets(RUST_05),
                         "order-service, shipping-consumer, notification-consumer")
        self.assertEqual(ccp.rust_targets(RUST_01), "order-service")
        self.assertEqual(ccp.rust_targets(RUST_04), "order-service")
        # The proto library crate has no main.rs, so it is not an image target.
        self.assertEqual(ccp.rust_targets(RUST_02), "inventory-service, order-service")

    def test_04_source_change_selects_only_the_04_workspace(self) -> None:
        sel = ccp.select_for_changes([f"{RUST_04}/order-service/src/routes.rs"])
        self.assertEqual(sel["rust"], {RUST_04})
        self.assertEqual(sel["cpp"], set())

    def test_02_rust_proto_change_selects_the_02_workspace(self) -> None:
        sel = ccp.select_for_changes([f"{RUST_02}/proto/inventory.proto"])
        self.assertEqual(sel["rust"], {RUST_02})
        self.assertEqual(sel["cpp"], set())

    def test_02_proto_crate_change_selects_the_02_workspace(self) -> None:
        sel = ccp.select_for_changes([f"{RUST_02}/inventory-proto/build.rs"])
        self.assertEqual(sel["rust"], {RUST_02})

    def test_02_cpp_proto_change_selects_cpp_only(self) -> None:
        # The Rust copy is not selected by an edit to the C++ one; the byte-for-byte
        # check below is what catches drift between the two.
        sel = ccp.select_for_changes(["examples/02-communications/cpp/proto/inventory.proto"])
        self.assertEqual(sel["rust"], set())
        self.assertEqual(sel["cpp"], {"examples/02-communications/cpp/inventory-service",
                                      "examples/02-communications/cpp/order-service"})

    def test_02_cpp_graphql_schema_change_selects_the_02_rust_workspace(self) -> None:
        # The Rust schema parity test reads this file with include_str!.
        sel = ccp.select_for_changes(["examples/02-communications/cpp/order-service/src/graphql/schema.graphql"])
        self.assertEqual(sel["rust"], {RUST_02})
        self.assertIn("examples/02-communications/cpp/order-service", sel["cpp"])

    def test_02_rust_graphql_test_reads_the_mapped_schema_path(self) -> None:
        root = Path(__file__).resolve().parent.parent
        source = (root / RUST_02 / "order-service/src/graphql.rs").read_text()
        cpp_file = "examples/02-communications/cpp/order-service/src/graphql/schema.graphql"
        self.assertEqual(ccp.RUST_READS_CPP[cpp_file], RUST_02)
        self.assertTrue((root / cpp_file).is_file())
        self.assertIn("../../../cpp/order-service/src/graphql/schema.graphql", source)

    def test_02_rust_proto_is_a_byte_copy_of_the_cpp_proto(self) -> None:
        root = Path(__file__).resolve().parent.parent / "examples/02-communications"
        self.assertEqual((root / "rust/proto/inventory.proto").read_bytes(),
                         (root / "cpp/proto/inventory.proto").read_bytes())

    def test_shared_schema_change_selects_no_rust(self) -> None:
        # db/ is inert for image builds in both languages; verify.sh covers it.
        sel = ccp.select_for_changes(["examples/04-data/db/init/01-schema.sql"])
        self.assertEqual(sel["rust"], set())

    def test_readme_selects_nothing(self) -> None:
        sel = ccp.select_for_changes([f"{RUST_05}/README.md"])
        self.assertEqual(sel["rust"], set())
        self.assertEqual(sel["cpp"], set())

    def test_compose_file_selects_compose_but_not_the_workspace(self) -> None:
        # Same as the cpp kind: the compose job checks the file; no image rebuild.
        sel = ccp.select_for_changes([f"{RUST_05}/compose.yaml"])
        self.assertEqual(sel["compose"], {f"{RUST_05}/compose.yaml"})
        self.assertEqual(sel["rust"], set())


if __name__ == "__main__":
    unittest.main()
