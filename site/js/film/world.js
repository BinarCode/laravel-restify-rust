// The main set: a dark floor in haze, one light, the slab that carries the definition, and
// the three-leaf screen that opens behind it with the HTTP answer, the OpenAPI operation and
// the MCP tool. One body, three faces.

import * as THREE from 'three';
import { createLabel, createPage } from './type.js';
import { DARK } from './stage.js';

const mix = THREE.MathUtils.lerp;

/** The leaves of the screen, left to right, each with the document it carries. */
export const LEAVES = ['http', 'openapi', 'mcp'];
const LEAF = { width: 2.5, height: 3.7, columns: 42 };
const SLAB = { width: 2.6, height: 3.5, columns: 44 };
/** Where the screen stands, and how far its outer leaves fold towards the viewer. */
const SCREEN = { y: 1.95, z: -2.6, open: 0.62 };

const body = () => new THREE.MeshStandardMaterial({ color: 0x050404, roughness: 0.3, metalness: 0.7 });

/** A dark plate with a page of light on its face and a faint line around it. */
function plate({ width, height, columns }) {
  const group = new THREE.Group();
  const geometry = new THREE.BoxGeometry(width, height, 0.05);
  group.add(new THREE.Mesh(geometry, body()));
  const rim = new THREE.LineSegments(new THREE.EdgesGeometry(geometry), new THREE.LineBasicMaterial({ color: 0x4a3f34, transparent: true, opacity: 0.7 }));
  group.add(rim);
  const page = createPage(width, height, columns);
  page.mesh.position.z = 0.032;
  group.add(page.mesh);
  return { group, page };
}

/** A soft round sprite, for dust. */
function mote() {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 32;
  const context = canvas.getContext('2d');
  const gradient = context.createRadialGradient(16, 16, 0, 16, 16, 16);
  gradient.addColorStop(0, 'rgba(255,255,255,1)');
  gradient.addColorStop(1, 'rgba(255,255,255,0)');
  context.fillStyle = gradient;
  context.fillRect(0, 0, 32, 32);
  return new THREE.CanvasTexture(canvas);
}

export function createWorld(scene) {
  scene.background = new THREE.Color(DARK);
  scene.fog = new THREE.FogExp2(DARK, 0.034);

  // ---------- The floor and the light ----------
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(400, 400), new THREE.MeshStandardMaterial({ color: 0x14110f, roughness: 0.62, metalness: 0.35 }));
  floor.rotation.x = -Math.PI / 2;
  scene.add(floor);

  scene.add(new THREE.HemisphereLight(0x8a7f74, 0x000000, 0.12));
  const key = new THREE.SpotLight(0xffe9d2, 0, 40, 0.5, 1, 1.3);
  key.position.set(0.8, 10, 2.6);
  key.target.position.set(0, 1, 0);
  scene.add(key, key.target);
  const wash = new THREE.SpotLight(0xffd9b8, 0, 40, 0.75, 1, 1.2);
  wash.position.set(-2, 10, 4);
  wash.target.position.set(0, 1.5, SCREEN.z);
  scene.add(wash, wash.target);
  const ember = new THREE.PointLight(0xff5a1e, 0, 14, 1.6);
  ember.position.set(0, 0.5, -4.2);
  scene.add(ember);

  // The light itself, seen in the haze: a cone that is brightest along its axis.
  const shaft = new THREE.Mesh(
    new THREE.ConeGeometry(4.4, 11, 48, 1, true),
    new THREE.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      side: THREE.DoubleSide,
      blending: THREE.AdditiveBlending,
      uniforms: { power: { value: 0 } },
      vertexShader: 'varying vec3 vNormal; varying vec3 vView; varying float vHeight; void main() { vHeight = uv.y; vec4 p = modelViewMatrix * vec4(position, 1.0); vNormal = normalize(normalMatrix * normal); vView = normalize(-p.xyz); gl_Position = projectionMatrix * p; }',
      fragmentShader: 'uniform float power; varying vec3 vNormal; varying vec3 vView; varying float vHeight; void main() { float facing = pow(abs(dot(normalize(vNormal), normalize(vView))), 2.5); gl_FragColor = vec4(vec3(1.0, 0.88, 0.74) * facing * smoothstep(0.0, 0.5, vHeight) * (1.0 - vHeight * 0.4) * 0.05 * power, 1.0); }',
    }),
  );
  shaft.position.set(0.6, 5.5, 1.6);
  shaft.rotation.z = 0.06;
  scene.add(shaft);

  const DUST = 700;
  const places = new Float32Array(DUST * 3);
  for (let i = 0; i < DUST; i += 1) places.set([(Math.random() - 0.5) * 30, Math.random() * 7, (Math.random() - 0.5) * 30], i * 3);
  const dustGeometry = new THREE.BufferGeometry();
  dustGeometry.setAttribute('position', new THREE.BufferAttribute(places, 3));
  const dust = new THREE.Points(dustGeometry, new THREE.PointsMaterial({ map: mote(), size: 0.05, color: 0xffe2c4, transparent: true, opacity: 0.5, depthWrite: false, blending: THREE.AdditiveBlending }));
  scene.add(dust);

  // What the code's own light does to the floor in front of it.
  const spill = new THREE.Mesh(new THREE.PlaneGeometry(9, 9), new THREE.MeshBasicMaterial({ map: mote(), color: 0xff9a5c, transparent: true, opacity: 0, depthWrite: false, blending: THREE.AdditiveBlending }));
  spill.rotation.x = -Math.PI / 2;
  scene.add(spill);

  // ---------- The definition, and the screen behind it ----------
  const slab = plate(SLAB);
  scene.add(slab.group);

  const screen = new THREE.Group();
  screen.position.set(0, SCREEN.y, SCREEN.z);
  scene.add(screen);
  const leaves = {};
  const hinges = [];
  LEAVES.forEach((name, i) => {
    const leaf = plate(LEAF);
    const label = createLabel(name === 'openapi' ? 'OpenAPI' : name, 0.16);
    label.position.set(-LEAF.width / 2, LEAF.height / 2 + 0.2, 0);
    leaf.group.add(label);
    leaves[name] = { ...leaf, label };
    if (i === 1) {
      screen.add(leaf.group);
      return;
    }
    // An outer leaf turns on the edge it shares with the middle one.
    const side = i === 0 ? -1 : 1;
    const hinge = new THREE.Group();
    hinge.position.x = (side * LEAF.width) / 2;
    leaf.group.position.x = (side * LEAF.width) / 2;
    hinge.add(leaf.group);
    screen.add(hinge);
    hinges.push({ hinge, side });
  });

  // Three threads of light from the definition to its three faces.
  const threads = new THREE.LineSegments(
    new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(new Float32Array(18), 3)),
    new THREE.LineBasicMaterial({ color: 0xff8a4a, transparent: true, opacity: 0, blending: THREE.AdditiveBlending, depthWrite: false }),
  );
  threads.frustumCulled = false;
  scene.add(threads);
  const from = new THREE.Vector3();
  const to = new THREE.Vector3();

  return {
    /** Writes the four documents of js/exhibit/model.js on the slab and the leaves. */
    write(documents) {
      slab.page.write(documents.definition.lines);
      for (const name of LEAVES) leaves[name].page.write(documents[name].lines);
    },

    /**
     * `light` is the opening fade (0 to 1), `open` how far the screen has opened, `refused`
     * how much the leaves glow as a refusal, `presence` how lit the set is.
     */
    update(seconds, { light, open, refused, presence }) {
      const eased = open * open * (3 - 2 * open);
      key.intensity = 260 * light * presence * (1 - 0.65 * eased);
      wash.intensity = 210 * eased * presence;
      ember.intensity = (4 + 26 * refused) * eased * presence;
      shaft.material.uniforms.power.value = light * presence;
      dust.rotation.y = seconds * 0.008;
      dust.position.y = Math.sin(seconds * 0.11) * 0.15;

      // The slab stands alone, then lies back like a lectern in front of the screen.
      slab.group.position.set(0, mix(1.9, 0.66, eased), mix(0, 2.3, eased));
      slab.group.rotation.x = mix(0, -1.02, eased);
      slab.group.scale.setScalar(mix(1, 0.74, eased));
      slab.page.material.uniforms.reveal.value = light;
      spill.position.set(0, 0.02, slab.group.position.z + 1.4);
      spill.material.opacity = 0.16 * light * presence;

      // The screen stands folded in the dark behind the slab, far enough back for its leaves to open.
      screen.position.z = mix(SCREEN.z - 0.7, SCREEN.z, eased);
      screen.visible = open > 0.01;
      for (const { hinge, side } of hinges) hinge.rotation.y = -side * mix(Math.PI * 0.985, SCREEN.open, eased);
      LEAVES.forEach((name, i) => {
        const { page, label } = leaves[name];
        const shown = THREE.MathUtils.smoothstep(open, 0.5 + i * 0.08, 0.9 + i * 0.05);
        page.material.uniforms.reveal.value = shown;
        page.material.uniforms.tint.value.setRGB(1, mix(1, 0.62, refused), mix(1, 0.42, refused));
        label.material.uniforms.reveal.value = shown;
      });

      const points = threads.geometry.attributes.position;
      slab.group.getWorldPosition(from);
      LEAVES.forEach((name, i) => {
        leaves[name].group.getWorldPosition(to);
        points.setXYZ(i * 2, from.x + (i - 1) * 0.5, from.y + 0.9 * eased, from.z - 1.1 * eased);
        points.setXYZ(i * 2 + 1, to.x, to.y - LEAF.height / 2, to.z + 0.03);
      });
      points.needsUpdate = true;
      threads.material.opacity = eased * presence * (0.22 + 0.06 * Math.sin(seconds * 1.3));
    },

    /** The middle of each leaf in the world, for what travels to it. */
    targets() {
      scene.updateMatrixWorld();
      return LEAVES.map((name) => leaves[name].group.getWorldPosition(new THREE.Vector3()));
    },
  };
}
