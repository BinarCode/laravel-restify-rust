// The second set, away from the first: the proof and the memory.
//
// The proof is two traces of the same requests, one recorded from Restify for PHP and one
// replayed against the Rust version. Each bar is one recorded request, grouped as the
// recordings in oracle/cassettes are (RECORDINGS, which site/tools/build.py writes). The traces slide over each other until they are one.
//
// The memory is four pairs of beams, one pair per kind of request, whose lengths are the
// server's peak memory with the endpoint written by hand and with Restify. Each Restify beam
// comes down onto its pair, and an upright line marks the highest peak of any test.

import * as THREE from 'three';
import { createLabel } from './type.js';

/** Where this set stands in the world. */
export const FAR = 64;

/** The number of requests in each recording of oracle/cassettes, in the folder's order. Written by site/tools/build.py. */
const RECORDINGS = [19, 38, 10, 14, 11, 14, 14, 10, 29, 20, 9, 11, 8, 30, 12, 11, 12, 14, 54, 11, 44, 19, 16, 8, 23, 4, 10, 3, 5, 4, 8, 30, 29, 53, 9, 11, 17, 12, 12, 11, 18];
const WIDTH = 15;
const GAP = 0.13;
const LEVEL = 1.55;
/**
 * The server's peak memory in MiB, by hand and with Restify: the median of three runs at 50
 * connections, from the "After the changes" table of bench/README.md.
 */
const MEMORY = [
  { name: 'Show one record', byHand: 36.2, restify: 37.0 },
  { name: 'Create one record', byHand: 38.3, restify: 38.1 },
  { name: 'A page of 15', byHand: 37.6, restify: 37.0 },
  { name: 'A page of 100', byHand: 38.6, restify: 37.5 },
];
/** The highest peak of any test, in MiB: "In short" in bench/README.md. */
const PEAK = 45;
/** Where the beams start, and the length of 1 MiB. */
const START = -5.5;
const MIB = 10.2 / PEAK;

const mix = THREE.MathUtils.lerp;
const noise = (i) => Math.abs(Math.sin(i * 127.1 + 311.7) * 43758.5453) % 1;

export function createTraces(scene) {
  const group = new THREE.Group();
  group.position.x = FAR;
  scene.add(group);

  // This set has its own light, low and warm, so its floor is there.
  const lamp = new THREE.SpotLight(0xffd2a8, 0, 40, 0.8, 1, 1.2);
  lamp.position.set(0, 9, 5);
  lamp.target.position.set(0, 0, 0);
  group.add(lamp, lamp.target);

  const total = RECORDINGS.reduce((sum, count) => sum + count, 0);
  const pitch = (WIDTH - GAP * (RECORDINGS.length - 1)) / total;
  const bars = [];
  let x = -WIDTH / 2;
  RECORDINGS.forEach((count) => {
    for (let i = 0; i < count; i += 1) {
      bars.push({ x, height: 0.12 + Math.pow(noise(bars.length), 1.6) * 1.25 });
      x += pitch;
    }
    x += GAP;
  });

  const trace = (colour) => {
    const mesh = new THREE.InstancedMesh(new THREE.BoxGeometry(1, 1, 1), new THREE.MeshBasicMaterial({ color: colour, transparent: true, blending: THREE.AdditiveBlending, depthWrite: false }), total);
    mesh.frustumCulled = false;
    group.add(mesh);
    return mesh;
  };
  const php = trace(0xffffff);
  const rust = trace(0xffffff);
  const PHP = new THREE.Color(0.4, 0.37, 0.33);
  const RUST = new THREE.Color(0.95, 0.3, 0.09);
  const ONE = new THREE.Color(0.85, 0.72, 0.54);

  const tag = (text, height = 0.17, colour = undefined) => {
    const label = createLabel(text, height, colour);
    group.add(label);
    return label;
  };
  const phpLabel = tag('Restify for PHP, recorded');
  const rustLabel = tag('Restify for Rust, replayed');

  const light = () => new THREE.MeshBasicMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false });
  const beam = () => {
    const geometry = new THREE.BoxGeometry(1, 0.05, 0.05);
    geometry.translate(0.5, 0, 0);
    const mesh = new THREE.Mesh(geometry, light());
    group.add(mesh);
    return mesh;
  };
  const rows = MEMORY.map((row, i) => ({
    ...row,
    y: LEVEL + 0.78 - i * 0.44,
    hand: beam(),
    ours: beam(),
    label: tag(row.name, 0.12),
  }));
  const caption = tag('Peak memory at 50 connections, by hand and with Restify', 0.12);
  caption.position.set(START, rows[0].y + 0.5, 0);

  // The scale under the beams, from 0 to the highest peak of any test.
  const bottom = rows[rows.length - 1].y - 0.32;
  const scale = new THREE.Group();
  for (const [width, height, x] of [[PEAK * MIB, 0.008, START + (PEAK * MIB) / 2], [0.008, 0.09, START], [0.008, 0.09, START + PEAK * MIB]]) {
    scale.add(new THREE.Mesh(new THREE.BoxGeometry(width, height, 0.008), light()));
    scale.children.at(-1).position.set(x, bottom, 0);
  }
  group.add(scale);
  const zero = tag('0', 0.12);
  zero.position.set(START - 0.02, bottom - 0.19, 0);
  const ceilingLabel = tag(`${PEAK} MiB, the highest peak of any test`, 0.12);
  // A label's left edge is its origin, so this one moves left by its own width to end at the mark.
  ceilingLabel.position.set(START + PEAK * MIB - ceilingLabel.geometry.parameters.width + 0.04, bottom - 0.19, 0);

  const pose = new THREE.Object3D();
  const colour = new THREE.Color();

  function place(mesh, { dx, dy, dz, flat, tint, power }) {
    bars.forEach((bar, i) => {
      pose.position.set(bar.x + dx, LEVEL + dy, dz);
      pose.scale.set(pitch * 0.5, mix(bar.height, 0.02, flat), 0.02);
      pose.updateMatrix();
      mesh.setMatrixAt(i, pose.matrix);
    });
    mesh.instanceMatrix.needsUpdate = true;
    mesh.material.color.copy(tint).multiplyScalar(power);
  }

  return {
    /**
     * `power` is how visible the set is, `merged` how far the two traces have come together,
     * `memory` how far the shot of the memory has taken over, and `settled` how far each
     * Restify beam has come down onto its pair (all 0 to 1).
     */
    update({ power, merged, memory, settled }) {
      group.visible = power > 0.01;
      if (!group.visible) return;
      lamp.intensity = 130 * power;
      const apart = 1 - merged * merged * (3 - 2 * merged);
      const one = Math.pow(merged, 6);
      const shown = power * (1 - memory);
      place(php, { dx: 0, dy: -0.95 * apart, dz: 0, flat: memory, tint: colour.copy(PHP).lerp(ONE, one), power: shown });
      place(rust, { dx: -1.1 * apart, dy: 0.95 * apart, dz: 0.5 * apart, flat: memory, tint: colour.copy(RUST).lerp(ONE, one), power: shown });

      phpLabel.position.set(-WIDTH / 2, LEVEL - 0.95 * apart - 0.95, 0);
      rustLabel.position.set(-WIDTH / 2 - 1.1 * apart, LEVEL + 0.95 * apart + 0.95, 0.5 * apart);
      phpLabel.material.uniforms.gain.value = rustLabel.material.uniforms.gain.value = 1.1 * shown * apart;

      // Each Restify beam starts a little above its pair and comes down onto it, as the traces did.
      const lift = 0.1 * (1 - settled * settled * (3 - 2 * settled));
      const blend = Math.pow(settled, 4);
      // Two beams share each line, so each gives half the light one beam alone would.
      const glow = power * memory * 1.05;
      for (const { byHand, restify, y, hand, ours, label } of rows) {
        hand.position.set(START, y, 0);
        hand.scale.x = Math.max(0.001, byHand * MIB * memory);
        hand.material.color.copy(PHP).lerp(ONE, blend).multiplyScalar(glow);
        ours.position.set(START, y + lift, 0);
        ours.scale.x = Math.max(0.001, restify * MIB * memory);
        ours.material.color.copy(RUST).lerp(ONE, blend).multiplyScalar(glow);
        label.position.set(START, y + 0.2, 0);
        label.material.uniforms.gain.value = 1.1 * power * memory;
      }
      for (const mark of scale.children) mark.material.color.copy(ONE).multiplyScalar(0.5 * power * memory);
      for (const label of [caption, zero, ceilingLabel]) label.material.uniforms.gain.value = 1.2 * power * memory;
    },
  };
}
