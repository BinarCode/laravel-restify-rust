// The guides: the filter over titles and headings, and the list of guides as a drawer in a
// narrow window. The index it searches is docs/search.json, written by tools/build.py.

const root = document.documentElement;

// ---------- The filter ----------

/** How well an entry answers the words asked for: 0 is not at all. */
function score(words, title, rest) {
  const name = title.toLowerCase();
  const all = `${name} ${rest.toLowerCase()}`;
  if (!words.every((word) => all.includes(word))) return 0;
  if (name.startsWith(words[0])) return 3;
  return words.some((word) => name.includes(word)) ? 2 : 1;
}

function find(index, query) {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const found = [];
  for (const guide of index) {
    const whole = score(words, guide.title, guide.summary);
    if (whole) found.push({ rank: whole + 3, title: guide.title, under: guide.group, url: guide.url });
    for (const [heading, id] of guide.headings) {
      const part = score(words, heading, guide.title);
      // A heading that matches only through its guide's title adds nothing to the guide itself.
      if (part > 1) found.push({ rank: part, title: heading, under: guide.title, url: `${guide.url}#${id}` });
    }
  }
  return found.sort((a, b) => b.rank - a.rank).slice(0, 12);
}

/** `text` as nodes, with each of the words asked for marked. */
function marked(text, words) {
  const pattern = new RegExp(`(${words.map((word) => word.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})`, 'gi');
  return text.split(pattern).map((part, i) => {
    if (i % 2 === 0) return part;
    const mark = document.createElement('mark');
    mark.textContent = part;
    return mark;
  });
}

for (const box of document.querySelectorAll('[data-search]')) {
  const input = box.querySelector('input');
  const list = box.querySelector('.results');
  const scope = box.closest('.rail') ?? box;
  let index = null;
  const load = () => (index ??= fetch(box.dataset.search).then((response) => response.json()).catch(() => []));

  async function run() {
    const query = input.value.trim();
    scope.classList.toggle('searching', query !== '');
    if (!query) return list.replaceChildren();
    const words = query.split(/\s+/);
    const found = find(await load(), query);
    if (query !== input.value.trim()) return;
    if (!found.length) {
      const none = document.createElement('li');
      none.className = 'none';
      none.textContent = `No guide or heading has “${query}”.`;
      return list.replaceChildren(none);
    }
    list.replaceChildren(...found.map((result, i) => {
      const item = document.createElement('li');
      const link = document.createElement('a');
      const under = document.createElement('small');
      link.href = result.url;
      if (i === 0) link.className = 'pick';
      under.textContent = result.under;
      link.append(...marked(result.title, words), under);
      item.append(link);
      return item;
    }));
  }

  function move(step) {
    const links = [...list.querySelectorAll('a')];
    if (!links.length) return;
    const now = links.findIndex((link) => link.classList.contains('pick'));
    const next = links[(now + step + links.length) % links.length];
    links[now]?.classList.remove('pick');
    next.classList.add('pick');
    next.scrollIntoView({ block: 'nearest' });
  }

  input.addEventListener('focus', load, { once: true });
  input.addEventListener('input', run);
  input.addEventListener('keydown', (event) => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      move(event.key === 'ArrowDown' ? 1 : -1);
    } else if (event.key === 'Enter') {
      const pick = list.querySelector('a.pick');
      if (pick) {
        // The same page may hold the heading: close the drawer and clear, then go.
        const target = pick.href;
        input.value = '';
        run();
        closeDrawer();
        location.href = target;
      }
    } else if (event.key === 'Escape' && input.value) {
      event.stopPropagation();
      input.value = '';
      run();
    }
  });
  list.addEventListener('click', (event) => {
    if (!event.target.closest('a')) return;
    input.value = '';
    run();
    closeDrawer();
  });
}

// "/" goes to the filter, as it does on most documentation sites.
addEventListener('keydown', (event) => {
  if (event.key !== '/' || event.metaKey || event.ctrlKey || event.altKey || event.target.closest?.('input, textarea, select, [contenteditable]')) return;
  const input = [...document.querySelectorAll('[data-search] input')].find((candidate) => candidate.checkVisibility?.({ visibilityProperty: true }) ?? candidate.offsetParent);
  if (!input) return;
  event.preventDefault();
  input.focus();
});

// ---------- The drawer ----------

const side = document.querySelector('.rail');
const opener = document.querySelector('.drawer-open');

function closeDrawer() {
  if (!root.classList.contains('drawer')) return;
  root.classList.remove('drawer');
  opener.setAttribute('aria-expanded', 'false');
  opener.focus({ preventScroll: true });
}

if (side && opener) {
  const closer = side.querySelector('.rail-close');
  opener.addEventListener('click', () => {
    root.classList.add('drawer');
    opener.setAttribute('aria-expanded', 'true');
    closer.focus();
  });
  closer.addEventListener('click', closeDrawer);
  document.querySelector('.scrim').addEventListener('click', closeDrawer);
  side.addEventListener('click', (event) => {
    if (event.target.closest('a')) closeDrawer();
  });
  addEventListener('keydown', (event) => {
    if (!root.classList.contains('drawer')) return;
    if (event.key === 'Escape') return closeDrawer();
    if (event.key !== 'Tab') return;
    // While it is open, Tab stays inside the drawer.
    const stops = [...side.querySelectorAll('a, button, input')].filter((stop) => stop.offsetParent);
    const [first, last] = [stops[0], stops[stops.length - 1]];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  });
  // A window made wide again has no drawer to leave open.
  matchMedia('(min-width: 1001px)').addEventListener('change', closeDrawer);

  // The current guide is in sight in the list.
  const current = side.querySelector('[aria-current]');
  if (current) side.scrollTop = current.offsetTop - side.clientHeight / 2;
}
