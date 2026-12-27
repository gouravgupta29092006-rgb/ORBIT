"""Opt-in Windows integration checks. Requires setup and free ORBIT ports."""

import json
import os
import secrets
import socket
import sqlite3
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request
from contextlib import closing
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def main() -> None:
    if os.name != "nt":
        raise RuntimeError("Windows is required.")
    if (ROOT / "data/processes.json").exists():
        raise RuntimeError(
            "Stop the existing ORBIT session before running smoke checks."
        )
    for port in (8080, 8000, 5173):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", port))
    env = {k: v for k, v in os.environ.items() if not k.startswith("ORBIT_")}
    token = secrets.token_hex(32)
    env["ORBIT_API_TOKEN"] = token
    env["ORBIT_MARKET_PROVIDERS"] = ""

    def lifecycle(action: str, *, success: bool = True) -> None:
        result = subprocess.run(
            [sys.executable, "scripts/orbit.py", action],
            cwd=ROOT,
            env=env,
            capture_output=True,
            text=True,
            timeout=90,
            check=False,
        )
        if (result.returncode == 0) != success:
            raise AssertionError(f"{action}: {result.stdout}\n{result.stderr}")

    def request(url: str, headers: dict | None = None) -> tuple[int, bytes, object]:
        try:
            response = HTTP.open(
                urllib.request.Request(url, headers=headers or {}), timeout=5
            )
        except urllib.error.HTTPError as error:
            response = error
        with response:
            return response.status, response.read(), response.headers

    (ROOT / "data").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "data") as directory:
        db = Path(directory) / "smoke.sqlite3"
        env["ORBIT_DB_PATH"] = str(db)
        env["ORBIT_OLLAMA_URL"] = "http://example.com"
        lifecycle("start", success=False)
        assert not (ROOT / "data/processes.json").exists(), "Failed startup left state"
        del env["ORBIT_OLLAMA_URL"]
        lifecycle("start")
        try:
            lifecycle("check")
            core = "http://127.0.0.1:8080"
            ai = "http://127.0.0.1:8000"
            web = "http://127.0.0.1:5173"
            for base, paths in [
                (
                    core,
                    [
                        "/api/v1/health",
                        "/api/v1/system/status",
                        "/api/v1/agents/status",
                        "/api/v1/backtests/health",
                        "/api/v1/backtests/strategies",
                        "/api/v1/backtests",
                    ],
                ),
                (ai, ["/health", "/api/v1/ai/status", "/api/v1/ai/model/status"]),
                (
                    web,
                    [
                        "/api/v1/system/status",
                        "/api/v1/agents/status",
                        "/api/v1/ai/model/status",
                    ],
                ),
            ]:
                for path in paths:
                    status, body, _ = request(base + path)
                    assert status == 200, (path, status)
                    json.loads(body)
            assert request(web + "/portfolio")[0] == 200
            assert request(core + "/api/v1/system/config")[0] == 401
            assert (
                request(
                    core + "/api/v1/system/config", {"Authorization": "Bearer " + token}
                )[0]
                == 200
            )
            for base, path in [(core, "/api/v1/health"), (ai, "/health")]:
                _, _, headers = request(base + path, {"Origin": "https://example.com"})
                assert (
                    headers.get("Access-Control-Allow-Origin") != "https://example.com"
                )
            with closing(sqlite3.connect(db)) as connection:
                assert connection.execute(
                    "SELECT value FROM application_metadata WHERE key='schema_stage'"
                ).fetchone() == ("foundation",)
                assert connection.execute(
                    "SELECT count(*) FROM _sqlx_migrations WHERE success=1"
                ).fetchone() == (6,)
        finally:
            lifecycle("stop")
        assert not (ROOT / "data/processes.json").exists(), "Stop left state"
        lifecycle("check", success=False)
    print(
        "Windows smoke checks passed: failure cleanup, endpoints, proxy, CORS, auth, SQLite, stop."
    )


if __name__ == "__main__":
    main()
