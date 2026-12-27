"""Windows development lifecycle for ORBIT. Run via the .bat wrappers."""

import ctypes
import json
import os
import shutil
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "data"
STATE = DATA / "processes.json"
PYTHON = ROOT / "services/ai-python/.venv/Scripts/python.exe"
WEB = ROOT / "apps/web"
LOCAL_CARGO = ROOT / ".toolchain/cargo/bin/cargo.exe"
ENV = os.environ.copy()
ENV.pop("ORBIT_API_TOKEN", None)
if LOCAL_CARGO.exists():
    ENV["CARGO_HOME"] = str(ROOT / ".toolchain/cargo")
    ENV["RUSTUP_HOME"] = str(ROOT / ".toolchain/rustup")
    linker_config = ROOT / ".toolchain/gnu-linker-dir"
    if linker_config.exists():
        ENV["RUSTUP_TOOLCHAIN"] = "stable-x86_64-pc-windows-gnu"
        ENV["PATH"] = (
            linker_config.read_text(encoding="utf-8").strip() + os.pathsep + ENV["PATH"]
        )
CARGO = str(LOCAL_CARGO) if LOCAL_CARGO.exists() else "cargo"
NPM = shutil.which("npm.cmd") or "npm.cmd"
HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def run(args: list[str], cwd: Path = ROOT) -> None:
    subprocess.run(args, cwd=cwd, env=ENV, check=True)


def require_environment() -> None:
    if os.name != "nt":
        raise RuntimeError("The lifecycle scripts currently target Windows.")
    for program in [CARGO, NPM, "node"]:
        if not shutil.which(program) and not Path(program).exists():
            raise RuntimeError(f"Missing prerequisite: {program}")


def setup() -> None:
    require_environment()
    if any(process_birth(e["pid"]) == e["birth"] for e in read_state()):
        raise RuntimeError("ORBIT is running. Run stop.bat before setup.")
    if not PYTHON.exists():
        run([sys.executable, "-m", "venv", str(PYTHON.parents[1])])
    run(
        [
            str(PYTHON),
            "-m",
            "pip",
            "install",
            "-r",
            "services/ai-python/requirements-dev.lock",
        ]
    )
    run([str(PYTHON), "-m", "pip", "install", "--no-deps", "-e", "services/ai-python"])
    run([NPM, "ci"], WEB)
    run([CARGO, "build", "--locked", "--workspace"])


def tests() -> None:
    require_environment()
    run([CARGO, "fmt", "--all", "--", "--check"])
    run(
        [
            CARGO,
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ]
    )
    run([CARGO, "test", "--locked", "--workspace"])
    run([str(PYTHON), "-m", "ruff", "check", "services/ai-python"])
    run([str(PYTHON), "-m", "ruff", "format", "--check", "services/ai-python"])
    run([str(PYTHON), "-m", "ruff", "check", "scripts"])
    run([str(PYTHON), "-m", "ruff", "format", "--check", "scripts"])
    run([str(PYTHON), "-m", "pytest", "services/ai-python/tests"])
    run([str(PYTHON), "-m", "unittest", "discover", "-s", "scripts/tests"])
    for task in ["typecheck", "lint", "test", "build"]:
        run([NPM, "run", task], WEB)


def process_birth(pid: int) -> int | None:
    # Compare Windows creation timestamps before terminating any recorded PID.
    from ctypes import wintypes

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.GetProcessTimes.argtypes = [wintypes.HANDLE] + [
        ctypes.POINTER(wintypes.FILETIME)
    ] * 4
    kernel.GetProcessTimes.restype = wintypes.BOOL
    kernel.GetExitCodeProcess.argtypes = [
        wintypes.HANDLE,
        ctypes.POINTER(wintypes.DWORD),
    ]
    kernel.GetExitCodeProcess.restype = wintypes.BOOL
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    handle = kernel.OpenProcess(0x1000, False, pid)
    if not handle:
        return None
    try:
        exit_code = wintypes.DWORD()
        if (
            not kernel.GetExitCodeProcess(handle, ctypes.byref(exit_code))
            or exit_code.value != 259
        ):
            return None
        times = [wintypes.FILETIME() for _ in range(4)]
        if not kernel.GetProcessTimes(handle, *(ctypes.byref(t) for t in times)):
            return None
        return (times[0].dwHighDateTime << 32) | times[0].dwLowDateTime
    finally:
        kernel.CloseHandle(handle)


def read_state() -> list[dict]:
    return json.loads(STATE.read_text(encoding="utf-8")) if STATE.exists() else []


def write_state(entries: list[dict]) -> None:
    if not entries:
        STATE.unlink(missing_ok=True)
        return
    temporary = STATE.with_suffix(".tmp")
    temporary.write_text(json.dumps(entries), encoding="utf-8")
    temporary.replace(STATE)


def stop_entries(entries: list[dict]) -> list[dict]:
    remaining = []
    for entry in reversed(entries):
        if process_birth(entry["pid"]) == entry["birth"]:
            try:
                subprocess.run(
                    ["taskkill", "/PID", str(entry["pid"]), "/T", "/F"], check=False
                )
            except OSError:
                pass
            deadline = time.monotonic() + 3
            while (
                process_birth(entry["pid"]) == entry["birth"]
                and time.monotonic() < deadline
            ):
                time.sleep(0.05)
            if process_birth(entry["pid"]) == entry["birth"]:
                remaining.append(entry)
    return list(reversed(remaining))


def stop() -> None:
    remaining = stop_entries(read_state())
    write_state(remaining)
    if remaining:
        raise RuntimeError(
            "Some recorded processes could not be stopped. State retained."
        )


def check(quiet: bool = False) -> bool:
    ok = True
    entries = {entry["name"]: entry for entry in read_state()}
    for name, url in [
        ("core", "http://127.0.0.1:8080/api/v1/health"),
        ("ai", "http://127.0.0.1:8000/health"),
        ("web", "http://127.0.0.1:5173/"),
    ]:
        entry = entries.get(name)
        healthy = bool(entry and process_birth(entry["pid"]) == entry["birth"])
        if healthy:
            try:
                with HTTP.open(url, timeout=2) as response:
                    healthy = response.status == 200
            except (OSError, urllib.error.URLError):
                healthy = False
        if not quiet:
            print(f"{name}: {'online' if healthy else 'unavailable'}", flush=True)
        ok = ok and healthy
    return ok


def start() -> None:
    require_environment()
    if any(process_birth(e["pid"]) == e["birth"] for e in read_state()):
        raise RuntimeError("ORBIT processes are already recorded. Run stop.bat first.")
    executable = ROOT / "target/debug/orbit-core.exe"
    vite = WEB / "node_modules/vite/bin/vite.js"
    if not all(p.exists() for p in [executable, PYTHON, vite]):
        raise RuntimeError("Run scripts/setup.bat first.")
    for port in [8080, 8000, 5173]:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", port))
    DATA.mkdir(exist_ok=True)
    logs = DATA / "logs"
    logs.mkdir(exist_ok=True)
    entries = []
    commands = [
        ("core", [str(executable)], ROOT),
        (
            "ai",
            [
                str(PYTHON),
                "-m",
                "uvicorn",
                "orbit_ai.main:app",
                "--host",
                "127.0.0.1",
                "--port",
                "8000",
                "--no-access-log",
            ],
            ROOT,
        ),
        ("web", ["node", str(vite), "--host", "127.0.0.1"], WEB),
    ]
    try:
        for name, command, cwd in commands:
            with (logs / f"{name}.log").open("ab") as log:
                child_env = ENV.copy()
                if name == "core" and "ORBIT_API_TOKEN" in os.environ:
                    child_env["ORBIT_API_TOKEN"] = os.environ["ORBIT_API_TOKEN"]
                flags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0) | getattr(
                    subprocess, "CREATE_NO_WINDOW", 0
                )
                proc = subprocess.Popen(
                    command,
                    cwd=cwd,
                    env=child_env,
                    stdout=log,
                    stderr=subprocess.STDOUT,
                    creationflags=flags,
                )
            birth = process_birth(proc.pid)
            if birth is None:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait()
                raise RuntimeError(f"{name} exited during startup. See {logs}.")
            entries.append({"pid": proc.pid, "birth": birth, "name": name})
            write_state(entries)
        for _ in range(20):
            if any(process_birth(e["pid"]) != e["birth"] for e in entries):
                raise RuntimeError(f"A service exited. See {logs}.")
            if check(quiet=True):
                print("Open http://127.0.0.1:5173")
                return
            time.sleep(1)
        raise RuntimeError(f"Startup timed out. See {logs}.")
    except BaseException:
        remaining = stop_entries(entries)
        if remaining:
            print(
                f"Startup cleanup incomplete for PIDs: {[e['pid'] for e in remaining]}",
                file=sys.stderr,
            )
        write_state(remaining)
        raise


if __name__ == "__main__":
    actions = {
        "setup": setup,
        "start": start,
        "stop": stop,
        "test": tests,
        "check": check,
    }
    try:
        if len(sys.argv) != 2 or sys.argv[1] not in actions:
            raise RuntimeError("Expected setup, start, stop, test or check.")
        if os.name != "nt":
            raise RuntimeError("Use these scripts on Windows.")
        result = actions[sys.argv[1]]()
        sys.exit(1 if result is False else 0)
    except (RuntimeError, OSError, subprocess.CalledProcessError, ValueError) as error:
        print(f"ORBIT: {error}", file=sys.stderr)
        sys.exit(1)
