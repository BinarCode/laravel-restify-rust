// What the reading page and the guides share: a copy button on every code sample, the mark
// of where the reader is in a list of anchors, and a chapter's title coming into focus as it
// arrives. Every page is complete without this file.

// ---------- Copy ----------

async function copy(code) {
  const text = code.textContent.replace(/\n$/, '');
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    // Without the clipboard API (an insecure address, an old browser): select, then copy.
    const range = document.createRange();
    range.selectNodeContents(code);
    const selection = getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    return document.execCommand('copy');
  }
}

for (const code of document.querySelectorAll('pre:not(.ask, .answer) > code')) {
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'copy';
  button.textContent = 'Copy';
  let timer = 0;
  button.addEventListener('click', async () => {
    const done = await copy(code);
    button.textContent = done ? 'Copied' : 'Select and copy';
    button.classList.toggle('done', done);
    clearTimeout(timer);
    timer = setTimeout(() => {
      button.textContent = 'Copy';
      button.classList.remove('done');
    }, 1800);
  });
  code.after(button);
}

// ---------- Where the reader is ----------

for (const nav of document.querySelectorAll('[data-spy]')) {
  const links = [...nav.querySelectorAll('a[href^="#"]')];
  const targets = links.map((link) => document.getElementById(decodeURIComponent(link.hash.slice(1))));
  let waiting = false;
  const update = () => {
    waiting = false;
    const line = innerHeight * 0.3;
    let current = -1;
    targets.forEach((target, i) => {
      if (target && target.getBoundingClientRect().top <= line) current = i;
    });
    links.forEach((link, i) => {
      if (i === current) link.setAttribute('aria-current', 'true');
      else link.removeAttribute('aria-current');
    });
  };
  addEventListener('scroll', () => {
    if (!waiting) requestAnimationFrame(update);
    waiting = true;
  }, { passive: true });
  addEventListener('resize', update);
  update();
}

// ---------- Chapters arrive ----------

const arriving = new IntersectionObserver((entries) => {
  for (const entry of entries) {
    if (!entry.isIntersecting) continue;
    entry.target.classList.add('on');
    arriving.unobserve(entry.target);
  }
}, { rootMargin: '0px 0px -12% 0px' });
for (const chapter of document.querySelectorAll('.chapter')) arriving.observe(chapter);
