# Security Policy

## Supported Versions

| Version | Supported |
| --- | --- |
| 0.1.x | ✅ |

## Reporting a Vulnerability

Please **do not** open a public issue for security vulnerabilities.

Report vulnerabilities privately using GitHub's
[Security Advisories](https://github.com/udyan-upal/glade/security/advisories/new)
feature. Include:

- A description of the issue and its impact
- Steps to reproduce or a proof of concept
- Affected version, OS, and terminal

You can expect an initial response within a few days. We will work with you on a
fix and coordinate disclosure before any public announcement.

## Scope

glade is a local terminal UI. It reads files and runs the user's installed
`git` binary, and the editor writes files only when the user explicitly clicks
**Save**. Reports about command injection, path traversal, unsafe file writes,
or terminal escape sequence issues are in scope.
