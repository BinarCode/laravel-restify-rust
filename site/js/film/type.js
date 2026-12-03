// Type in the film: code painted on a canvas and shown as light. A page is a grid of monospace
// characters; a label is a few spaced capitals. Both glow through one shader, which can
// reveal a page from the top with a bright edge, and lets its last lines fade out.

import * as THREE from 'three';

const MONO = 'ui-monospace, "SF Mono", SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace';
const SANS = 'system-ui, -apple-system, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif';

/** The colour of each kind of segment that js/exhibit/text.js produces. */
const INK = { '': '#e6dccd', k: '#ffffff', s: '#e2b083', p: '#e6dccd', c: '#8b8072', m: '#ff8648' };

function texture(canvas) {
  const map = new THREE.CanvasTexture(canvas);
  map.colorSpace = THREE.SRGBColorSpace;
  map.anisotropy = 8;
  return map;
}

/** A material that shows a painted texture as light. `reveal` runs from 0 (dark) to 1 (all shown). */
export function glow(map, { gain = 1.3, fade = 0.1 } = {}) {
  return new THREE.ShaderMaterial({
    transparent: true,
    depthWrite: false,
    uniforms: { map: { value: map }, reveal: { value: 1 }, gain: { value: gain }, fade: { value: fade }, tint: { value: new THREE.Color(1, 1, 1) } },
    vertexShader: 'varying vec2 vUv; void main() { vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }',
    fragmentShader: `
      uniform sampler2D map; uniform float reveal; uniform float gain; uniform float fade; uniform vec3 tint;
      varying vec2 vUv;
      void main() {
        vec4 ink = texture2D(map, vUv);
        float y = 1.0 - vUv.y;
        float front = reveal * 1.08;
        float shown = 1.0 - smoothstep(front - 0.05, front, y);
        // The edge of the reveal is a line of light that crosses the page.
        float edge = smoothstep(0.035, 0.0, abs(y - front)) * step(0.002, reveal) * step(reveal, 0.998);
        float alpha = ink.a * shown * smoothstep(0.0, fade, vUv.y) + edge * 0.55;
        gl_FragColor = vec4(mix(ink.rgb * tint * gain, vec3(2.4, 1.5, 0.9), edge), alpha);
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  });
}

/**
 * A page of code for a plane `width` by `height`: returns `{ mesh, write(lines) }`, where a
 * line is a list of [text, kind] segments. Lines that don't fit are left out.
 */
export function createPage(width, height, columns) {
  const canvas = document.createElement('canvas');
  canvas.width = 1024;
  canvas.height = Math.round((1024 * height) / width);
  const context = canvas.getContext('2d');
  const margin = 56;
  const cell = (canvas.width - margin * 2) / columns;
  const size = cell / 0.6;
  const leading = size * 1.5;
  const rows = Math.floor((canvas.height - margin * 2) / leading);
  const map = texture(canvas);
  const material = glow(map);
  const mesh = new THREE.Mesh(new THREE.PlaneGeometry(width, height), material);

  function write(lines) {
    context.clearRect(0, 0, canvas.width, canvas.height);
    context.textBaseline = 'middle';
    lines.slice(0, rows).forEach((line, row) => {
      let column = 0;
      for (const [text, kind] of line) {
        context.font = `${kind === 'k' ? 600 : 400} ${size}px ${MONO}`;
        context.fillStyle = INK[kind] ?? INK[''];
        // One character at a time keeps the grid exact in every font.
        for (const character of text) {
          if (character !== ' ') context.fillText(character, margin + column * cell, margin + (row + 0.5) * leading);
          column += 1;
        }
      }
    });
    map.needsUpdate = true;
  }

  return { mesh, material, write };
}

/** A small label in spaced capitals, `height` tall, with its left edge at the mesh's origin. */
export function createLabel(text, height = 0.11, colour = '#b3a797') {
  const canvas = document.createElement('canvas');
  const context = canvas.getContext('2d');
  const font = `600 44px ${SANS}`;
  context.font = font;
  context.letterSpacing = '9px';
  canvas.width = Math.ceil(context.measureText(text.toUpperCase()).width) + 12;
  canvas.height = 64;
  context.font = font;
  context.letterSpacing = '9px';
  context.textBaseline = 'middle';
  context.fillStyle = colour;
  context.fillText(text.toUpperCase(), 0, 34);
  const width = (height * canvas.width) / canvas.height;
  const geometry = new THREE.PlaneGeometry(width, height);
  geometry.translate(width / 2, 0, 0);
  return new THREE.Mesh(geometry, glow(texture(canvas), { gain: 1.1, fade: 0 }));
}
