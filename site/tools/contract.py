"""Turns content/contract.json (the requests and responses the page quotes) into HTML.

Each renderer returns the inside of one `<!-- contract:NAME -->` block in read.html.
"""

import re

from highlight import escape, highlight

_CODE = re.compile(r"`([^`]+)`")


def inline(text: str) -> str:
    """Escapes text and turns `backticks` into <code>."""
    return _CODE.sub(lambda m: f"<code>{m[1]}</code>", escape(text))


def _pre(code: str, language: str, part: str) -> str:
    return f'<pre class="{part}"><code tabindex="0" class="language-{language}">{highlight(code, language)}</code></pre>'


def _side(name: str, side: dict, doc_block) -> str:
    answer = side["answer"]
    if isinstance(answer, dict):
        answer = doc_block(answer["doc"], answer["has"])
    note = f"\n            <p>{inline(side['note'])}</p>" if "note" in side else ""
    return (
        '<div class="side">\n'
        f'            <p class="who">{name}</p>\n'
        f'            {_pre(side["ask"], "request", "ask")}\n'
        f'            {_pre(answer, "json", "answer")}{note}\n'
        "          </div>"
    )


def scenarios(contract: dict, doc_block) -> str:
    items = []
    for scenario in contract["scenarios"]:
        note = f"\n          <p>{inline(scenario['note'])}</p>" if "note" in scenario else ""
        items.append(
            '        <li class="scenario">\n'
            f"          <h4>{inline(scenario['title'])}</h4>\n"
            f"          {_side('Endpoint', scenario['http'], doc_block)}\n"
            f"          {_side('MCP tool', scenario['mcp'], doc_block)}{note}\n"
            "        </li>"
        )
    return "\n" + "\n".join(items) + "\n      "


def _rows(rows: list, header_column: bool) -> str:
    lines = []
    for row in rows:
        cells = [
            f'<th scope="row">{inline(cell)}</th>' if header_column and i == 0 else f"<td>{inline(cell)}</td>"
            for i, cell in enumerate(row)
        ]
        lines.append(f"        <tr>{''.join(cells)}</tr>")
    return "\n" + "\n".join(lines) + "\n      "


def endpoints(contract: dict, _doc_block) -> str:
    return _rows(contract["endpoints"]["rows"], header_column=False)


def custom(contract: dict, _doc_block) -> str:
    return _rows(contract["custom"]["rows"], header_column=True)


RENDERERS = {"scenarios": scenarios, "endpoints": endpoints, "custom": custom}


def fill(page: str, contract: dict, doc_block) -> str:
    """Replaces the inside of every <!-- contract:NAME --> .. <!-- /contract:NAME --> block."""

    def replace(match: re.Match) -> str:
        return match[1] + RENDERERS[match[2]](contract, doc_block) + match[3]

    return re.sub(r"(<!-- contract:([a-z-]+) -->).*?(<!-- /contract:\2 -->)", replace, page, flags=re.S)
