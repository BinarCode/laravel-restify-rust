"""The pages under docs/: one per guide, the map of them all, and the index the filter searches.

Every page has the site's bar and footer. A guide's page adds the list of all guides on the left
(a drawer in a narrow window), the guide's own headings on the right, and the guides before and
after it at the bottom. The look is site.css; what moves is js/site.js and js/docs.js.
"""

from __future__ import annotations

import json
import re
from pathlib import Path

from highlight import escape
from markdown import inline, plain, to_html

# The shelves of the map, in reading order: a name, a line about it, and its guides. A guide no
# shelf names goes on DEFAULT_GROUP, so a new guide is on the site before anyone sorts it.
GROUPS = [
    ("Start here", "What Restify is, and a first model served.", ["overview", "installation", "repositories"]),
    ("Building", "What a repository declares, and what clients may do with it.", ["fields", "filtering", "relationships", "writing", "actions", "authorization", "authentication", "soft-deletes", "bulk"]),
    ("Agents and tooling", "The tools AI agents get, the OpenAPI document, and tests.", ["mcp", "openapi", "testing"]),
    ("Migrating from PHP", "Move a Restify for PHP application, and keep its tokens working.", ["migrating-from-php", "sanctum"]),
    ("Reference", "Facts to look up.", ["reference", "troubleshooting"]),
]
DEFAULT_GROUP = "Building"

_HEAD = """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} · Restify for Laravel for Rust</title>
<meta name="description" content="{description}">
<link rel="canonical" href="{origin}/docs/{address}">
<meta name="robots" content="index, follow">
<meta property="og:type" content="article">
<meta property="og:site_name" content="Restify for Laravel for Rust">
<meta property="og:title" content="{title} · Restify for Laravel for Rust">
<meta property="og:description" content="{description}">
<meta property="og:url" content="{origin}/docs/{address}">
<meta property="og:image" content="{origin}/og.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta name="twitter:card" content="summary_large_image">
<script type="application/ld+json">{structured}</script>
<meta name="color-scheme" content="dark">
<meta name="theme-color" content="#070605">
<link rel="icon" href="../favicon.svg" type="image/svg+xml">
<link rel="alternate" href="{markdown}" type="text/markdown" title="This page as Markdown">
<script>document.documentElement.classList.add('js');</script>
<link rel="stylesheet" href="../base.css">
<link rel="stylesheet" href="../site.css">
<script type="module" src="../js/site.js"></script>
<script type="module" src="../js/docs.js"></script>
</head>
<body>
<a class="skip" href="#content">Skip to the text</a>
<header class="corner">
  <a class="mark" href="../">Restify <span>for Laravel for Rust</span></a>
  <nav aria-label="Site">
    <a href="../?film">The film</a>
    <a href="../read.html">Read</a>
    <a href="./" aria-current="page">Docs</a>
  </nav>
</header>
"""

_FOOT = """<footer class="foot">
  <a class="mark" href="../">Restify <span>for Laravel for Rust</span></a>
  <p>These guides ship inside the <code>laravel-restify</code> crate, so they match the version an application has installed.</p>
  <nav aria-label="More"><a href="../?film">Watch the film</a> <a href="../read.html">Read</a> <a href="./">The guides</a> <a href="../llms.txt">llms.txt</a> <a href="../llms-full.txt">llms-full.txt</a></nav>
</footer>
</body>
</html>
"""

_SEARCH = """<div class="search js-only" data-search="search.json">
      <input type="search" placeholder="Filter guides and headings" aria-label="Filter the guides and their headings" autocomplete="off" spellcheck="false">
      <kbd aria-hidden="true">/</kbd>
      <ol class="results" aria-live="polite"></ol>
    </div>"""

_GUIDE = """<div class="shell">
  <button class="drawer-open" type="button" aria-controls="guides" aria-expanded="false">Guides <span>/ {title}</span></button>
  <aside class="rail" id="guides" aria-label="Guides">
    <button class="rail-close" type="button">Close</button>
    <a class="home" href="./">The guides</a>
    {search}
    <nav class="rail-nav" aria-label="All guides">
{shelves}
    </nav>
  </aside>
  <main id="content" class="article">
    <header>
      <p class="crumb"><a href="./">Docs</a> / <b>{group}</b></p>
      <h1>{heading}</h1>
      <p class="lede">{summary}</p>
    </header>
{contents}    <div class="prose">
{body}
    </div>
    <nav class="pager" aria-label="The guide before and the guide after">
      {pager}
    </nav>
  </main>
</div>
<div class="scrim"></div>
"""

_MAP = """<main id="content" class="opening">
  <img class="hero-art" src="../scenes/guides.svg" alt="" width="320" height="200">
  <div class="docs-hero">
    <p class="kicker">The guides</p>
    <h1>{heading}</h1>
{opening}
    {search}
  </div>
  <div class="map">
{shelves}
  </div>
  <div class="map-more">
    <div class="prose">
{more}
    </div>
  </div>
</main>
"""


def _sentence(markdown: str) -> str:
    """A guide's summary as a sentence of plain words, for a description or the filter."""
    words = plain(markdown)
    return words[:1].upper() + words[1:]


def shelve(guides: list[tuple[str, str, str]]) -> list[dict]:
    """The guides as shelves: [{name, about, guides: [{name, title, summary}]}], in reading order."""
    by_name = {file[:-3]: {"name": file[:-3], "title": title, "summary": summary} for title, file, summary in guides}
    shelves = [{"name": name, "about": about, "guides": [by_name.pop(guide) for guide in names if guide in by_name]} for name, about, names in GROUPS]
    next(shelf for shelf in shelves if shelf["name"] == DEFAULT_GROUP)["guides"] += by_name.values()
    return shelves


def _side(shelves: list[dict], current: str) -> str:
    out = []
    for shelf in shelves:
        out.append(f'      <h2>{shelf["name"]}</h2>\n      <ul>')
        for guide in shelf["guides"]:
            here = ' aria-current="page"' if guide["name"] == current else ""
            out.append(f'        <li><a href="{guide["name"]}.html"{here}>{escape(guide["title"])}</a></li>')
        out.append("      </ul>")
    return "\n".join(out)


def _contents(headings: list) -> str:
    """The guide's own headings, second and third level, as the list beside the text."""
    items = "".join(
        f'\n        <li{" class=" + chr(34) + "sub" + chr(34) if level == 3 else ""}><a href="#{anchor}">{escape(words)}</a></li>'
        for level, anchor, words in headings
        if level in (2, 3)
    )
    if not items:
        return ""
    return f'    <nav class="toc" aria-label="On this page" data-spy>\n      <h2>On this page</h2>\n      <ul>{items}\n      </ul>\n    </nav>\n'


def _pager(before: dict | None, after: dict | None) -> str:
    links = []
    if before:
        links.append(f'<a class="prev" href="{before["name"]}.html" rel="prev"><small>Previous</small><b>{escape(before["title"])}</b></a>')
    if after:
        links.append(f'<a class="next" href="{after["name"]}.html" rel="next"><small>Next</small><b>{escape(after["title"])}</b></a>')
    return "\n      ".join(links)


def _head(origin: str, title: str, description: str, address: str, markdown: str) -> str:
    return _HEAD.format(
        origin=origin,
        title=escape(title),
        description=escape(description, quote=True),
        address=address,
        markdown=markdown,
        structured=_structured(origin, title, description, address),
    )


def _structured(origin: str, title: str, description: str, address: str) -> str:
    """What a search engine or an AI assistant reads about a guide: what it is, and where it sits in the site."""
    trail = [("Restify for Laravel for Rust", f"{origin}/"), ("The guides", f"{origin}/docs/")]
    if address:
        trail.append((title, f"{origin}/docs/{address}"))
    graph = [
        {
            "@type": "TechArticle",
            "headline": title,
            "description": description,
            "url": f"{origin}/docs/{address}",
            "inLanguage": "en",
            "image": f"{origin}/og.png",
            "isPartOf": {"@id": f"{origin}/#crate"},
            "publisher": {"@id": f"{origin}/#binarcode"},
        },
        {
            "@type": "BreadcrumbList",
            "itemListElement": [
                {"@type": "ListItem", "position": place, "name": name, "item": url}
                for place, (name, url) in enumerate(trail, start=1)
            ],
        },
    ]
    return json.dumps({"@context": "https://schema.org", "@graph": graph}, ensure_ascii=False).replace("</", "<\\/")


def _split(markdown: str) -> tuple[str, str]:
    """A guide's heading, and its text without the heading and without the list of its own
    sections under it: the page shows that list beside the text."""
    heading = re.search(r"^# (.+)$", markdown, re.M)
    rest = markdown[heading.end() :]
    rest = re.sub(r"\A\s*(?:[ \t]*- \[[^\]]+\]\(#[^)]+\)\n)+", "\n", rest)
    return heading[1], rest


def write(target: Path, origin: str, guides: list[tuple[str, str, str]], index_markdown: str) -> None:
    """Writes every guide of `guides` (its .md is already in `target`), index.html and search.json."""
    shelves = shelve(guides)
    order = [guide for shelf in shelves for guide in shelf["guides"]]
    search = []
    for place, guide in enumerate(order):
        shelf = next(shelf for shelf in shelves if guide in shelf["guides"])
        heading, text = _split((target / f'{guide["name"]}.md').read_text())
        headings: list = []
        body = to_html(text, headings)
        page = _head(origin, guide["title"], _sentence(guide["summary"]), f'{guide["name"]}.html', f'{guide["name"]}.md') + _GUIDE.format(
            title=escape(guide["title"]),
            search=_SEARCH,
            shelves=_side(shelves, guide["name"]),
            group=shelf["name"],
            heading=inline(heading),
            summary=inline(guide["summary"]),
            contents=_contents(headings),
            body=body,
            pager=_pager(order[place - 1] if place else None, order[place + 1] if place + 1 < len(order) else None),
        )
        (target / f'{guide["name"]}.html').write_text(page + _FOOT)
        search.append(
            {
                "title": guide["title"],
                "url": f'{guide["name"]}.html',
                "group": shelf["name"],
                "summary": _sentence(guide["summary"]),
                "headings": [[words, anchor] for level, anchor, words in headings if level in (2, 3)],
            }
        )

    # The map: the crate's own index, with its list of guides drawn as shelves.
    heading, text = _split(index_markdown)
    opening, _, more = text.partition("\n## ")
    opening = re.sub(r"^- \[.*\n?", "", opening, flags=re.M)
    sections = [to_html("## " + section) for section in more.split("\n## ")] if more else []
    tiles = []
    for number, shelf in enumerate(shelves, 1):
        items = "".join(
            f'\n        <li><a class="tile" href="{guide["name"]}.html"><b>{escape(guide["title"])}</b><span>{inline(guide["summary"])}</span></a></li>'
            for guide in shelf["guides"]
        )
        tiles.append(
            f'    <section class="group{" first" if number == 1 else ""}">\n'
            f'      <header><span class="no" aria-hidden="true">{number:02d}</span><h2>{shelf["name"]}</h2><p>{shelf["about"]}</p></header>\n'
            f'      <ul class="tiles">{items}\n      </ul>\n'
            "    </section>"
        )
    description = _sentence(opening.strip().split("\n")[0])
    page = _head(origin, "The guides", description, "", "documentation.md") + _MAP.format(
        heading=inline(heading),
        opening=to_html(opening).replace("<p>", '    <p class="lede">', 1).replace("<p>", '    <p class="standing">'),
        search=_SEARCH,
        shelves="\n".join(tiles),
        more="\n".join(f"      <section>\n{section}\n      </section>" for section in sections),
    )
    (target / "index.html").write_text(page + _FOOT)
    (target / "search.json").write_text(json.dumps(search, ensure_ascii=False, separators=(",", ":")) + "\n")
