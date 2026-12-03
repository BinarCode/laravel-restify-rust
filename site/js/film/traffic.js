// Requests, as streaks of light. They come from two places, a person and an AI agent, and
// head for the three faces of the screen. All of them cross one line on the floor, which is
// `authorize`. Those it refuses stop there, whichever way they came.

import * as THREE from 'three';
import { createLabel } from './type.js';

const COUNT = 48;
/** Where the line lies, and where requests come from. */
const LINE = 4.3;
const START = 17;
const ALLOWED = new THREE.Color(0.95, 0.82, 0.66);
const REFUSED = new THREE.Color(2.4, 0.5, 0.12);

export function createTraffic(scene, targets) {
  const group = new THREE.Group();
  scene.add(group);

  const streaks = new THREE.InstancedMesh(
    new THREE.BoxGeometry(0.014, 0.014, 1),
    new THREE.MeshBasicMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false }),
    COUNT,
  );
  streaks.frustumCulled = false;
  group.add(streaks);

  // The line: a bright seam in the floor, and a faint curtain of light above it.
  const seam = new THREE.Mesh(new THREE.PlaneGeometry(11, 0.03), new THREE.MeshBasicMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false }));
  seam.rotation.x = -Math.PI / 2;
  seam.position.set(0, 0.012, LINE);
  const curtain = new THREE.Mesh(
    new THREE.PlaneGeometry(11, 3.4),
    new THREE.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      side: THREE.DoubleSide,
      blending: THREE.AdditiveBlending,
      uniforms: { colour: { value: new THREE.Color() }, power: { value: 0 } },
      vertexShader: 'varying vec2 vUv; void main() { vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }',
      fragmentShader: 'uniform vec3 colour; uniform float power; varying vec2 vUv; void main() { float side = smoothstep(0.0, 0.2, vUv.x) * smoothstep(1.0, 0.8, vUv.x); gl_FragColor = vec4(colour * pow(1.0 - vUv.y, 3.0) * side * power, 1.0); }',
    }),
  );
  curtain.position.set(0, 1.7, LINE);
  group.add(seam, curtain);

  const origins = [-3.4, 3.4];
  ['A person', 'An AI agent'].forEach((text, i) => {
    const label = createLabel(text, 0.13);
    label.rotation.x = -Math.PI / 2;
    label.position.set(origins[i] - 0.55, 0.02, 8.6);
    group.add(label);
  });

  const requests = Array.from({ length: COUNT }, (_, i) => ({ from: new THREE.Vector3(), to: new THREE.Vector3(), travelled: 0, speed: 1, refused: false, held: 0, delay: i * 0.15 }));
  let aims = null;

  function launch(request, refusing) {
    aims ??= targets();
    const aim = aims[Math.floor(Math.random() * aims.length)];
    request.from.set(origins[Math.floor(Math.random() * 2)] + (Math.random() - 0.5) * 1.2, 0.35 + Math.random() * 1.5, START);
    request.to.set(aim.x + (Math.random() - 0.5) * 1.6, aim.y + (Math.random() - 0.5) * 2.6, aim.z + 0.1);
    request.travelled = 0;
    request.speed = 0.2 + Math.random() * 0.14;
    request.refused = Math.random() < refusing;
    request.held = 0;
  }

  const pose = new THREE.Object3D();
  const at = new THREE.Vector3();
  const colour = new THREE.Color();

  return {
    /** `power` is how visible the shot is (0 to 1); `closed` is how firmly `authorize` refuses (0 to 1). */
    update(delta, { power, closed }) {
      group.visible = power > 0.01;
      if (!group.visible) return;
      const lineColour = colour.copy(ALLOWED).lerp(REFUSED, closed);
      seam.material.color.copy(lineColour).multiplyScalar(power * 1.4);
      curtain.material.uniforms.colour.value.copy(lineColour);
      curtain.material.uniforms.power.value = power * (0.05 + 0.1 * closed);

      requests.forEach((request, i) => {
        if (request.delay > 0) {
          request.delay -= delta;
          if (request.delay <= 0) launch(request, closed);
        }
        const span = request.from.distanceTo(request.to) || 1;
        // The share of its way at which this request meets the line.
        const line = (START - LINE) / (START - request.to.z);
        // Once `authorize` is gone, a request still on its way is refused too.
        if (closed > 0.5 && request.travelled < line) request.refused = true;
        const stopped = request.refused && request.travelled >= line;
        if (stopped) request.held += delta;
        else request.travelled += (request.speed * delta * 20) / span;
        if (request.travelled >= 1 || request.held > 0.9) launch(request, closed > 0.5 ? 1 : 0.28);

        at.lerpVectors(request.from, request.to, Math.min(request.travelled, request.refused ? line : 1));
        pose.position.copy(at);
        pose.lookAt(request.to);
        // A refused request shortens to a point and goes out.
        const fade = stopped ? Math.max(0, 1 - request.held / 0.9) : 1;
        pose.scale.set(1, 1, request.delay > 0 ? 0 : 1.3 * fade * fade + 0.02);
        pose.updateMatrix();
        streaks.setMatrixAt(i, pose.matrix);
        streaks.setColorAt(i, colour.copy(stopped ? REFUSED : ALLOWED).multiplyScalar(power * (stopped ? fade : 1)));
      });
      streaks.instanceMatrix.needsUpdate = true;
      streaks.instanceColor.needsUpdate = true;
    },
  };
}
