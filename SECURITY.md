# Security policy

## Reporting a vulnerability

Please do not report exploitable vulnerabilities in a public issue. Use GitHub's private vulnerability reporting for this repository when it is enabled. If it is unavailable, contact the repository owner privately through GitHub to arrange a secure reporting channel.

Reports are most useful when they include the affected version, reproduction steps, impact, and any suggested mitigation. Please allow maintainers time to investigate and coordinate a fix before public disclosure.

## Dependency checks

The project runs `cargo audit` on dependency changes and weekly. Run `cargo audit` locally before submitting dependency updates.
