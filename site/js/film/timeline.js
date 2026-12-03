// The film's clock is the scroll position. Each .shot section is one shot; the position is
// 0 at the top of the first, 1 at the top of the second, and so on. This file reads it,
// shows each shot's title while the shot holds, marks the progress links, and lets the
// keyboard step from shot to shot.

const FORWARD = ['ArrowDown', 'ArrowRight', 'PageDown', ' '];
const BACK = ['ArrowUp', 'ArrowLeft', 'PageUp'];

/** Returns `{ position() }`: where the scroll is, in shots. */
export function createTimeline() {
  const shots = [...document.querySelectorAll('.shot')];
  const links = [...document.querySelectorAll('.progress a')];
  const cue = document.querySelector('.cue');
  let current = -1;

  function position() {
    const y = window.scrollY;
    for (let i = shots.length - 1; i > 0; i -= 1) {
      const from = shots[i - 1].offsetTop;
      const to = shots[i].offsetTop;
      if (y >= from) return i - 1 + Math.min(1, (y - from) / (to - from));
    }
    return 0;
  }

  function mark() {
    const at = position();
    const nearest = Math.round(at);
    shots.forEach((shot, i) => {
      // A title shows while its shot holds, not while the camera travels.
      shot.classList.toggle('on', Math.abs(at - i) < 0.3);
      shot.classList.toggle('past', at - i >= 0.3);
    });
    if (at > 0.05) cue.classList.add('gone');
    if (nearest === current) return;
    current = nearest;
    links.forEach((link, i) => (i === nearest ? link.setAttribute('aria-current', 'true') : link.removeAttribute('aria-current')));
  }

  function go(index) {
    const shot = shots[Math.max(0, Math.min(shots.length - 1, index))];
    window.scrollTo({ top: shot.offsetTop, behavior: 'smooth' });
  }

  window.addEventListener('scroll', mark, { passive: true });
  window.addEventListener('resize', mark);
  window.addEventListener('keydown', (event) => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    // Space and the arrows belong to a focused control first.
    if (event.target.closest('button, a') && (event.key === ' ' || event.key === 'Enter')) return;
    // A focused sample of code scrolls sideways with the arrows.
    if (event.target.closest('pre') && (event.key === 'ArrowLeft' || event.key === 'ArrowRight')) return;
    const step = FORWARD.includes(event.key) ? (event.shiftKey ? -1 : 1) : BACK.includes(event.key) ? -1 : 0;
    if (step) go(Math.round(position()) + step);
    else if (event.key === 'Home') go(0);
    else if (event.key === 'End') go(shots.length - 1);
    else return;
    event.preventDefault();
  });
  for (const link of document.querySelectorAll('a[href^="#"]')) {
    link.addEventListener('click', (event) => {
      event.preventDefault();
      go(shots.findIndex((shot) => `#${shot.id}` === link.hash));
    });
  }

  mark();
  return { position };
}
