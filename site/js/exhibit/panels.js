// The four documents as text in the page: one <article data-doc> each, with a <pre> and a
// note, on the reading page.

const el = (tag, className, text) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
};

/** Returns `render(documents, fresh)`, which writes each document into its article. */
export function createPanels(root) {
  const articles = Object.fromEntries([...root.querySelectorAll('article[data-doc]')].map((article) => [article.dataset.doc, article]));

  return function render(documents, fresh) {
    for (const [name, { lines, note }] of Object.entries(documents)) {
      const article = articles[name];
      const codeNode = article.querySelector('pre code');
      codeNode.replaceChildren(
        ...lines.map((line, i) => {
          const row = el('span', fresh[name].has(i) ? 'line fresh' : 'line');
          row.append(...line.map(([text, kind]) => (kind ? el('span', `t-${kind}`, text) : text)), '\n');
          return row;
        }),
      );
      article.querySelector('.note').textContent = note;

      // Where the document scrolls inside its box, the first changed line is brought into it.
      const changed = codeNode.querySelector('.fresh');
      if (changed && codeNode.scrollHeight > codeNode.clientHeight) codeNode.scrollTop = Math.max(0, changed.offsetTop - codeNode.offsetTop - codeNode.clientHeight / 3);
    }
  };
}
