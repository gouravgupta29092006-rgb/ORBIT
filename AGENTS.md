# ORBIT engineering instructions

## Context and scope

Read PROJECT_STATUS.md and the relevant milestone before changing code. Follow the locked architecture in docs/DECISIONS and the system architecture. Ask for approval before changing a locked decision or starting a new milestone.

## Responsibilities

- apps/web will own the React/TypeScript interface and presentation only.
- services/core-rust will own deterministic calculations, risk and execution authority.
- services/ai-python will own structured research and the optional local model provider.
- database/migrations will contain versioned SQLite migrations.
- docs will describe implemented behavior and clearly label plans.

The foundation paths are implemented. Check PROJECT_STATUS.md for capability boundaries.

## Standards

Preserve working code. Use typed interfaces, explicit error handling, strict TypeScript, validated Python models and decimal arithmetic for authoritative financial values. Keep secrets out of logs, prompts and Git. Bind services to loopback by default. AI cannot authorize trades, alter limits, sign transactions or initiate withdrawals. Never store primary wallet keys.

## Workflow

Inspect relevant files and the working tree, define the smallest coherent change, implement with tests, run affected checks, review security and update status and documentation. Run full milestone quality gates before reporting completion. Report failed or unavailable checks honestly. Stop for review at the milestone boundary. Do not push without explicit authorization.

## Commands

Use scripts/setup.bat, scripts/start.bat, scripts/stop.bat, scripts/test.bat and scripts/check.bat on Windows. README.md documents prerequisites. Rust gates are cargo fmt --check, cargo clippy and cargo test. Python gates include pytest and ruff check. Frontend gates include type checking, lint, component tests and production build.

## Efficient work

Use targeted searches, reuse existing components and avoid unrelated rewrites or dependencies. Update PROJECT_STATUS.md and the relevant milestone at handoff. Record changes, checks, limitations and the next action.
