# ORBIT-001 Application foundation

Status verified on Windows with the local GNU Rust toolchain. Awaiting user review.

## Confirmed

- Axum starts, serves all four endpoints and applies the embedded SQLite migration. A closed pool returns 503 from health.
- FastAPI starts and serves all three status endpoints. The unconfigured model state works without Ollama.
- Vite serves the React app and proxies core and AI status requests. Component tests cover the command centre, planned pages, agent roles and malformed responses.
- Windows setup, start, check, stop and test wrappers ran. Duplicate start and setup while running are rejected.
- A deliberately invalid AI provider configuration caused startup failure and cleanup. The smoke test also checked a fresh temporary SQLite database, HTTP endpoints, proxy responses, CORS and config authentication.

## Corrections

- Health checks now require a matching recorded process identity. Cleanup retains records on failure, waits for termination and checks process exit status. Startup cleans up from its in-memory list if a state write fails.
- Setup refuses to modify dependencies while managed services run. The API token is passed only to the core child. Request query strings are excluded from core request spans and script-launched Uvicorn access logging is disabled.
- The dashboard checks core health and validates service responses. Vite cross-origin access is disabled.

## Commands and results

Run from the repository root. The scripts use the workspace-local GNU toolchain on this machine.

    cmd /c scripts\setup.bat
    cmd /c scripts\test.bat
    python scripts/tests/smoke_windows.py
    cmd /c scripts\start.bat
    cmd /c scripts\check.bat
    cmd /c scripts\stop.bat
    & services/ai-python/.venv/Scripts/python.exe -m pip check
    npm.cmd --prefix apps/web audit

Setup passed after stopping an existing ORBIT session. The test wrapper passed Rust fmt, Clippy and 4 API tests, Ruff checks and formatting, 2 Python API tests, 4 lifecycle unit tests, TypeScript, ESLint, 4 component tests and the Vite production build. The smoke test passed after the process cleanup and test database handle fixes. pip check passed and npm audit reported zero vulnerabilities. Start and check passed, and stop was exercised by the smoke test and wrapper. A second start and setup while running were rejected as intended.

Additional local Python HTTP probes confirmed external CORS rejection on ports 8080, 8000 and 5173, no query marker in core or AI logs, and rejection of a non-loopback core bind.

## Failures observed

The first setup attempt failed with EPERM because a running Vite process held esbuild.exe open. After stopping the recorded session, setup succeeded. Windows termination initially left a stale process record; the exit-status check corrected it. The smoke test initially retained its SQLite connection during temporary-directory cleanup; it now closes the connection explicitly. A Ruff formatting check failed during edits and passed after formatting.

## Limitations

No market feeds, execution, wallet integration, financial accounting or active AI orchestration exist. Rust and Python are reached independently through the web proxy; direct core-to-AI orchestration is planned. The live Ollama model path was not tested. The MSVC linker was unavailable and was not tested. No graphical browser interaction or accessibility audit was performed.

The lifecycle script checks services at startup and on demand. It does not continuously supervise or restart them. Stop uses taskkill and is forceful. Authentication protects the config endpoint only. Public status endpoints remain accessible to local processes. Logs append without rotation. Windows process identity checks reduce PID reuse risk but cannot eliminate every race.

## Next milestone

ORBIT-002 remains subject to user approval.
