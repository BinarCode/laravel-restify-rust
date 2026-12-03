// What a repository definition produces. `documents(state, columns)` returns four texts: the
// definition, the HTTP exchange, the OpenAPI operation and the MCP tool. The film and the
// reading page both show them.
//
// Nothing here runs the crate. It applies the rules the guides state, to the README's
// PostRepository, and each rule names its guide (paths relative to restify/):
//   - a response shows only listed fields, in order; hide_from_index leaves one out of lists
//     and of the answer to a create (docs/fields.md, docs/writing.md)
//   - a list searches, filters and sorts only by fields marked for it, and ignores every other
//     parameter, as Restify for PHP does; without ?sort= it is sorted by the key, newest first
//     (docs/filtering.md)
//   - authorize is asked AllowRestify first, then the action; the 403 messages are PHP's; a
//     shown record's meta says what the user may do (docs/authorization.md)
//   - statuses, the page and the Location header (docs/reference.md); tool results and isError
//     (docs/mcp.md)
//   - the list parameters and their descriptions (src/query/schema.rs), operationIds, schemas
//     and error statuses (docs/openapi.md)

import { MORE, code, colour, fold, json, sheet } from './text.js';

/** The README's Post columns that a field can show, and what a filter on each keeps. */
export const COLUMNS = [
  { name: 'title', type: 'string', keeps: 'is exactly this value.' },
  { name: 'body', type: 'string or null', keeps: 'is exactly this value.' },
  { name: 'votes', type: 'integer', keeps: 'is this whole number.' },
  { name: 'created_at', type: 'string, date-time', keeps: 'is on this day (YYYY-MM-DD), or between two comma-separated dates.' },
];

/** The rows the examples read. The list request is written so that each of its parameters changes the answer. */
const POSTS = [
  { id: '1', title: 'Hello', body: 'Rust, at last.', votes: 30, created_at: '2026-01-02T09:00:00.000000Z' },
  { id: '2', title: 'Restify for Rust', body: 'One repository.', votes: 30, created_at: '2026-01-03T12:00:00.000000Z' },
  { id: '3', title: 'Rust at work', body: null, votes: 5, created_at: '2026-01-04T08:00:00.000000Z' },
  { id: '4', title: 'A day off', body: 'No code today.', votes: 30, created_at: '2026-01-05T09:00:00.000000Z' },
];

export const MODIFIERS = ['searchable', 'matchable', 'sortable', 'hide_from_index'];

export const AUTHORIZE = {
  none: { label: 'Not written', allows: [] },
  read: { label: 'Reads', allows: ['Index', 'Show'] },
  write: { label: 'Reads and writes', allows: ['Index', 'Show', 'Store', 'Update', 'Delete'] },
};

export const REQUESTS = {
  index: { label: 'List', action: 'Index' },
  show: { label: 'Show', action: 'Show' },
  store: { label: 'Create', action: 'Store' },
  delete: { label: 'Delete', action: 'Delete' },
};

/** The README's example, as it is written there. */
export function initialState() {
  return {
    fields: {
      title: { listed: true, searchable: true, matchable: false, sortable: true, hide_from_index: false },
      body: { listed: true, searchable: true, matchable: false, sortable: false, hide_from_index: true },
      votes: { listed: true, searchable: false, matchable: true, sortable: true, hide_from_index: false },
      created_at: { listed: true, searchable: false, matchable: false, sortable: false, hide_from_index: false },
    },
    authorize: 'read',
    request: 'index',
  };
}

const listed = (state) => COLUMNS.filter((column) => state.fields[column.name].listed);
const marked = (state, modifier) => listed(state).filter((column) => state.fields[column.name][modifier]).map((column) => column.name);

/** The four documents, each as `{ lines, note }`. */
export function documents(state, columns) {
  const answer = respond(state);
  return {
    definition: definition(state, columns.definition),
    http: http(state, answer, columns.output),
    openapi: openapi(state, columns.output),
    mcp: mcp(state, answer, columns.output),
  };
}

// ---------- The definition ----------

function definition(state, columns) {
  const lines = ['// src/models/post.rs', '// impl Repository for PostRepository', '', 'fn fields() -> Vec<Field<Post>> {', '    vec!['];
  for (const column of COLUMNS) {
    const field = state.fields[column.name];
    if (!field.listed) {
      lines.push(`        // Post::${column.name} isn't listed.`);
      continue;
    }
    const calls = MODIFIERS.filter((modifier) => field[modifier]).map((modifier) => `.${modifier}()`);
    const one = `        Field::new(Post::${column.name})${calls.join('')},`;
    if (one.length <= columns) lines.push(one);
    else lines.push(`        Field::new(Post::${column.name})`, ...calls.map((call, i) => `            ${call}${i === calls.length - 1 ? ',' : ''}`));
  }
  lines.push('    ]', '}', '');

  const allows = AUTHORIZE[state.authorize].allows;
  if (allows.length === 0) {
    lines.push('// No authorize method.');
  } else {
    const arms = ['AllowRestify', ...allows].map((action, i) => `        ${i ? '| ' : ''}Action::${action}`);
    arms[arms.length - 1] += ' => Ok(()),';
    lines.push(
      'async fn authorize(',
      '    action: Action,',
      '    _request: &Request,',
      '    _post: Option<&Post>,',
      ') -> laravel::Result<()> {',
      '    match action {',
      ...arms,
      '        _ => Err(laravel::abort(403)),',
      '    }',
      '}',
    );
  }

  const unlisted = COLUMNS.filter((column) => !state.fields[column.name].listed).map((column) => column.name);
  const note =
    allows.length === 0
      ? 'A repository refuses every request with 403 until its authorize method allows it.'
      : unlisted.length
        ? `No response shows ${sentence(unlisted)}: a column stays private until a field lists it.`
        : 'This is the README’s PostRepository. The model and its two input structs are further down.';
  return { lines: code(lines, 'rust'), note };
}

// ---------- What the request is answered ----------

/** The answer to the chosen request: `{ status, reason, headers, body, why }`. A body of null is empty. */
function respond(state) {
  const { action } = REQUESTS[state.request];
  const allows = AUTHORIZE[state.authorize].allows;
  const refuse = (message, why) => ({ status: 403, reason: 'Forbidden', body: { message }, why });
  if (!allows.length) return refuse('Unauthorized to view repository posts. Check "allowRestify" policy.', 'There is no authorize method, so the repository refuses everything, in the words Restify for PHP uses.');
  if (!allows.includes(action)) {
    return refuse(action === 'Store' ? 'Unauthorized to store.' : 'This action is unauthorized.', `authorize doesn’t allow Action::${action}, so nothing ran. The message is the one Restify for PHP gives.`);
  }

  if (state.request === 'index') return list(state);
  if (state.request === 'show') {
    const meta = Object.fromEntries(['Show', 'Store', 'Update', 'Delete'].map((name) => [`authorizedTo${name}`, allows.includes(name)]));
    return {
      status: 200,
      reason: 'OK',
      body: { data: { ...resource(POSTS[1], 'show', state), meta } },
      why: 'One record shows every listed field, also those hidden from lists. Its meta is what authorize allows this user.',
    };
  }
  if (state.request === 'store') {
    const created = { id: '5', title: 'Hello again', body: null, votes: 0, created_at: '2026-01-15T10:00:00.000000Z' };
    return {
      status: 201,
      reason: 'Created',
      headers: ['Location: /api/restify/posts/5'],
      body: { data: resource(created, 'index', state) },
      why: 'The answer to a create shows what a list shows.',
    };
  }
  return { status: 204, reason: 'No Content', body: null, why: 'authorize allows Action::Delete, so the post is deleted.' };
}

/** The list request asks for a search, a filter and a sort. Each one counts only if a field is marked for it. */
function list(state) {
  const search = marked(state, 'searchable');
  const filtered = marked(state, 'matchable').includes('votes');
  const sorted = marked(state, 'sortable').includes('title');

  let rows = POSTS.filter((post) => !search.length || search.some((name) => String(post[name] ?? '').toLowerCase().includes('rust')));
  if (filtered) rows = rows.filter((post) => post.votes === 30);
  // Without a sort, a list is sorted by the key, newest first.
  rows.sort(sorted ? (a, b) => a.title.localeCompare(b.title) : (a, b) => b.id - a.id);

  const data = rows.map((post, i) => {
    const full = resource(post, 'index', state);
    return i === 0 || !full.attributes ? full : { ...full, attributes: { '..': MORE } };
  });
  const ignored = [!search.length && '?search=rust', !filtered && '?votes=30', !sorted && '?sort=title'].filter(Boolean);
  const hidden = marked(state, 'hide_from_index');
  return {
    status: 200,
    reason: 'OK',
    body: { meta: { current_page: 1, '..': MORE, total: rows.length }, links: { '..': MORE }, data },
    why: ignored.length
      ? `No field is marked for ${sentence(ignored)}, so the list ignores ${ignored.length > 1 ? 'them' : 'it'}, as Restify for PHP does. The column never reaches the query.`
      : hidden.length
        ? `A list leaves out ${sentence(hidden)}: hide_from_index.`
        : 'A list shows every listed field, in the order the repository lists them.',
  };
}

/** A post as a resource. A listed resource that shows no field has no `attributes`. */
function resource(row, view, state) {
  const shown = listed(state).filter((column) => view === 'show' || !state.fields[column.name].hide_from_index);
  const attributes = Object.fromEntries(shown.map((column) => [column.name, row[column.name]]));
  return { id: row.id, type: 'posts', ...(shown.length || view === 'show' ? { attributes } : {}) };
}

const sentence = (names) => (names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}` : names[0]);

// ---------- HTTP ----------

const HTTP_REQUEST = {
  index: ['GET /api/restify/posts?search=rust&votes=30&sort=title'],
  show: ['GET /api/restify/posts/2'],
  store: ['POST /api/restify/posts', '{ "title": "Hello again" }'],
  delete: ['DELETE /api/restify/posts/2'],
};

/** A JSON value as coloured lines, with a line too long for its width continued under itself. */
const body = (value, columns) => code(json(value, columns), 'json').flatMap((line) => fold(line, columns));

function http(state, answer, columns) {
  // A request line too long for its width continues at its query string.
  const request = HTTP_REQUEST[state.request].flatMap((line) => (line.length > columns ? [line.split('?')[0], `    ?${line.split('?')[1]}`] : [line]));
  const lines = [
    ...code(request, 'request'),
    [],
    colour(`${answer.status} ${answer.reason}${answer.body ? '' : '  (no body)'}`, 'status'),
    ...(answer.headers ?? []).map((header) => [[header, 'c']]),
    ...(answer.body ? body(answer.body, columns) : []),
  ];
  return { lines, note: answer.why };
}

// ---------- OpenAPI ----------

/** The list's parameters, as `index_schema` builds them for both the document and the tool. */
function listParameters(state) {
  const search = marked(state, 'searchable');
  const sort = marked(state, 'sortable');
  return [
    ...(search.length ? [['search', `string. Text to look for in: ${search.join(', ')}.`]] : []),
    ...(sort.length ? [['sort', `string. One or more of: ${sort.flatMap((name) => [name, `-${name}`]).join(', ')}.`]] : []),
    ['page', 'integer, minimum 1'],
    ['perPage', 'integer, minimum 1. Defaults to 15.'],
    ...marked(state, 'matchable').flatMap((name) => [
      [name, `string. Keeps the records whose ${name} ${COLUMNS.find((column) => column.name === name).keeps}`],
      [`-${name}`, `string. The opposite of the ${name} filter.`],
    ]),
  ];
}

const STORE_FIELDS = [
  ['title', 'string, required, at most 255 characters. The post’s headline.'],
  ['body', 'string or null. The post’s text.'],
];

const OPERATIONS = {
  index: { line: 'GET /api/restify/posts', id: 'posts.index', answers: ['200 posts.page', '401 · 403 · 422'] },
  show: { line: 'GET /api/restify/posts/{id}', id: 'posts.show', answers: ['200 posts.document', '401 · 403 · 404'] },
  store: { line: 'POST /api/restify/posts', id: 'posts.store', answers: ['201 posts.document, with a Location header', '401 · 403 · 422'] },
  delete: { line: 'DELETE /api/restify/posts/{id}', id: 'posts.delete', answers: ['204', '401 · 403 · 404'] },
};

function openapi(state, columns) {
  const operation = OPERATIONS[state.request];
  const labelled = (label, rows) => rows.map(([name, remark], i) => [i ? '' : label, name, remark]);
  const id = [['id', 'string, in the path']];
  const takes = {
    index: labelled('parameters', listParameters(state)),
    show: labelled('parameters', id),
    store: [['body', 'posts.store'], ...labelled('posts.store', STORE_FIELDS), ['', 'Refuses any other property.']],
    delete: labelled('parameters', id),
  }[state.request];
  const attributes = listed(state).map((column) => [column.name, column.type]);

  const lines = [
    ...code(['laravel restify:openapi'], 'request'),
    [],
    ...code([operation.line], 'request'),
    ...sheet([['operationId', operation.id], ...takes, ...operation.answers.map((answer, i) => [i ? '' : 'responses', answer])], columns),
    [],
    ...sheet([['schema', 'posts.attributes'], ...(attributes.length ? labelled('properties', attributes) : [['properties', 'none']]), ['required', 'none']], columns),
  ];
  return {
    lines,
    note: 'A summary of what the document says about this operation. It describes; authorize still decides each request.',
  };
}

// ---------- MCP ----------

const TOOLS = {
  index: { name: 'posts-index', hint: 'reads only', takes: (state) => listParameters(state).map(([name]) => name), call: { search: 'rust', votes: '30', sort: 'title' } },
  show: { name: 'posts-show', hint: 'reads only', takes: () => ['id'], call: { id: '2' } },
  store: { name: 'posts-store', hint: 'writes', takes: () => ['title (required)', 'body'], call: { title: 'Hello again' } },
  delete: { name: 'posts-delete', hint: 'destroys data', takes: () => ['id'], call: { id: '2' } },
};

function mcp(state, answer, columns) {
  const tool = TOOLS[state.request];
  const refused = answer.status >= 400;
  const content = refused ? { status: answer.status, ...answer.body } : (answer.body ?? { deleted: true, id: '2' });
  const call = json(tool.call, columns - tool.name.length - 1);

  const lines = [
    ...code(['POST /mcp/restify'], 'request'),
    [],
    ...sheet(
      [
        ['tool', tool.name],
        ['says it', tool.hint],
        ['takes', `${tool.takes(state).join(', ')}. Nothing else.`],
      ],
      columns,
    ),
    [],
    ...code(call.length === 1 ? [`${tool.name} ${call[0]}`] : [tool.name, ...call], 'request'),
    [],
    ...body({ isError: refused, structuredContent: content }, columns),
  ];
  return {
    lines,
    note: refused
      ? 'The tool runs the same code as the endpoint, so it is refused the same way, in a result the agent can read.'
      : 'The tool runs the same code as the endpoint and returns the same document.',
  };
}
