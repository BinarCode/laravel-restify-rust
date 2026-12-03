// The renderer, the camera and the finish of the picture: bloom, grain, a vignette and a
// little colour fringing at the corners. It watches its own frame time and gives up quality
// before it gives up smoothness: first resolution, then the bloom.

import * as THREE from 'three';
import { EffectComposer } from '../../vendor/three/addons/postprocessing/EffectComposer.js';
import { OutputPass } from '../../vendor/three/addons/postprocessing/OutputPass.js';
import { RenderPass } from '../../vendor/three/addons/postprocessing/RenderPass.js';
import { ShaderPass } from '../../vendor/three/addons/postprocessing/ShaderPass.js';
import { UnrealBloomPass } from '../../vendor/three/addons/postprocessing/UnrealBloomPass.js';

export const DARK = 0x070605;

const Finish = {
  uniforms: { tDiffuse: { value: null }, time: { value: 0 }, veil: { value: 0 } },
  vertexShader: 'varying vec2 vUv; void main() { vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }',
  fragmentShader: `
    uniform sampler2D tDiffuse; uniform float time; uniform float veil;
    varying vec2 vUv;
    float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233)) + time) * 43758.5453); }
    void main() {
      vec2 centred = vUv - 0.5;
      float far = dot(centred, centred);
      vec2 fringe = centred * far * 0.005;
      vec3 colour = vec3(texture2D(tDiffuse, vUv + fringe).r, texture2D(tDiffuse, vUv).g, texture2D(tDiffuse, vUv - fringe).b);
      colour *= mix(1.0, 0.28, smoothstep(0.08, 0.62, far));
      colour += (hash(gl_FragCoord.xy) - 0.5) * 0.02;
      gl_FragColor = vec4(max(colour, 0.0) * (1.0 - veil), 1.0);
    }`,
};

/**
 * Starts rendering `scene` on `canvas`. `frame(seconds, delta)` runs before each picture.
 * `pinned` fixes the quality (2 with bloom, 1 without); otherwise it adapts.
 */
export function createStage(canvas, scene, frame, pinned) {
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: false, powerPreference: 'high-performance' });
  renderer.setClearColor(DARK);
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.05;

  const camera = new THREE.PerspectiveCamera(32, 1, 0.1, 140);
  // The picture is kept in half floats, so that what is brighter than white can bloom, and is
  // multisampled, so that thin lines stay clean.
  const composer = new EffectComposer(renderer, new THREE.WebGLRenderTarget(1, 1, { type: THREE.HalfFloatType, samples: 4 }));
  const bloom = new UnrealBloomPass(new THREE.Vector2(1, 1), 0.42, 0.6, 0.88);
  const finish = new ShaderPass(Finish);
  composer.addPass(new RenderPass(scene, camera));
  composer.addPass(bloom);
  composer.addPass(finish);
  composer.addPass(new OutputPass());

  let quality = pinned ?? 2;
  let ratio = Math.min(window.devicePixelRatio, 1.5);

  function resize() {
    const { clientWidth: width, clientHeight: height } = canvas;
    renderer.setPixelRatio(ratio);
    renderer.setSize(width, height, false);
    composer.setPixelRatio(ratio);
    composer.setSize(width, height);
    camera.aspect = width / height;
    // A tall window needs a wider lens to hold the same scene.
    camera.fov = camera.aspect < 1 ? 46 : 32;
    camera.updateProjectionMatrix();
  }
  new ResizeObserver(resize).observe(canvas);
  resize();

  // Slow frames, counted over a second or so, cost first resolution and then the bloom.
  let slow = 0;
  let counted = 0;
  function judge(delta) {
    if (pinned || delta > 0.25) return;
    counted += 1;
    if (delta > 1 / 38) slow += 1;
    if (counted < 70) return;
    if (slow > 35) {
      if (ratio > 1) ratio = 1;
      else quality = 1;
      resize();
    }
    slow = 0;
    counted = 0;
  }

  let last = 0;
  let running = false;
  function tick(now) {
    if (!running) return;
    requestAnimationFrame(tick);
    const seconds = now / 1000;
    const delta = Math.min(0.1, seconds - last || 0.016);
    last = seconds;
    judge(delta);
    frame(seconds, delta);
    finish.uniforms.time.value = seconds % 10;
    if (quality === 2) composer.render(delta);
    else renderer.render(scene, camera);
  }
  function run() {
    const should = !document.hidden;
    if (should && !running) {
      running = true;
      last = 0;
      requestAnimationFrame(tick);
    }
    running = should;
  }
  document.addEventListener('visibilitychange', run);
  run();

  return {
    camera,
    /** Darkens the whole picture: 0 is clear, 1 is black. Without the finish pass, the canvas fades instead. */
    veil(amount) {
      finish.uniforms.veil.value = amount;
      canvas.style.opacity = quality === 2 ? '' : String(1 - amount);
    },
  };
}
