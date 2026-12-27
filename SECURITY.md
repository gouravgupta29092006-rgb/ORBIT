# Security policy

## Reporting

Use the repository’s **Security → Report a vulnerability** private reporting form when available. If it is unavailable, contact the maintainer through their GitHub profile to arrange a private channel. Avoid posting exploit details or credentials in public issues.

## Handling

Describe the affected component, reproduction steps and impact. Allow time for investigation and remediation before public disclosure. Never include real credentials or wallet recovery material in a report.

## Local security

ORBIT is intended for a trusted loopback environment. The optional API bearer token protects configuration and simulation creation. Keep it in the process environment and rotate it if exposed. CORS is not authentication. Do not expose services to the public internet.

Never store exchange secrets, private wallet keys or seed phrases in the repository, logs, prompts or SQLite. Live trading and wallet execution are unavailable. See [security architecture](docs/SECURITY_ARCHITECTURE.md).
