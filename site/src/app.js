// The page: which part of the venue is in view, the controls, the curve and the downloads.
import { createStage } from './stage.js';
import { load, Player, shot } from './show.js';

const $ = (s, at = document) => at.querySelector(s), $$ = (s, at = document) => [...at.querySelectorAll(s)];
const words = JSON.parse(document.body.dataset.words);
const calm = matchMedia('(prefers-reduced-motion: reduce)');
const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
const smooth = (v) => v * v * (3 - 2 * v);
const mix = (a, b, k) => (Array.isArray(a) ? a.map((v, i) => mix(v, b[i], k)) : a + (b - a) * k);

// ---- Downloads -------------------------------------------------------------
const system = (() => {
  const agent = navigator.userAgent, name = navigator.userAgentData?.platform || navigator.platform || '';
  if (navigator.userAgentData?.mobile || /android|iphone|ipad|ipod/i.test(agent) || (/mac/i.test(name) && navigator.maxTouchPoints > 1)) return 'mobile';
  if (/mac/i.test(name)) return 'mac';
  if (/win/i.test(name)) return 'windows';
  return /linux|x11|cros/i.test(name + agent) ? 'linux' : null;
})();
for (const a of $$('[data-get]')) a.textContent = words.get[system] || words.get.other;
const mine = $(`[data-os="${system}"]`);
if (mine) { mine.classList.add('mine'); $('small', mine).hidden = false; mine.parentNode.prepend(mine); }
if (system === 'mobile') $('.mobile')?.removeAttribute('hidden');

// ---- The three parts of the app --------------------------------------------
const tabs = $$('[role=tab]');
if (tabs.length) {
  const open = (tab) => tabs.forEach((t) => {
    const on = t === tab;
    t.setAttribute('aria-selected', on); t.tabIndex = on ? 0 : -1;
    $(`#${t.getAttribute('aria-controls')}`).hidden = !on;
  });
  $('[role=tablist]').hidden = false;
  tabs.forEach((t, i) => {
    t.addEventListener('click', () => open(t));
    t.addEventListener('keydown', (e) => {
      const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
      if (step) { const next = tabs[(i + step + tabs.length) % tabs.length]; open(next); next.focus(); }
    });
  });
  open(tabs.find((t) => `#${t.getAttribute('aria-controls')}` === location.hash) || tabs[0]);
}

// ---- The curve -------------------------------------------------------------
const START = [[0, 0.12], [0.25, 1], [0.5, 0.3], [0.75, 0.05]];
const curve = {
  points: START.map((p) => [...p]),
  /** Brightness at a time from 0 to 1. The curve closes into itself. */
  at(t) {
    const p = this.points, n = p.length;
    t = ((t % 1) + 1) % 1;
    let i = p.findLastIndex((q) => q[0] <= t); if (i < 0) i = n - 1;
    const a = p[i], b = p[(i + 1) % n], span = ((b[0] - a[0]) + 1) % 1 || 1;
    return mix(a[1], b[1], smooth((((t - a[0]) + 1) % 1) / span));
  },
};
const drawing = (() => {
  const box = $('#curve'), t = words.curve, NS = 'http://www.w3.org/2000/svg';
  if (!box) return null;
  const svg = document.createElementNS(NS, 'svg'), line = document.createElementNS(NS, 'path'), area = document.createElementNS(NS, 'path');
  line.setAttribute('class', 'line'); area.setAttribute('class', 'area'); svg.append(area, line); svg.setAttribute('aria-hidden', 'true'); box.append(svg);
  let w = 1, h = 1;
  const dots = Array.from({ length: 16 }, () => { const c = document.createElementNS(NS, 'circle'); c.setAttribute('class', 'rider'); svg.append(c); return c; });
  const grips = curve.points.map((_, i) => {
    const b = document.createElement('button');
    b.type = 'button'; b.className = 'grip'; b.setAttribute('role', 'slider'); b.setAttribute('aria-valuemin', 0); b.setAttribute('aria-valuemax', 100);
    box.append(b);
    const set = (x, y) => {
      const p = curve.points, low = i ? p[i - 1][0] + 0.04 : 0, high = i < p.length - 1 ? p[i + 1][0] - 0.04 : 0.98;
      p[i] = [i ? clamp(x, low, high) : 0, clamp(y)]; show();
    };
    b.addEventListener('pointerdown', (e) => { b.setPointerCapture(e.pointerId); b.classList.add('held'); });
    b.addEventListener('pointermove', (e) => { if (b.hasPointerCapture(e.pointerId)) { const r = box.getBoundingClientRect(); set((e.clientX - r.left) / r.width, 1 - (e.clientY - r.top) / r.height); } });
    for (const n of ['pointerup', 'pointercancel']) b.addEventListener(n, () => b.classList.remove('held'));
    b.addEventListener('keydown', (e) => {
      const d = { ArrowUp: [0, 0.05], ArrowDown: [0, -0.05], ArrowLeft: [-0.02, 0], ArrowRight: [0.02, 0] }[e.key];
      if (d) { e.preventDefault(); set(curve.points[i][0] + d[0], curve.points[i][1] + d[1]); }
    });
    return b;
  });
  function show() {
    let d = '';
    for (let i = 0; i <= 160; i++) d += `${i ? 'L' : 'M'}${(i / 160 * w).toFixed(1)} ${((1 - curve.at(i === 160 ? 0 : i / 160)) * h).toFixed(1)}`;
    line.setAttribute('d', d); area.setAttribute('d', `${d}L${w} ${h}L0 ${h}Z`);
    curve.points.forEach(([x, y], i) => {
      const b = grips[i], level = Math.round(y * 100);
      b.style.left = `${x * 100}%`; b.style.top = `${(1 - y) * 100}%`;
      b.setAttribute('aria-valuenow', level);
      b.setAttribute('aria-valuetext', `${level} %`);
      b.setAttribute('aria-label', `${t.point} ${i + 1} ${t.of} ${curve.points.length}, ${t.level}`);
    });
  }
  new ResizeObserver(() => { w = box.clientWidth; h = box.clientHeight; svg.setAttribute('viewBox', `0 0 ${w} ${h}`); show(); }).observe(box);
  $('#again').addEventListener('click', () => { curve.points = START.map((p) => [...p]); show(); });
  return {
    /** One dot for each lamp of the back row, at the place on the curve that it is playing now. */
    ride(times) { dots.forEach((c, i) => { const on = i < times.length; c.toggleAttribute('hidden', !on); if (on) { const x = ((times[i] % 1) + 1) % 1; c.setAttribute('cx', x * w); c.setAttribute('cy', (1 - curve.at(x)) * h); c.setAttribute('r', 5); } }); },
  };
})();

// ---- The venue -------------------------------------------------------------
const canvas = $('#stage'), scenes = $$('.scene');
let stage = null;
if (canvas && 'DecompressionStream' in window) { try { stage = createStage(canvas); } catch (e) { console.warn(e); } }

const flat = (e) => { if (e) console.warn(e); document.body.classList.add('flat'); };
if (stage) run().catch(flat); else flat();
canvas?.addEventListener('webglcontextlost', () => { stage = null; flat(); });

async function run() {
  const player = new Player();
  const pads = $$('[data-go]'), venues = $$('[data-rig]'), tags = $('#tags'), dmx = $('#dmx'), ink = dmx.getContext('2d');
  let rig = null, current = -1, pointer = null, slow = 0, last = 0, turn = 0, labels = [];

  async function use(name) {
    const next = await load(name);
    rig = next; player.use(rig); stage.rig = rig; stage.quality = 1; slow = 0;
    venues.forEach((b) => b.setAttribute('aria-pressed', b.dataset.rig === name));
    tags.replaceChildren();
    labels = rig.lights.filter((l) => l.kind === 'head' && !l.front && !l.floor).map((l, i) => {
      const tag = document.createElement('div'), bar = document.createElement('i');
      tag.className = 'tag'; tag.innerHTML = `<b>MH${i + 1}</b><span>${Math.floor(l.at / 512) + 1}.${String(l.at % 512 + 1).padStart(3, '0')}</span>`;
      tag.append(bar); tags.append(tag);
      return { l, tag, bar };
    });
  }
  const go = (i) => { player.go(i); pads.forEach((b) => b.setAttribute('aria-pressed', +b.dataset.go === i)); };

  venues.forEach((b) => b.addEventListener('click', () => use(b.dataset.rig).catch(console.warn)));
  pads.forEach((b) => b.addEventListener('click', () => go(+b.dataset.go)));
  $('#freeze').addEventListener('click', (e) => { player.still = !player.still; e.currentTarget.setAttribute('aria-pressed', player.still); });
  $('#blackout').addEventListener('click', (e) => { player.dark = !player.dark; e.currentTarget.setAttribute('aria-pressed', player.dark); });
  addEventListener('pointermove', (e) => { if (e.pointerType === 'mouse') pointer = [e.clientX / innerWidth, e.clientY / innerHeight]; }, { passive: true });
  addEventListener('pointerdown', (e) => { if (!e.target.closest('a, button')) pointer = [e.clientX / innerWidth, e.clientY / innerHeight]; }, { passive: true });

  // Where the page is: a scene stays while its words stand still, and the camera travels in between.
  function place() {
    const y = scrollY, vh = innerHeight;
    let a = 0, k = 0;
    scenes.forEach((s, i) => {
      if (i === 0) return;
      const from = s.offsetTop - vh, was = scenes[i - 1];
      // The way between two scenes that lie apart is not seen.
      const start = Math.max(from, was.offsetTop + was.offsetHeight - vh);
      const apart = from > was.offsetTop + was.offsetHeight;
      if (y >= start) { a = i - 1; k = apart ? 1 : clamp((y - start) / Math.max(1, s.offsetTop - start)); }
    });
    return { a, b: Math.min(a + 1, scenes.length - 1), k };
  }
  const covered = () => { const d = $('.day').getBoundingClientRect(); return d.top <= 0 && d.bottom >= innerHeight; };

  function camera(at, time) {
    const w = innerWidth, h = innerHeight, tall = w < 860;
    const one = (s) => {
      const c = shot(s.dataset.shot, rig, w / h), n = s.dataset.shot;
      c.shift = tall ? [0, n === 'hero' ? 0.42 : 0.36] : { hero: [0, 0.2], truss: [0.3, 0.1], desk: [0.24, 0.05], low: [0, 0.34], front: [0, 0.26], band: [0, 0.24] }[n] || [0, 0];
      return c;
    };
    const p = one(scenes[at.a]), q = one(scenes[at.b]), k = calm.matches ? Math.round(at.k) : smooth(at.k);
    const c = { eye: mix(p.eye, q.eye, k), at: mix(p.at, q.at, k), fov: mix(p.fov, q.fov, k), shift: mix(p.shift, q.shift, k) };
    if (!calm.matches) { const s = rig.stage[0] * 0.006; c.eye = [c.eye[0] + Math.sin(time * 0.23) * s, c.eye[1], c.eye[2] + Math.sin(time * 0.31) * s * 0.5]; }
    return c;
  }

  await use('club');
  go(0);
  const back = () => rig.lights.filter((l) => l.kind === 'head' && !l.front && !l.floor);

  function frame(ms) {
    if (!stage) return;
    requestAnimationFrame(frame);
    const real = (ms - last) / 1000, dt = Math.min(0.1, real || 0.016);
    last = ms;
    if (covered()) return;
    // Fewer pixels where the graphics are slow.
    if (real > 0.0005 && real < 0.5) {
      slow = mix(slow, real > 0.026 ? 1 : real < 0.018 ? -1 : 0, 0.03);
      if (slow > 0.6 && stage.quality > 0.2) { stage.quality *= 0.7; slow = 0; }
    }
    const at = place(), now = at.k > 0.5 ? at.b : at.a, name = scenes[now].id;
    if (now !== current) { current = now; go(+scenes[now].dataset.cue); }
    document.body.dataset.scene = name || 'hero';

    if (calm.matches) { if (!player.clock) player.clock = 2; player.tick(0, true); } else player.tick(dt, false);
    const time = player.clock;
    if (!player.still && !calm.matches) turn += dt / 3.2;
    player.aim = null; player.level = null;
    if (name === 'aim') {
      const spot = pointer && stage.floor(...pointer), [w, d] = rig.stage;
      const idle = [Math.sin(ms / 1900) * w * 0.3, Math.sin(ms / 1300) * d * 0.25];
      const p = spot ? [clamp(spot[0], -w * 0.6, w * 0.6), clamp(spot[1], -d * 0.75, d * 0.42)] : calm.matches ? [0, 0] : idle;
      player.aim = p;
    }
    if (name === 'effect') {
      player.level = (x) => curve.at(x * 0.95 - turn);
      drawing.ride(back().map((l) => (l.x / rig.stage[0] + 0.5) * 0.95 - turn));
    }
    const lights = player.lights();
    stage.draw(lights, camera(at, time), time);
    document.body.classList.add('lit');

    // Labels hang on the lamps.
    const near = name === 'lamps' ? 1 - Math.min(1, Math.abs(at.k > 0.5 ? 1 - at.k : at.k) * 4) : 0;
    tags.style.opacity = near;
    if (near > 0) {
      const taken = [];
      for (const { l, tag, bar } of labels) {
        const p = stage.project([l.x, l.y, l.z + 0.5]), x = p && p[0] * innerWidth, y = p && p[1] * innerHeight;
        const show = p && x > 0 && x < innerWidth - 40 && y > 90 && !taken.some((q) => Math.abs(q[0] - x) < 74 && Math.abs(q[1] - y) < 46);
        tag.hidden = !show;
        if (!show) continue;
        taken.push([x, y]);
        tag.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px)`;
        bar.style.transform = `scaleX(${lights[rig.lights.indexOf(l)].level.toFixed(3)})`;
      }
    }
    if (name === 'live') meter();
  }

  function meter() {
    const w = dmx.clientWidth * 2, h = dmx.clientHeight * 2;
    if (dmx.width !== w || dmx.height !== h) { dmx.width = w; dmx.height = h; }
    ink.clearRect(0, 0, w, h);
    const n = Math.min(512, rig.used), step = w / n;
    ink.fillStyle = '#ffffff';
    const wide = new Set(rig.lights.filter((l) => l.kind === 'head').flatMap((l) => [l.at, l.at + 2]));
    const faded = new Set(rig.lights.flatMap((l) => (l.kind === 'head' ? [l.at + 4] : l.kind === 'par' ? [l.at] : Array.from({ length: 48 }, (_, i) => l.at + i))));
    for (let c = 0; c < n; c++) {
      const v = (player.now[c] / (wide.has(c) ? 65535 : 255)) * (faded.has(c) ? player.master : 1);
      ink.fillRect(c * step, h - Math.max(1, v * h), Math.max(1, step - 2), Math.max(1, v * h));
    }
  }
  requestAnimationFrame(frame);
}
