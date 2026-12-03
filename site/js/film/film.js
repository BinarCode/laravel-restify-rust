// Plays the film: ten shots, driven by the scroll position.
//
//   0  one definition       the slab of code, alone in the light
//   1  three interfaces     the screen opens behind it: HTTP, OpenAPI, MCP
//   2  one rule             requests cross one line; the refused ones stop there
//   3  build                three commands
//   4  the repository       one file for a model
//   5  what it serves       the endpoints, the document and the tools of that file
//   6  move a PHP app       three commands
//   7  the proof            the PHP trace and the Rust trace become one
//   8  the memory           by hand and with Restify, the peak memory of each request lies on one line
//   9  the end              the whole set, from far
//
// Shots 3 to 6 are read: their words are panels in index.html, over the set seen from far
// and dimmed. The picture only drifts closer.
//
// The inline script in index.html has already sent visitors without WebGL to read.html.
// ?q=1 or ?q=2 pins the picture's quality, for testing.

import * as THREE from 'three';
import { documents, initialState } from '../exhibit/model.js';
import { createStage } from './stage.js';
import { createTimeline } from './timeline.js';
import { FAR, createTraces } from './traces.js';
import { createTraffic } from './traffic.js';
import { createWorld } from './world.js';

/** Where the camera stands and looks in each shot. `aside` puts the subject right of centre in a wide window, clear of the title. */
const SHOTS = [
  { eye: [1.6, 1.15, 9.6], look: [0, 1.75, 0], aside: 2.3, tall: { back: 1.0, drop: 0.8 } },
  { eye: [-1.2, 2.3, 12.6], look: [0, 1.5, -0.6], aside: 2.5, tall: { back: 1.5, drop: 1.5 } },
  { eye: [8.2, 3.5, 11.5], look: [0, 0.9, 2.4], aside: 0, tall: { back: 1.5, drop: 1.4 } },
  { eye: [0, 3.2, 30], look: [0, 0.4, -1], aside: -5.6, tall: { back: 1.2, drop: 0 } },
  { eye: [0, 3.0, 28], look: [0, 0.4, -1], aside: -5.3, tall: { back: 1.2, drop: 0 } },
  { eye: [0, 2.8, 26], look: [0, 0.4, -1], aside: -5.0, tall: { back: 1.2, drop: 0 } },
  { eye: [0, 2.6, 24], look: [0, 0.4, -1], aside: -4.7, tall: { back: 1.2, drop: 0 } },
  { eye: [FAR + 2.5, 2.2, 19.5], look: [FAR - 0.7, -0.2, 0], aside: 0, tall: { back: 1.5, drop: 1.6 } },
  { eye: [FAR - 0.4, 2.7, 14.5], look: [FAR - 0.4, 0.1, 0], aside: 0, tall: { back: 2.0, drop: 2.2 } },
  { eye: [0, 5.5, 22], look: [0, 4.4, -1], aside: 0, tall: { back: 1.5, drop: 0 } },
];
/** The moves that cross from one set to the other pass through darkness. */
const CROSSINGS = [2, 6, 8];
/** How dark the picture stays behind the panels of shots 3 to 6: in a wide window, where the set is beside them, and in a tall one, where it is under them. */
const READING = { wide: 0.45, tall: 0.8 };

const smooth = THREE.MathUtils.smoothstep;
const clamp = THREE.MathUtils.clamp;

const canvas = document.querySelector('.screen');
const scene = new THREE.Scene();
const world = createWorld(scene);
const traffic = createTraffic(scene, world.targets);
const traces = createTraces(scene);
const timeline = createTimeline();

// ---------- The one thing to touch: take `authorize` away ----------

const flip = document.querySelector('.switch');
const state = initialState();
const write = () => world.write(documents(state, { definition: 44, output: 42 }));
write();
flip.addEventListener('click', () => {
  const removed = flip.getAttribute('aria-pressed') !== 'true';
  flip.setAttribute('aria-pressed', String(removed));
  flip.textContent = removed ? flip.dataset.on : flip.dataset.off;
  state.authorize = removed ? 'none' : 'read';
  write();
});

// The branches of shot 5 arrive one after the other (film.css reads the number).
document.querySelectorAll('.served :is(h3, li, .also)').forEach((branch, i) => branch.style.setProperty('--i', i));

// ---------- The camera ----------

const eye = new THREE.Vector3();
const look = new THREE.Vector3();
const right = new THREE.Vector3();
const pointer = { x: 0, y: 0, eased: new THREE.Vector2() };
if (matchMedia('(pointer: fine)').matches) {
  window.addEventListener('pointermove', (event) => {
    pointer.x = event.clientX / window.innerWidth - 0.5;
    pointer.y = event.clientY / window.innerHeight - 0.5;
  });
}

/** The camera of one shot for this window: further back and aimed lower when the window is tall. */
function frameOf(index, camera, intoEye, intoLook) {
  const shot = SHOTS[index];
  intoEye.fromArray(shot.eye);
  intoLook.fromArray(shot.look);
  const tall = clamp((1.15 - camera.aspect) / 0.65, 0, 1);
  intoLook.y -= shot.tall.drop * tall;
  intoEye.sub(intoLook).multiplyScalar(1 + (shot.tall.back - 1) * tall).add(intoLook);
  const aside = shot.aside * clamp((camera.aspect - 1.1) / 0.5, 0, 1);
  intoEye.x -= aside;
  intoLook.x -= aside;
}

const a = { eye: new THREE.Vector3(), look: new THREE.Vector3() };
const b = { eye: new THREE.Vector3(), look: new THREE.Vector3() };

function aim(camera, at, seconds, delta) {
  const from = Math.min(SHOTS.length - 2, Math.floor(at));
  const between = smooth(at - from, 0.14, 0.86);
  frameOf(from, camera, a.eye, a.look);
  frameOf(from + 1, camera, b.eye, b.look);
  eye.lerpVectors(a.eye, b.eye, between);
  look.lerpVectors(a.look, b.look, between);

  // The camera is never quite still: it breathes, pushes in a little, and leans to the pointer.
  pointer.eased.x += (pointer.x - pointer.eased.x) * Math.min(1, delta * 2);
  pointer.eased.y += (pointer.y - pointer.eased.y) * Math.min(1, delta * 2);
  const reach = eye.distanceTo(look);
  right.subVectors(look, eye).cross(camera.up).normalize();
  eye.addScaledVector(right, (Math.sin(seconds * 0.21) * 0.012 + pointer.eased.x * 0.05) * reach);
  eye.y += (Math.sin(seconds * 0.17) * 0.008 - pointer.eased.y * 0.03) * reach;
  camera.position.copy(eye);
  camera.lookAt(look);
}

// ---------- The clock ----------

let at = timeline.position();
let light = 0;
let merged = 0;
let settled = 0;
let closed = 0;
const pinned = Number(new URLSearchParams(location.search).get('q')) || undefined;

const stage = createStage(
  canvas,
  scene,
  (seconds, delta) => {
    // The picture follows the scroll with some weight, so a jump becomes a move.
    at += (timeline.position() - at) * (1 - Math.exp(-delta * 3.2));
    light = Math.min(1, light + delta / 2.6);
    merged = clamp(merged + (at > 6.82 ? delta : -delta) / 2.8, 0, 1);
    settled = clamp(settled + (at > 7.82 ? delta : -delta) / 2.4, 0, 1);
    closed = clamp(closed + (state.authorize === 'none' ? delta : -delta) / 0.7, 0, 1);

    aim(stage.camera, at, seconds, delta);
    const open = smooth(at, 0.22, 0.9);
    world.update(seconds, { light: light * light * (3 - 2 * light), open, refused: closed, presence: 1 });
    traffic.update(delta, { power: smooth(at, 1.4, 1.9) * (1 - smooth(at, 2.15, 2.45)), closed });
    traces.update({ power: smooth(at, 6.45, 6.75) * (1 - smooth(at, 8.25, 8.5)), merged, memory: smooth(at, 7.3, 7.85), settled });

    const crossing = CROSSINGS.includes(Math.floor(at)) ? Math.pow(Math.sin(Math.PI * smooth(at % 1, 0.1, 0.9)), 2) : 0;
    const reading = (stage.camera.aspect < 1 ? READING.tall : READING.wide) * smooth(at, 2.5, 2.9) * (1 - smooth(at, 6.1, 6.5));
    stage.veil(Math.max(crossing * 0.92, reading, 1 - smooth(light, 0, 0.35)));
  },
  pinned,
);
