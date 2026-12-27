# Contributing

Use stable Rust with rustfmt and Clippy, Python 3.11+, and Node.js 22.13+ or 24 LTS. Windows setup and test instructions are in [README.md](README.md).

## Workflow

1. Read [PROJECT_STATUS.md](PROJECT_STATUS.md), [AGENTS.md](AGENTS.md) and the relevant milestone and architecture decisions.
2. Create a focused branch such as `fix/candle-validation` or `docs/setup`.
3. Make a small change with tests. Use conventional commit messages such as `fix(market): validate timestamps`.
4. Run `scripts\test.bat` on Windows. For isolated lifecycle checks, stop ORBIT and run `python scripts/tests/smoke_windows.py`.
5. Open a pull request describing the change, checks, limitations and related milestone. Address review and keep the branch current.

Keep financial calculations decimal-safe and deterministic. Preserve migration history. Never commit credentials, databases, logs or machine-specific configuration. Obtain approval before starting a new milestone or changing a locked architectural decision. Do not add live execution or wallet authority without explicit approval.
