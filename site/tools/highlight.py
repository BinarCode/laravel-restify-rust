"""Colours code at build time, so samples are coloured without JavaScript.

There are six kinds of token, each drawn from the site's palette in site.css:
k (keyword), s (string), p (property name), c (comment or quiet text), m (marker: an
HTTP method, a status code, a command or a tool name), and a (attribute or macro).
"""

from __future__ import annotations

import html
import re

STRING = r'"(?:\\.|[^"\\\n])*"'
KEYWORDS = r"\b(?:use|pub|struct|impl|fn|async|await|let|mut|match|const|type|for|return|if|else|where|self|Self|in)\b"
LITERALS = r"\b(?:true|false|null)\b"

RULES = {
    "rust": [("c", r"//[^\n]*"), ("s", STRING), ("a", r"#\[.*\]"), ("a", r"\b[a-z_]+!"), ("k", KEYWORDS)],
    "json": [("m", r"^\d{3}\b"), ("p", STRING + r"(?=\s*:)"), ("s", STRING), ("k", LITERALS)],
    "shell": [("m", r"^[a-z]+\b"), ("c", r"(?<=\s)--?[a-z][\w-]*"), ("s", STRING)],
    # A request line: an HTTP method and path, or an MCP tool name and its arguments.
    "request": [
        ("m", r"^(?:GET|POST|PUT|PATCH|DELETE)\b|^[a-z]+(?:-[a-z]+)+(?=\s)"),
        ("c", r"^Authorization:.*$|\(.*\)$"),
        ("p", STRING + r"(?=\s*:)"),
        ("s", STRING),
        ("k", LITERALS),
    ],
}

_PATTERNS = {
    language: re.compile("|".join(f"(?P<{kind}{i}>{rule})" for i, (kind, rule) in enumerate(rules)), re.M)
    for language, rules in RULES.items()
}


def escape(text: str, quote: bool = False) -> str:
    return html.escape(text, quote=quote)


def highlight(code: str, language: str | None) -> str:
    """Returns `code` as escaped HTML, with <span class="t-KIND"> around each token."""
    pattern = _PATTERNS.get(language or "")
    if pattern is None:
        return escape(code)
    parts, last = [], 0
    for match in pattern.finditer(code):
        kind = match.lastgroup.rstrip("0123456789")
        parts.append(escape(code[last : match.start()]))
        parts.append(f'<span class="t-{kind}">{escape(match[0])}</span>')
        last = match.end()
    parts.append(escape(code[last:]))
    return "".join(parts)
