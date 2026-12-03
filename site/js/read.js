// The reading page's one moving part: the form that changes the definition, and the four
// documents it produces. The page is complete without this file.
//
// A narrow window shows one document at a time, picked with the tabs. A wide one keeps the
// definition on the left and shows one of the three interfaces beside it. Between the two,
// all four are in a column, and a tab scrolls to its document.

import { createControls } from './exhibit/controls.js';
import { documents } from './exhibit/model.js';
import { createPanels } from './exhibit/panels.js';
import { plain } from './exhibit/text.js';

const DOCS = ['definition', 'http', 'openapi', 'mcp'];
const exhibit = document.querySelector('.exhibit');
const links = [...document.querySelectorAll('[data-doc-link]')];
const narrow = matchMedia('(max-width: 720px)');
const wide = matchMedia('(min-width: 1100px)');
const roomy = matchMedia('(min-width: 1360px)');
const calm = matchMedia('(prefers-reduced-motion: reduce)');
/** How wide each document may be, in characters. */
const columns = () => {
  if (narrow.matches) return { definition: 46, output: 46 };
  return wide.matches && !roomy.matches ? { definition: 52, output: 50 } : { definition: 64, output: 56 };
};

function setDoc(name) {
  exhibit.dataset.doc = name;
  // Beside the definition, a wide window shows the HTTP answer until another is picked.
  const tab = wide.matches && name === 'definition' ? 'http' : name;
  for (const link of links) {
    if (link.dataset.docLink === tab && link.closest('.steps')) link.setAttribute('aria-current', 'true');
    else link.removeAttribute('aria-current');
  }
}

/** Brings a document into view. */
function show(name) {
  setDoc(name);
  // In a wide window a tab changes the document in place.
  if (wide.matches && name !== 'definition') return;
  const target = narrow.matches || wide.matches ? document.querySelector('.bench') : document.getElementById(`doc-${name}`);
  target.scrollIntoView({ behavior: calm.matches ? 'auto' : 'smooth', block: 'start' });
}

for (const link of links) {
  link.addEventListener('click', (event) => {
    event.preventDefault();
    history.replaceState(null, '', link.hash);
    show(link.dataset.docLink);
  });
}

const panels = createPanels(exhibit);
let state = null;
let previous = null;

/** The lines of each document that the last change to the definition wrote. */
function freshLines(next) {
  const sameQuestion = previous && previous.request === state.request && previous.width === next.width;
  return Object.fromEntries(
    DOCS.map((name) => {
      const before = new Set(sameQuestion ? previous.documents[name].lines.map(plain) : []);
      const fresh = new Set();
      if (sameQuestion) next.documents[name].lines.forEach((line, i) => plain(line).trim() && !before.has(plain(line)) && fresh.add(i));
      return [name, fresh];
    }),
  );
}

function render() {
  if (!state) return;
  const width = columns();
  const next = { documents: documents(state, width), request: state.request, width: width.definition };
  const fresh = freshLines(next);
  // On a narrow window, asking another request while reading the definition would change nothing in sight.
  const asked = narrow.matches && previous && previous.request !== state.request && exhibit.dataset.doc === 'definition';
  previous = next;
  panels(next.documents, fresh);
  if (asked) show('http');
}

createControls(document.querySelector('.controls'), (next) => {
  state = next;
  render();
});
for (const query of [narrow, wide, roomy]) query.addEventListener('change', render);
wide.addEventListener('change', () => setDoc(exhibit.dataset.doc));
setDoc('definition');

// #doc-http and the like open that document, on arrival and when the address changes.
function followHash() {
  const name = location.hash.slice(1).replace(/^doc-/, '');
  if (DOCS.includes(name)) show(name);
}
window.addEventListener('hashchange', followHash);
requestAnimationFrame(followHash);
