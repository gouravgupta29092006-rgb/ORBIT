import tempfile
import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch

from scripts import orbit


class LifecycleTests(unittest.TestCase):
    def test_failed_stop_retains_record(self) -> None:
        entry = {"pid": 123, "birth": 42, "name": "core"}
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(orbit, "STATE", Path(directory) / "state.json"),
            patch.object(orbit, "process_birth", return_value=42),
            patch.object(
                orbit.subprocess, "run", side_effect=OSError("taskkill failed")
            ),
        ):
            orbit.write_state([entry])
            with self.assertRaises(RuntimeError):
                orbit.stop()
            self.assertEqual(orbit.read_state(), [entry])

    def test_reused_pid_is_never_terminated(self) -> None:
        entry = {"pid": 123, "birth": 42, "name": "core"}
        with (
            patch.object(orbit, "process_birth", return_value=99),
            patch.object(orbit.subprocess, "run") as run,
        ):
            self.assertEqual(orbit.stop_entries([entry]), [])
            run.assert_not_called()

    def test_untracked_services_are_not_healthy(self) -> None:
        with (
            patch.object(orbit, "read_state", return_value=[]),
            patch.object(orbit.HTTP, "open") as request,
        ):
            self.assertFalse(orbit.check(quiet=True))
            request.assert_not_called()

    def test_start_cleans_up_when_state_write_fails(self) -> None:
        process = MagicMock(pid=123)
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(orbit, "ROOT", Path(directory)),
            patch.object(orbit, "DATA", Path(directory)),
            patch.object(orbit, "WEB", Path(directory)),
            patch.object(orbit, "PYTHON", Path(directory)),
            patch.object(orbit, "require_environment"),
            patch.object(orbit, "read_state", return_value=[]),
            patch.object(Path, "exists", return_value=True),
            patch.object(orbit.socket, "socket"),
            patch.object(orbit.subprocess, "Popen", return_value=process),
            patch.object(orbit, "process_birth", return_value=42),
            patch.object(
                orbit, "write_state", side_effect=[OSError("disk full"), None]
            ),
            patch.object(orbit, "stop_entries", return_value=[]) as cleanup,
        ):
            with self.assertRaises(OSError):
                orbit.start()
            cleanup.assert_called_once_with([{"pid": 123, "birth": 42, "name": "core"}])
