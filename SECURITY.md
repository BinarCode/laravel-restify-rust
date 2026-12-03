# Security policy

## Reporting a vulnerability

Please report a vulnerability privately, through GitHub's form for this repository:
<https://github.com/BinarCode/laravel-restify-rust/security/advisories/new>

Don't open a public issue or discussion about it. Say what an attacker can do, and how to reproduce it: the repository, the request, and the answer. The maintainers reply in the advisory, fix the problem there, and publish the advisory with the release that fixes it.

Restify decides who may read and write data, so these count as vulnerabilities: a request or an MCP tool call that reaches a record, a field or an action its repository's `authorize` method or field rules don't allow; a client writing a column that no input struct declares; a way around the Sanctum token checks.

## Supported versions

Only the latest release gets security fixes.
