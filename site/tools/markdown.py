"""Turns a guide's Markdown into HTML, for the pages under docs/.

It knows only what the guides use: headings, paragraphs, fenced code, tables, lists (nested by
indentation), quotes, and inside a line: code, bold, emphasis and links. Links to another guide's
.md file point to its .html page, and links to the guides' index point to the folder.

A code sample is a <pre> whose <code> names its language, which is all site.css needs to draw it
as a window. A heading carries a link to itself. A table sits in a box that scrolls sideways.
"""

from __future__ import annotations

import re

from highlight import escape, highlight

_INLINE = re.compile(r"`([^`]+)`|\*\*(.+?)\*\*|\*([^*\s][^*]*)\*|\[([^\]]+)\]\(([^)]+)\)")
_ITEM = re.compile(r"^(\s*)(-|\d+\.) (.*)$")
# What a fence's language is coloured as. One that highlight.py has no rules for is left plain.
_LANGUAGES = {"": "request", "bash": "shell"}


def slug(heading: str) -> str:
    """The id of a heading, made the way GitHub makes it, so the guides' own links work."""
    text = re.sub(r"[`*]", "", heading).lower()
    return re.sub(r"\s", "-", re.sub(r"[^\w\s-]", "", text))


def inline(text: str) -> str:
    def replace(match: re.Match) -> str:
        code, bold, emphasis, label, target = match.groups()
        if code is not None:
            # Short code stays in one piece: a line never breaks after the "?" of "?sort=title".
            return f'<code class="whole">{escape(code)}</code>' if len(code) <= 26 else f"<code>{escape(code)}</code>"
        if bold is not None:
            return f"<strong>{inline(bold)}</strong>"
        if emphasis is not None:
            return f"<em>{inline(emphasis)}</em>"
        href = re.sub(r"^documentation\.html", "./", re.sub(r"^([a-z-]+)\.md", r"\1.html", target))
        return f'<a href="{escape(href)}">{inline(label)}</a>'

    parts, last = [], 0
    for match in _INLINE.finditer(text):
        parts.append(escape(text[last : match.start()]) + replace(match))
        last = match.end()
    return "".join(parts) + escape(text[last:])


def _cells(row: str) -> list[str]:
    # A pipe inside a cell is written \| in the guides.
    return [cell.strip().replace("\\|", "|") for cell in re.split(r"(?<!\\)\|", row.strip().strip("|"))]


def _table(rows: list[str]) -> str:
    head = "".join(f'<th scope="col">{inline(cell)}</th>' for cell in _cells(rows[0]))
    body = "".join("<tr>" + "".join(f"<td>{inline(cell)}</td>" for cell in _cells(row)) + "</tr>\n" for row in rows[2:])
    return f'<div class="scroll" tabindex="0" role="region" aria-label="Table"><table>\n<thead><tr>{head}</tr></thead>\n<tbody>\n{body}</tbody>\n</table></div>'


def _list(lines: list[str]) -> str:
    """A list, with deeper-indented items as lists inside the item before them."""
    out: list[str] = []
    open_lists: list[tuple[int, str]] = []
    for line in lines:
        indent, marker, text = _ITEM.match(line).groups()
        depth, tag = len(indent), "ul" if marker == "-" else "ol"
        while open_lists and open_lists[-1][0] > depth:
            out.append(f"</li></{open_lists.pop()[1]}>")
        if open_lists and open_lists[-1][0] == depth:
            out.append("</li>")
        else:
            open_lists.append((depth, tag))
            out.append(f"<{tag}>")
        out.append(f"<li>{inline(text)}")
    while open_lists:
        out.append(f"</li></{open_lists.pop()[1]}>")
    return "\n".join(out)


def plain(text: str) -> str:
    """A line of Markdown as the words a reader sees."""
    return re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", re.sub(r"[`*]", "", text))


def to_html(markdown: str, headings: list | None = None) -> str:
    """The Markdown as HTML. Each heading is added to `headings` as (level, id, words)."""
    lines = markdown.splitlines()
    out: list[str] = []
    used: dict[str, int] = {}
    i = 0
    while i < len(lines):
        line = lines[i]
        # An empty line, or a named anchor: every heading already has an id.
        if not line.strip() or re.fullmatch(r'<a name="[^"]*"></a>', line.strip()):
            i += 1
        elif fence := re.match(r"^(\s*)```(\w*)$", line):
            end = next(j for j in range(i + 1, len(lines)) if lines[j].strip() == "```")
            code = "\n".join(text[len(fence[1]) :] for text in lines[i + 1 : end])
            language = _LANGUAGES.get(fence[2], fence[2])
            out.append(f'<pre><code tabindex="0" class="language-{language}">{highlight(code, language)}</code></pre>')
            i = end + 1
        elif heading := re.match(r"^(#{1,4}) (.*)$", line):
            level, words = len(heading[1]), plain(heading[2])
            # A second heading with the same words gets -1, as GitHub numbers them.
            name = slug(heading[2])
            used[name] = used.get(name, -1) + 1
            anchor = f"{name}-{used[name]}" if used[name] else name
            if headings is not None:
                headings.append((level, anchor, words))
            link = f'<a class="anchor" href="#{anchor}" aria-label="Link to {escape(words, quote=True)}">#</a>'
            out.append(f'<h{level} id="{anchor}">{inline(heading[2])} {link}</h{level}>')
            i += 1
        elif line.startswith("|"):
            end = next((j for j in range(i, len(lines)) if not lines[j].startswith("|")), len(lines))
            out.append(_table(lines[i:end]))
            i = end
        elif _ITEM.match(line):
            end = next((j for j in range(i, len(lines)) if not _ITEM.match(lines[j])), len(lines))
            out.append(_list(lines[i:end]))
            i = end
        elif line.startswith(">"):
            out.append(f"<blockquote><p>{inline(line.lstrip('> '))}</p></blockquote>")
            i += 1
        else:
            end = next(
                (j for j in range(i, len(lines)) if not lines[j].strip() or re.match(r"^(\s*```|#{1,4} |\||\s*(-|\d+\.) |>)", lines[j])),
                len(lines),
            )
            end = max(end, i + 1)
            out.append(f"<p>{inline(' '.join(text.strip() for text in lines[i:end]))}</p>")
            i = end
    return "\n".join(out)
