// Turns code into lines of coloured segments. A line is a list of [text, kind] pairs, and the
// kinds are the ones tools/highlight.py uses for the page's static samples: k (keyword),
// s (string), p (property), c (comment or quiet text), m (marker), and '' for plain text.

const STRING = '"(?:\\\\.|[^"\\\\])*"';

const RULES = {
  rust: [
    ['c', '//.*'],
    ['s', STRING],
    ['k', '\\b(?:fn|async|match|impl|for|type|pub|struct|use|let|vec!)(?![\\w!])'],
  ],
  json: [
    ['p', `${STRING}(?=\\s*:)`],
    ['s', STRING],
    ['k', '\\b(?:true|false|null)\\b'],
    ['c', '\\.\\.'],
  ],
  // A request line: an HTTP method and path, a command, or an MCP tool name and its arguments.
  request: [
    ['m', '^(?:GET|POST|PUT|PATCH|DELETE|laravel)\\b|^[a-z]+(?:-[a-z]+)+(?=\\s|$)'],
    ['p', `${STRING}(?=\\s*:)`],
    ['s', STRING],
    ['k', '\\b(?:true|false|null)\\b'],
  ],
  status: [['m', '^\\d{3}'], ['c', '\\(.*\\)$']],
};

const PATTERNS = Object.fromEntries(
  Object.entries(RULES).map(([language, rules]) => [
    language,
    new RegExp(rules.map(([, rule], i) => `(?<g${i}>${rule})`).join('|'), 'g'),
  ]),
);

/** Returns one line of `language` code as segments. */
export function colour(text, language) {
  const pattern = PATTERNS[language];
  if (!pattern) return [[text, '']];
  const segments = [];
  let last = 0;
  for (const match of text.matchAll(pattern)) {
    if (match.index > last) segments.push([text.slice(last, match.index), '']);
    const group = Object.keys(match.groups).find((name) => match.groups[name] !== undefined);
    segments.push([match[0], RULES[language][Number(group.slice(1))][0]]);
    last = match.index + match[0].length;
  }
  if (last < text.length) segments.push([text.slice(last), '']);
  return segments;
}

/** Returns several lines of `language` code as lines of segments. */
export const code = (lines, language) => lines.map((line) => colour(line, language));

/** The text of a line, without its colours. */
export const plain = (line) => line.map(([text]) => text).join('');

/**
 * Continues a line longer than `columns` on the next lines, indented under it. It breaks at
 * spaces, as an editor's soft wrap does, so a long message stays in sight.
 */
export function fold(line, columns) {
  const text = plain(line);
  if (text.length <= columns) return [line];
  const indent = text.length - text.trimStart().length + 2;
  const lines = [[]];
  let width = 0;
  for (const [segment, kind] of line) {
    for (const word of segment.split(/(?<= )(?=\S)/)) {
      if (width > indent && width + word.trimEnd().length > columns) {
        lines.push([[' '.repeat(indent), '']]);
        width = indent;
      }
      lines[lines.length - 1].push([word, kind]);
      width += word.length;
    }
  }
  return lines;
}

/** Stands for "more here that the page leaves out", printed as two dots, as the guides do. */
export const MORE = Symbol('more');

const inline = (value) => {
  if (value === MORE) return '..';
  if (Array.isArray(value)) return value.length ? `[${value.map(inline).join(', ')}]` : '[]';
  if (value && typeof value === 'object') {
    const parts = Object.entries(value).map(([key, item]) => (item === MORE && key === '..' ? '..' : `"${key}": ${inline(item)}`));
    return parts.length ? `{ ${parts.join(', ')} }` : '{}';
  }
  return JSON.stringify(value);
};

/**
 * Prints a value as JSON lines no wider than `columns`: on one line where it fits, opened up
 * where it doesn't. A `MORE` value, or a `'..': MORE` entry, prints as two dots.
 */
export function json(value, columns, indent = 0, prefix = '', suffix = '') {
  const pad = ' '.repeat(indent);
  const flat = `${pad}${prefix}${inline(value)}${suffix}`;
  const container = value && typeof value === 'object' && value !== MORE;
  if (!container || flat.length <= columns || Object.keys(value).length === 0) return [flat];

  const list = Array.isArray(value);
  const entries = list ? value.map((item) => ['', item]) : Object.entries(value);
  const lines = [`${pad}${prefix}${list ? '[' : '{'}`];
  entries.forEach(([key, item], i) => {
    const comma = i < entries.length - 1 ? ',' : '';
    const label = list || (item === MORE && key === '..') ? '' : `"${key}": `;
    lines.push(...json(item, columns, indent + 2, label, comma));
  });
  lines.push(`${pad}${list ? ']' : '}'}${suffix}`);
  return lines;
}

/**
 * Lays out rows of a data sheet: a quiet label in the first column, then a name and what is
 * said about it. A long remark wraps under itself.
 */
export function sheet(rows, columns, labelWidth = 13) {
  const nameWidth = Math.max(0, ...rows.filter((row) => row[2]).map(([, name]) => name.length)) + 2;
  const lines = [];
  for (const [label, name, remark] of rows) {
    // Without a remark, the name has the whole line, and wraps if it must.
    const parts = remark ? wrap(remark, Math.max(12, columns - labelWidth - nameWidth)) : wrap(name, columns - labelWidth);
    parts.forEach((part, i) => {
      const first = i === 0;
      lines.push([
        [(first ? label : '').padEnd(labelWidth), 'c'],
        remark ? [(first ? name : '').padEnd(nameWidth), ''] : [part, name.startsWith('posts') ? 'm' : ''],
        ...(remark ? [[part, 'c']] : []),
      ]);
    });
  }
  return lines;
}

function wrap(text, width) {
  const lines = [''];
  for (const word of text.split(' ')) {
    const line = lines[lines.length - 1];
    if (line && line.length + 1 + word.length > width) lines.push(word);
    else lines[lines.length - 1] = line ? `${line} ${word}` : word;
  }
  return lines;
}
