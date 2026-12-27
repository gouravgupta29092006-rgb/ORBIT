# Data flow

## Implemented foundation

The web app requests core and AI status through the local Vite proxy. The core checks its SQLite connection for health. The AI service checks the optional local model only when configured. No market or execution data flows exist yet.

## Target flow

The intended flow is market providers -> normalization -> quantitative features -> regime detection -> opportunity scanning -> research -> strategy and statistical validation -> allocation -> deterministic risk enforcement -> authorized execution -> fill verification -> positions -> treasury reconciliation -> analytics.

Each stage must preserve source timestamps and reject stale or malformed inputs where relevant. Research is advisory. Execution and reconciliation are future capabilities. Paper and live execution must remain isolated. ORBIT-001 only exposes service and system status.
