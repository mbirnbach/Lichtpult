// Plays the DMX recorded from Lichtwerk (see record.sh) and turns channels back into lamps, by address.

export const CHANNELS = { head: 9, par: 5, strip: 48 };
const lerp = (a, b, k) => a + (b - a) * k;
const linear = (v) => (v / 255) ** 2.2;
const cache = {};

export function load(name) {
  return cache[name] ??= (async () => {
    const [info, packed] = await Promise.all([fetch(`/rigs/${name}.json`).then((r) => r.json()), fetch(`/rigs/${name}.bin`)]);
    const data = new Uint8Array(await new Response(packed.body.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer());
    const width = info.universes * 512;
    // Each frame is stored as the difference to the one before.
    for (let i = width; i < data.length; i++) data[i] += data[i - width];
    let heads = 0, strips = 0;
    const lights = info.lights.map(([kind, at, x, y, z, home]) => {
      const number = kind === 'head' ? ++heads : 0;
      if (kind === 'strip') strips++;
      return { kind, at, x, y, z, number, home: home * Math.PI / 180, front: kind === 'head' && y < 0, floor: kind === 'head' && z < 1 };
    });
    return { ...info, name, lights, data, width, strips, heads, used: lights.reduce((s, l) => s + CHANNELS[l.kind], 0), frames: info.fps * info.seconds };
  })();
}

export class Player {
  rig = null; cue = 0; clock = 0; fade = 1; master = 1; dark = false; still = false;
  /** A place on the stage that the back heads look at, or null. */
  aim = null;
  /** Brightness by place from left to right, instead of the recorded one, or null. */
  level = null;
  dirs = []; turning = 0; dt = 0;

  use(rig) { this.rig = rig; this.now = new Float32Array(rig.width); this.from = null; this.fade = 1; this.dirs = []; }

  go(cue) {
    if (cue === this.cue) return;
    this.cue = cue; this.from = this.now?.slice(); this.fade = 0;
  }

  tick(dt, calm) {
    const { rig, now } = this;
    this.dt = dt;
    if (!this.still) this.clock += dt;
    this.fade = calm ? 1 : Math.min(1, this.fade + dt / 1.6);
    this.turning = this.aim ? 1.5 : Math.max(0, this.turning - dt);
    const goal = this.dark ? 0 : 1;
    this.master = calm ? goal : this.master + Math.sign(goal - this.master) * Math.min(Math.abs(goal - this.master), dt * 5);
    const at = (this.clock * rig.fps) % rig.frames, i = Math.floor(at), k = at - i, d = rig.data;
    const a = (this.cue * rig.frames + i) * rig.width, b = (this.cue * rig.frames + (i + 1) % rig.frames) * rig.width;
    for (let c = 0; c < rig.width; c++) now[c] = lerp(d[a + c], d[b + c], k);
    // Pan and tilt have two channels each and are read as one number.
    for (const l of rig.lights) {
      if (l.kind === 'head') for (const c of [l.at, l.at + 2]) now[c] = lerp(d[a + c] * 256 + d[a + c + 1], d[b + c] * 256 + d[b + c + 1], k);
    }
    if (this.fade < 1 && this.from) {
      const e = this.fade * this.fade * (3 - 2 * this.fade);
      for (let c = 0; c < now.length; c++) now[c] = lerp(this.from[c], now[c], e);
    }
  }

  /** For the picture: where each lamp is, where it points and what light it gives. */
  lights() {
    const { rig, now, master } = this, [w, , h] = rig.stage;
    // Lamps for a larger room are stronger, but many of them must not end in plain white.
    const power = (0.6 + h * 0.62) * Math.min(1, Math.sqrt(16 / rig.heads));
    return rig.lights.map((l, i) => {
      const c = l.at;
      if (l.kind === 'strip') {
        const cells = Array.from({ length: 16 }, (_, k) => [0, 1, 2].map((j) => linear(now[c + k * 3 + j]) * master));
        const mean = [0, 1, 2].map((j) => cells.reduce((s, v) => s + v[j], 0) / 16);
        return { kind: 'strip', at: [l.x, l.y + 0.2, 1.15], cells, color: mean.map((v) => v * 1.5), long: Math.min(2.4, w * 0.86 / rig.strips * 0.86) };
      }
      const own = now[c + (l.kind === 'par' ? 0 : 4)] / 255;
      const level = (this.level ? this.level(l.x / w + 0.5) : own) * master;
      if (l.kind === 'par') {
        const white = now[c + 4] / 255, s = Math.hypot(0.5, 1);
        return { kind: 'par', at: [l.x, l.y, l.z], dir: [0, 0.5 / s, -1 / s], color: [1, 2, 3].map((j) => (linear(now[c + j]) + white * white * 0.4) * level * h * 0.8), wide: 0.34, haze: 0.16 };
      }
      const white = now[c + 8] / 255;
      const pan = l.home + (now[c] / 65535 * 540 - 270) * Math.PI / 180, tilt = (now[c + 2] / 65535 * 270 - 135) * Math.PI / 180;
      const out = Math.sin(tilt);
      let dir = [out * Math.cos(pan), out * Math.sin(pan), l.floor ? Math.cos(tilt) : -Math.cos(tilt)];
      if (this.aim && !l.front && !l.floor) dir = unit([this.aim[0] - l.x, this.aim[1] - l.y, -l.z]);
      // A head takes time to turn.
      const was = this.dirs[i];
      if (was && this.turning > 0) { const k = 1 - Math.exp(-this.dt * 7); dir = unit(dir.map((v, j) => lerp(was[j], v, k))); }
      this.dirs[i] = dir;
      const color = [5, 6, 7].map((j) => (linear(now[c + j]) + white * white * 0.35) * level * power * (l.front ? 0.5 : 1));
      return { kind: 'head', at: [l.x, l.y, l.z], dir, side: [-Math.sin(pan), Math.cos(pan), 0], color, level, number: l.number, address: c, wide: l.front ? 0.14 : 0.052, haze: l.front ? 0.16 : 1 };
    });
  }
}

const unit = (v) => { const n = Math.hypot(...v) || 1; return v.map((x) => x / n); };

/** Where the camera stands for each part of the page, whatever the size of the stage. */
export function shot(name, rig, aspect) {
  const [w, d, h] = rig.stage, tall = aspect < 1, far = tall ? 1.25 : 1, wide = tall ? 1.35 : 1, deck = w > 8;
  switch (name) {
    case 'truss': return { eye: [-w * 0.33, -d * 0.12, h + 0.15], at: [w * 0.02, d * 0.42, h - 0.35], fov: 46 * wide };
    case 'plan': return { eye: [0, -d * 0.1, h + w * 0.62 * far], at: [0, d * 0.02, 0], fov: 46 * wide };
    case 'desk': return { eye: [w * 0.5, -d / 2 - w * 0.42 * far, h * 0.62], at: [-w * 0.04, d * 0.1, h * 0.36], fov: 48 * wide };
    case 'front': return { eye: [0, -d / 2 - w * 0.62 * far, h * 0.42], at: [0, d * 0.2, h * 0.44], fov: 48 * wide };
    case 'low': return { eye: [-w * 0.16, -d / 2 - w * 0.3 * far, deck ? 0.75 : 1.1], at: [w * 0.03, d * 0.3, h * 0.52], fov: 56 * wide };
    case 'band': return { eye: [w * 0.07, d * 0.42 + 2.6, deck ? 2.5 : 1.9], at: [0, -d * 0.7, h * 0.3], fov: 58 * wide };
    default: return { eye: [-w * 0.1, -d / 2 - w * 0.46 * far, deck ? 0.95 : 1.35], at: [0, d * 0.25, h * (tall ? 0.25 : 0.36)], fov: 50 * wide };
  }
}
