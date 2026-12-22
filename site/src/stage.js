// A venue in WebGL 2, lit by DMX. It knows nothing about the page: app.js gives it lamps and a camera.
//
// Every frame: solid things into a floating point image (its alpha holds the distance to the eye), then
// the beams in the haze at half size, then bloom, then film-like tones. A beam is not made of particles
// or steps: for each pixel the length of the way through the cone is worked out directly.

const COMMON = `#version 300 es
precision highp float; precision highp int; precision highp sampler2D;
uniform vec3 uGlow; uniform sampler2D uLamps; uniform int uCount; uniform vec3 uEye; uniform float uTime;
struct Lamp { vec3 at; float kind; vec3 dir; float wide; vec3 color; float haze; };
Lamp lamp(int i) {
  vec4 a = texelFetch(uLamps, ivec2(0, i), 0), b = texelFetch(uLamps, ivec2(1, i), 0), c = texelFetch(uLamps, ivec2(2, i), 0);
  return Lamp(a.xyz, a.w, b.xyz, b.w, c.xyz, c.w);
}
float hash(vec3 p) { p = fract(p * vec3(.1031, .1030, .0973)); p += dot(p, p.yzx + 33.33); return fract((p.x + p.y) * p.z); }
float noise(vec3 p) {
  vec3 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(mix(hash(i), hash(i + vec3(1,0,0)), f.x), mix(hash(i + vec3(0,1,0)), hash(i + vec3(1,1,0)), f.x), f.y),
             mix(mix(hash(i + vec3(0,0,1)), hash(i + vec3(1,0,1)), f.x), mix(hash(i + vec3(0,1,1)), hash(i + vec3(1,1,1)), f.x), f.y), f.z);
}
// How much of a beam the line from o along v passes through, up to a distance.
float through(Lamp l, vec3 o, vec3 v, float far, out vec3 near) {
  vec3 w = o - l.at;
  float b = dot(v, l.dir), d = dot(v, w), e = dot(l.dir, w), den = max(1. - b * b, .0004);
  float t = (b * e - d) / den, s = (e - b * d) / den;
  near = o + v * t;
  if (t < 0. || s < 0.) return 0.;
  float r = .07 + s * l.wide, off = length(w + v * t - l.dir * s) / r;
  if (off > 1.25) return 0.;
  float core = sqrt(max(0., 1. - off * off)), soft = smoothstep(1.25, .2, off);
  float len = 2. * r * mix(soft * .8, core, .55) / sqrt(den);
  return min(len, 6.) / (r * r) * smoothstep(far + r, far - r, t) * smoothstep(0., .25, s) * exp(-s * .035);
}
`;

const SOLID_V = `#version 300 es
precision highp float;
layout(location=0) in vec3 aAt; layout(location=1) in vec3 aNormal;
layout(location=2) in vec3 iX; layout(location=3) in vec3 iY; layout(location=4) in vec3 iZ; layout(location=5) in vec3 iAt; layout(location=6) in vec4 iColor;
uniform mat4 uView; out vec3 vAt; out vec3 vNormal; out vec3 vLocal; flat out vec4 vColor;
void main() {
  vAt = iAt + iX * aAt.x + iY * aAt.y + iZ * aAt.z;
  vNormal = iX * aNormal.x / dot(iX, iX) + iY * aNormal.y / dot(iY, iY) + iZ * aNormal.z / dot(iZ, iZ);
  vColor = iColor; vLocal = aAt; gl_Position = uView * vec4(vAt, 1.);
}`;

const SOLID_F = `${COMMON}
in vec3 vAt; in vec3 vNormal; in vec3 vLocal; flat in vec4 vColor; out vec4 color;
void main() {
  vec3 v = vAt - uEye; float far = length(v); v /= far;
  if (vColor.a > 0.) { color = vec4(vColor.rgb * vColor.a, far); return; }
  vec3 n = normalize(vNormal), base = vColor.rgb; float gloss = 24., shine = .12; bool wet = vColor.a < -.5 && vColor.a > -1.5;
  if (vColor.a < -1.5) {
    // Heavy cloth in folds.
    float a = vAt.x * 7. + sin(vAt.x * 2.3) * 1.7 + sin(vAt.z * .7 + vAt.x) * .25;
    n = normalize(vec3(cos(a) * .85, -1., 0.)); base *= .55 + .45 * sin(a); shine = .03;
  }
  if (wet) {
    float g = noise(vAt * vec3(1.3, 1.3, 1.)) * .6 + noise(vAt * vec3(9., 9., 1.)) * .4;
    base *= .6 + .8 * g; gloss = 90.; shine = .5;
    // Seams between the plates of the stage.
    vec2 q = abs(fract(vAt.xy / vec2(2., 1.) + .5) - .5) * vec2(2., 1.);
    base *= mix(.25, 1., smoothstep(.004, .02, min(q.x, q.y)));
    n = normalize(n + (vec3(noise(vAt * 14.), noise(vAt * 14. + 7.), 0.) - .5) * .035);
  }
  vec3 sum = (vec3(.0018, .0016, .0026) + uGlow * (.6 + .4 * n.z) * (wet ? .25 : 1.) + uGlow * 2.5 * pow(1. - abs(dot(n, v)), 3.) * float(!wet)) * base, mirror = reflect(v, n);
  float fresnel = .05 + .5 * pow(1. - max(0., dot(n, -v)), 4.);
  for (int i = 0; i < uCount; i++) {
    Lamp l = lamp(i);
    vec3 to = vAt - l.at; float d = length(to); to /= d;
    float lit;
    if (l.kind > 1.5) lit = 1. / (.25 + d * d);
    else {
      float c = dot(to, l.dir), edge = 1. / sqrt(1. + l.wide * l.wide * 1.25);
      lit = smoothstep(edge, mix(edge, 1., .45), c) / (.6 + d * d * l.wide * l.wide * 5.);
    }
    if (lit > .0005) {
      float face = max(0., dot(n, -to)) * .85 + .15 * float(!wet);
      sum += l.color * lit * (base * face * 1.7 + shine * pow(max(0., dot(mirror, -to)), gloss));
    }
    if (wet && l.kind < 1.5) {
      vec3 x; sum += l.color * through(l, vAt, mirror, 60., x) * fresnel * l.haze * .16;
    }
  }
  color = vec4(sum, far);
}`;

const FULL_V = `#version 300 es
out vec2 uv; void main() { uv = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2); gl_Position = vec4(uv * 2. - 1., 0., 1.); }`;

const BEAM_F = `${COMMON}
in vec2 uv; out vec4 color; uniform sampler2D uSolid; uniform vec3 uRight, uUp, uAhead;
void main() {
  vec2 p = uv * 2. - 1.; vec3 v = normalize(uAhead + uRight * p.x + uUp * p.y);
  // The farthest of the four pixels, so that wires and poles leave no specks in a beam.
  float far = 0.; ivec2 at = ivec2(gl_FragCoord.xy) * 2, last = textureSize(uSolid, 0) - 1;
  for (int k = 0; k < 4; k++) { float a = texelFetch(uSolid, min(at + ivec2(k & 1, k >> 1), last), 0).a; far = max(far, a <= 0. ? 400. : a); }
  vec3 sum = vec3(0.);
  for (int i = 0; i < uCount; i++) {
    // Most lamps are nowhere near this pixel: find that out before reading the rest.
    vec4 q0 = texelFetch(uLamps, ivec2(0, i), 0), q1 = texelFetch(uLamps, ivec2(1, i), 0);
    vec3 w = uEye - q0.xyz; float vd = dot(v, q1.xyz), vw = dot(v, w), dw = dot(q1.xyz, w), side = max(1. - vd * vd, .0004);
    float t0 = (vd * dw - vw) / side, s0 = (dw - vd * vw) / side, edge = 1.3 * (.07 + max(s0, 0.) * q1.w);
    vec3 miss = w + v * t0 - q1.xyz * s0;
    if (dot(miss, miss) > edge * edge && dot(v, normalize(-w)) < .985) continue;
    Lamp l = lamp(i);
    vec3 to = l.at - uEye; float d = length(to); vec3 dir = to / d;
    if (l.kind < 1.5) {
      vec3 near; float a = through(l, uEye, v, far, near);
      if (a > 0.) {
        // Haze drifts and is never even.
        vec3 q = near * .55 + vec3(uTime * .11, uTime * -.05, uTime * -.07);
        float h = .35 + 1.3 * pow(noise(q) * .65 + noise(q * 2.7) * .35, 1.6);
        float c = dot(v, l.dir), toward = .62 + 1.5 * pow(max(0., -c), 5.);
        sum += l.color * a * h * toward * l.haze * .085;
      }
      // Looking into the lens.
      float c = dot(-dir, l.dir), glare = pow(max(0., c), 6.) + .02 * step(0., c);
      if (far > d - .5) { float g = acos(min(1., dot(v, dir))); sum += l.color * glare * (.00004 / (g * g + .00002) + .0012 / (g + .02)) * min(1., 8. / d); }
    } else {
      float b = max(0., dot(v, to)); float g = length(to - v * b);
      sum += l.color * .0045 / (g * g + .05) * smoothstep(far + 1., far - 1., b);
    }
  }
  color = vec4(sum, far);
}`;

const DOWN_F = `#version 300 es
precision highp float; in vec2 uv; out vec4 color; uniform sampler2D uA, uB; uniform float uFirst;
void main() {
  vec2 s = 1. / vec2(textureSize(uA, 0)); vec3 c = vec3(0.);
  for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
    vec2 q = uv + vec2(x, y) * s; vec3 t = texture(uA, q).rgb + uFirst * texture(uB, q).rgb;
    c += min(t, vec3(30.)) * (x == 0 ? 2. : 1.) * (y == 0 ? 2. : 1.);
  }
  color = vec4(c / 16., 1.);
}`;

const END_F = `#version 300 es
precision highp float; in vec2 uv; out vec4 color; uniform sampler2D uA, uB, uC; uniform float uTime, uGain;
vec3 film(vec3 x) { return clamp((x * (2.51 * x + .03)) / (x * (2.43 * x + .59) + .14), 0., 1.); }
// The haze is drawn at half size: take it from the neighbours that are as far away as this pixel.
vec3 haze() {
  float far = texture(uA, uv).a; if (far <= 0.) far = 400.;
  ivec2 size = textureSize(uB, 0); vec2 p = gl_FragCoord.xy * .5 - .5; ivec2 i = ivec2(floor(p)); vec2 f = fract(p);
  vec3 c = vec3(0.); float n = 0.;
  for (int k = 0; k < 4; k++) {
    ivec2 o = ivec2(k & 1, k >> 1); vec4 t = texelFetch(uB, clamp(i + o, ivec2(0), size - 1), 0);
    float w = (o.x == 1 ? f.x : 1. - f.x) * (o.y == 1 ? f.y : 1. - f.y) + .002;
    w /= .06 + abs(t.a - far) / far; c += t.rgb * w; n += w;
  }
  return c / n;
}
void main() {
  vec3 c = (texture(uA, uv).rgb + haze() + texture(uC, uv).rgb * .05) * uGain;
  // Very bright colours turn white, as on film.
  float top = max(c.r, max(c.g, c.b)); c = mix(c, vec3(top), smoothstep(1.5, 12., top) * .6);
  c = pow(film(c), vec3(1. / 2.2));
  float g = fract(52.9829189 * fract(dot(gl_FragCoord.xy + fract(uTime) * 61., vec2(.06711056, .00583715))));
  color = vec4(c + (g - .5) / 90., 1.);
}`;

const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const scale = (a, k) => a.map((v) => v * k);
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const unit = (a) => scale(a, 1 / (Math.hypot(...a) || 1));

function shapes() {
  const box = [], round = [], ball = [];
  const quad = (out, a, b, c, d, n) => [a, b, c, a, c, d].forEach((p) => out.push(...p, ...(typeof n === 'function' ? n(p) : n)));
  for (const [n, u, v] of [[[1, 0, 0], [0, 1, 0], [0, 0, 1]], [[0, 1, 0], [0, 0, 1], [1, 0, 0]], [[0, 0, 1], [1, 0, 0], [0, 1, 0]]]) {
    for (const s of [1, -1]) {
      const at = (i, j) => [0, 1, 2].map((k) => (n[k] * s + u[k] * i * s + v[k] * j) / 2);
      quad(box, at(-1, -1), at(1, -1), at(1, 1), at(-1, 1), scale(n, s));
    }
  }
  const N = 14, ring = (i, z) => [Math.cos(i / N * 2 * Math.PI) / 2, Math.sin(i / N * 2 * Math.PI) / 2, z];
  for (let i = 0; i < N; i++) {
    quad(round, ring(i, -.5), ring(i + 1, -.5), ring(i + 1, .5), ring(i, .5), (p) => [p[0] * 2, p[1] * 2, 0]);
    for (const z of [.5, -.5]) for (const p of [[0, 0, z], ring(z > 0 ? i : i + 1, z), ring(z > 0 ? i + 1 : i, z)]) round.push(...p, 0, 0, z * 2);
  }
  const on = (i, j) => { const a = i / N * 2 * Math.PI, b = (j / 8 - .5) * Math.PI; return [Math.cos(a) * Math.cos(b) / 2, Math.sin(a) * Math.cos(b) / 2, Math.sin(b) / 2]; };
  for (let j = 0; j < 8; j++) for (let i = 0; i < N; i++) quad(ball, on(i, j), on(i + 1, j), on(i + 1, j + 1), on(i, j + 1), (p) => scale(p, 2));
  return { box, round, ball };
}

/** A list of things to draw: which shape, its three axes, its middle, colour and surface. */
class Pile {
  constructor() { this.box = []; this.round = []; this.ball = []; }
  add(shape, at, x, y, z, color, surface = 0) { this[shape].push(...x, ...y, ...z, ...at, ...color, surface); }
  block(at, size, color, surface) { this.add('box', at, [size[0], 0, 0], [0, size[1], 0], [0, 0, size[2]], color, surface); }
  egg(at, size, color) { this.add('ball', at, [size[0], 0, 0], [0, size[1], 0], [0, 0, size[2]], color); }
  /** A round bar from a to b. */
  bar(a, b, thick, color, surface, end = thick) {
    const d = sub(b, a), x = unit(cross(Math.abs(d[2]) > Math.abs(d[0]) + Math.abs(d[1]) ? [0, 1, 0] : [0, 0, 1], d)), y = unit(cross(d, x));
    this.add('round', [0, 1, 2].map((i) => (a[i] + b[i]) / 2), scale(x, thick), scale(y, end), d, color, surface);
  }
}

const CLOTHES = [.06, .06, .07], METAL = [.5, .5, .54], DARK = [.07, .07, .08], CLOTH = [.30, .29, .32], SKIN = [.16, .13, .12];
let seed = 7;
const chance = () => { seed = (seed * 16807) % 2147483647; return seed / 2147483647; };

function venue(rig) {
  const p = new Pile(), [w, d, h] = rig.stage, large = w > 8, low = large ? -1.05 : 0;
  seed = 7;
  p.block([0, 0, -.025], [large ? w + 1 : w * 3, d + (large ? 2.6 : 6), .05], [.075, .072, .08], -1);
  if (large) {
    p.block([0, -d * .5 - 1.31, low / 2 - .02], [w + 1, .04, -low - .06], [.02, .02, .022]);
    p.block([0, -d / 2 - w, low - .05], [w * 5, w * 2.6, .1], [.022, .021, .024]);
  }
  p.block([0, d * .42 + 3.4, h * .5 + .4], [large ? w * 2 : w * 1.7, .1, h + 3], CLOTH, -2);

  const truss = (y, z, half) => {
    const s = .15, n = Math.round(half * 2 / .6);
    for (const [a, b] of [[-s, -s], [s, -s], [-s, s], [s, s]]) p.bar([-half, y + a, z + b], [half, y + a, z + b], .05, METAL);
    for (let i = 0; i < n; i++) {
      const x0 = -half + i * half * 2 / n, x1 = x0 + half * 2 / n, f = i % 2 ? 1 : -1;
      p.bar([x0, y - s, z - s * f], [x1, y - s, z + s * f], .022, METAL);
      p.bar([x0, y + s, z - s * f], [x1, y + s, z + s * f], .022, METAL);
      p.bar([x0, y - s * f, z - s], [x1, y + s * f, z - s], .022, METAL);
    }
  };
  const over = h + .52;
  truss(d * .42, over, w * .52);
  if (large) { truss(d * .42 + 1.04, over, w * .52); truss(-d * .55, over, w * .52); }
  for (const s of [-1, 1]) {
    p.bar([s * w * .52, d * .42, -.02], [s * w * .52, d * .42, over], .07, METAL);
    p.bar([s * w * .52, d * .42 + .3, -.02], [s * w * .52, d * .42 + .3, over], .07, METAL);
    if (large) {
      // Hung speakers, a little curved.
      const n = w > 18 ? 9 : 5;
      for (let i = 0; i < n; i++) p.block([s * (w * .52 + 1.1), -d * .55 + .5 + i * i * .012, over - .5 - i * .33], [1.1, .6, .3], DARK);
      p.block([s * (w * .52 + 1.1), -d * .55 - .3, low + .5], [1.3, .9, 1], DARK);
    }
  }

  // The band's gear.
  const y = d * (large ? .12 : .16), up = large ? .4 : .02;
  if (large) p.block([0, y, up / 2], [2.9, 2.2, up], [.03, .03, .034]);
  const chrome = [.6, .6, .62], brass = [.62, .45, .14], shell = [.32, .05, .06];
  const drum = (x, dy, z, r, deep, tilt = 0) => {
    const a = [x, y + dy, up + z], b = [x, y + dy + tilt, up + z + deep];
    p.bar(a, b, r * 2, shell); p.bar(b, [b[0], b[1] + tilt * .06, b[2] + .012], r * 1.96, [.75, .74, .72]);
  };
  p.bar([0, y - .5, up + .3], [0, y - .02, up + .3], .58, shell);
  p.bar([0, y - .515, up + .3], [0, y - .5, up + .3], .56, [.55, .54, .52]);
  drum(-.24, -.1, .68, .15, .22, .05); drum(.2, -.1, .68, .16, .24, .05); drum(.62, .3, .22, .21, .4); drum(-.55, .3, .48, .18, .15);
  for (const [x, dy, z, r] of [[-.72, -.12, 1.32, .23], [.78, -.1, 1.38, .25], [-.88, .32, .92, .18], [1.02, .35, 1.2, .27]]) {
    p.bar([x, y + dy, up], [x, y + dy, up + z], .018, chrome);
    p.bar([x, y + dy, up + z], [x + .003, y + dy + .003, up + z + .012], r * 2, brass);
  }
  p.bar([0, y + .62, up], [0, y + .62, up + .48], .32, DARK);
  const amp = (x, dy, n) => {
    for (let i = 0; i < n; i++) {
      p.block([x, y + dy, .38 + i * .74], [.76, .36, .72], [.045, .045, .05]);
      p.block([x, y + dy - .185, .38 + i * .74], [.68, .01, .64], [.11, .1, .095]);
    }
    p.block([x, y + dy, n * .74 + .14], [.74, .28, .25], [.05, .05, .055]);
  };
  for (const s of [-1, 1]) {
    amp(s * (large ? 2.5 : 1.75), .5, large ? 2 : 1); if (large) amp(s * 3.35, .5, 2);
    p.bar([s * w * .27, -d * .22, 0], [s * w * .27, -d * .22, 1.5], .022, chrome);
  }
  for (const x of [-w * .27, 0, w * .27]) {
    const f = -d * .3;
    p.bar([x, f, 0], [x, f, 1.45], .022, chrome); p.bar([x, f, 1.45], [x, f + .16, 1.55], .05, DARK); p.bar([x, f, 0], [x, f, .03], .28, DARK);
    if (large) p.add('box', [x, -d * .44, .16], [.62, 0, 0], [0, .3, .16], [0, -.12, .26], DARK);
  }
  return p;
}

function crowd(rig) {
  const [w, d] = rig.stage;
  if (w < 8) return [];
  const list = [], rows = w > 18 ? 15 : 9;
  seed = 11;
  for (let r = 0; r < rows; r++) for (let x = -w * .72; x < w * .72; x += .56 + chance() * .2) {
    list.push({ x: x + chance() * .25, y: -d / 2 - 2.3 - r * .82 - chance() * .4, z: -1.05 + 1.5 + chance() * .24, beat: chance(), hands: chance() < .13 ? 1 + (chance() < .6) : 0, turn: chance() - .5 });
  }
  return list;
}

export function createStage(canvas) {
  const gl = canvas.getContext('webgl2', { antialias: false, alpha: false, powerPreference: 'high-performance' });
  if (!gl || !gl.getExtension('EXT_color_buffer_float')) return null;
  gl.getExtension('OES_texture_float_linear');

  const program = (v, f) => {
    const p = gl.createProgram();
    for (const [type, text] of [[gl.VERTEX_SHADER, v], [gl.FRAGMENT_SHADER, f]]) {
      const s = gl.createShader(type); gl.shaderSource(s, text); gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
      gl.attachShader(p, s);
    }
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
    const at = {};
    for (let i = 0; i < gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i++) { const n = gl.getActiveUniform(p, i).name; at[n] = gl.getUniformLocation(p, n); }
    return { p, at };
  };
  const solid = program(SOLID_V, SOLID_F), beams = program(FULL_V, BEAM_F), down = program(FULL_V, DOWN_F), end = program(FULL_V, END_F);

  const SIZE = 16, meshes = {};
  for (const [name, data] of Object.entries(shapes())) {
    const b = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(data), gl.STATIC_DRAW);
    meshes[name] = { b, n: data.length / 6 };
  }
  const batch = () => Object.fromEntries(Object.keys(meshes).map((name) => {
    const vao = gl.createVertexArray(), b = gl.createBuffer();
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, meshes[name].b);
    for (const i of [0, 1]) { gl.enableVertexAttribArray(i); gl.vertexAttribPointer(i, 3, gl.FLOAT, false, 24, i * 12); }
    gl.bindBuffer(gl.ARRAY_BUFFER, b);
    for (let i = 0; i < 5; i++) { gl.enableVertexAttribArray(2 + i); gl.vertexAttribPointer(2 + i, i === 4 ? 4 : 3, gl.FLOAT, false, SIZE * 4, i * 12); gl.vertexAttribDivisor(2 + i, 1); }
    gl.bindVertexArray(null);
    return [name, { vao, b, n: 0 }];
  }));
  const fill = (to, pile, use) => {
    for (const name of Object.keys(meshes)) {
      gl.bindBuffer(gl.ARRAY_BUFFER, to[name].b); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(pile[name]), use);
      to[name].n = pile[name].length / SIZE;
    }
  };
  const still = batch(), moving = batch(), empty = gl.createVertexArray();

  const lamps = gl.createTexture(), lampData = new Float32Array(3 * 4 * 128);
  gl.bindTexture(gl.TEXTURE_2D, lamps);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);

  let W = 0, H = 0, quality = 1, targets = null, rig = null, people = [];
  const image = (w, h) => {
    const t = gl.createTexture(), f = gl.createFramebuffer();
    gl.bindTexture(gl.TEXTURE_2D, t); gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA16F, w, h);
    for (const k of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, k, gl.CLAMP_TO_EDGE);
    for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.LINEAR);
    gl.bindFramebuffer(gl.FRAMEBUFFER, f); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0);
    return { t, f, w, h };
  };
  function size() {
    const css = [canvas.clientWidth || 1, canvas.clientHeight || 1];
    const most = Math.sqrt(2.1e6 * quality / (css[0] * css[1])), k = Math.min(devicePixelRatio || 1, most);
    const w = Math.max(2, Math.round(css[0] * k)), h = Math.max(2, Math.round(css[1] * k));
    if (w === W && h === H) return;
    W = canvas.width = w; H = canvas.height = h;
    if (targets) {
      for (const i of [targets.solid, targets.beams, ...targets.bloom]) { gl.deleteTexture(i.t); gl.deleteFramebuffer(i.f); }
      gl.deleteFramebuffer(targets.many.f); targets.many.r.forEach((r) => gl.deleteRenderbuffer(r));
    }
    const f = gl.createFramebuffer(), r = [gl.createRenderbuffer(), gl.createRenderbuffer()];
    const samples = Math.min(4, gl.getInternalformatParameter(gl.RENDERBUFFER, gl.RGBA16F, gl.SAMPLES)[0] || 0);
    gl.bindFramebuffer(gl.FRAMEBUFFER, f);
    [[gl.RGBA16F, gl.COLOR_ATTACHMENT0], [gl.DEPTH_COMPONENT24, gl.DEPTH_ATTACHMENT]].forEach(([kind, place], i) => {
      gl.bindRenderbuffer(gl.RENDERBUFFER, r[i]); gl.renderbufferStorageMultisample(gl.RENDERBUFFER, samples, kind, W, H);
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, place, gl.RENDERBUFFER, r[i]);
    });
    const half = [Math.ceil(W / 2), Math.ceil(H / 2)];
    const bloom = []; for (let i = 0, a = half[0], b = half[1]; i < 6 && a > 8 && b > 8; i++) { a = Math.ceil(a / 2); b = Math.ceil(b / 2); bloom.push(image(a, b)); }
    targets = { many: { f, r }, solid: image(W, H), beams: image(...half), bloom };
  }

  const draw = (b) => { for (const name of Object.keys(meshes)) if (b[name].n) { gl.bindVertexArray(b[name].vao); gl.drawArraysInstanced(gl.TRIANGLES, 0, meshes[name].n, b[name].n); } };
  const full = (to) => { gl.bindFramebuffer(gl.FRAMEBUFFER, to ? to.f : null); gl.viewport(0, 0, to ? to.w : W, to ? to.h : H); gl.bindVertexArray(empty); gl.drawArrays(gl.TRIANGLES, 0, 3); };
  const bind = (unit, t) => { gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, t); };

  let cam = null;
  function look({ eye, at, fov, shift = [0, 0] }) {
    const ahead = unit(sub(at, eye)), right = unit(cross(ahead, [0, 0, 1])), up = cross(right, ahead);
    const ty = Math.tan(fov * Math.PI / 360), tx = ty * W / H, n = .08, f = 260;
    const a = (f + n) / (n - f), b = 2 * f * n / (n - f);
    const row = (v, k) => [v[0] * k, v[1] * k, v[2] * k, -dot(v, eye) * k];
    const X = row(right, 1 / tx), Y = row(up, 1 / ty), Z = row(ahead, 1);
    const m = new Float32Array(16);
    for (let c = 0; c < 4; c++) { m[c * 4] = X[c] + Z[c] * shift[0]; m[c * 4 + 1] = Y[c] + Z[c] * shift[1]; m[c * 4 + 2] = -a * Z[c] + (c === 3 ? b : 0); m[c * 4 + 3] = Z[c]; }
    // The middle of the picture may sit beside the middle of the canvas, to leave room for words.
    const middle = [0, 1, 2].map((i) => ahead[i] - right[i] * tx * shift[0] - up[i] * ty * shift[1]);
    cam = { eye, ahead, middle, right, up, tx, ty, shift, m };
  }

  return {
    set rig(r) { rig = r; fill(still, venue(r), gl.STATIC_DRAW); people = crowd(r); },
    get quality() { return quality; }, set quality(q) { quality = q; },
    /** Where a place in the venue is on the canvas, from 0 to 1, or null behind the eye. */
    project(p) {
      if (!cam) return null;
      const d = sub(p, cam.eye), z = dot(d, cam.ahead);
      return z < .1 ? null : [.5 + (dot(d, cam.right) / z / cam.tx + cam.shift[0]) / 2, .5 - (dot(d, cam.up) / z / cam.ty + cam.shift[1]) / 2, z];
    },
    /** The place on the floor under a point of the canvas. */
    floor(x, y) {
      if (!cam) return null;
      const v = [0, 1, 2].map((i) => cam.middle[i] + cam.right[i] * (x * 2 - 1) * cam.tx + cam.up[i] * (1 - y * 2) * cam.ty);
      return v[2] >= -.01 ? null : [0, 1, 2].map((i) => cam.eye[i] - v[i] * cam.eye[2] / v[2]);
    },
    /** lights: { kind, at, dir, side, color, haze, wide, cells }. */
    draw(lights, camera, time, gain = 1) {
      size(); look(camera);
      const pile = new Pile();
      let n = 0;
      const put = (at, kind, dir, wide, color, haze) => {
        if (color[0] + color[1] + color[2] < .004) return; lampData.set([...at, kind, ...dir, wide, ...color, haze], n * 12); n++; };
      for (const l of lights) {
        const [x, y, z] = l.at, glow = l.color.map((c) => c * 5 + .002);
        if (l.kind === 'head') {
          const s = z < 1 ? -1 : 1, u = l.side;
          pile.block([x, y, z + s * .24], [.34, .26, .14], DARK);
          if (s > 0) pile.bar([x, y, z + .3], [x, y, z + .42], .05, METAL);
          for (const k of [-1, 1]) pile.add('box', [x + u[0] * .17 * k, y + u[1] * .17 * k, z + s * .06], scale(u, .045), [-u[1] * .12, u[0] * .12, 0], [0, 0, .3], DARK);
          const a = l.dir, back = [x - a[0] * .17, y - a[1] * .17, z - a[2] * .17], front = [x + a[0] * .16, y + a[1] * .16, z + a[2] * .16];
          pile.bar(back, front, .26, [.05, .05, .055]);
          pile.bar(front, front.map((v, i) => v + a[i] * .012), .215, glow, 1);
          put(front, 0, a, l.wide, l.color, l.haze);
        } else if (l.kind === 'par') {
          const a = l.dir, f = [x + a[0] * .2, y + a[1] * .2, z + a[2] * .2];
          pile.bar([x, y, z], f, .22, DARK); pile.bar([x, y, z + .1], [x, y, z + .4], .03, METAL);
          pile.bar(f, f.map((v, i) => v + a[i] * .01), .19, glow, 1);
          put(f, 0, a, l.wide, l.color, l.haze);
        } else {
          const c = l.long / 16;
          pile.block([x, y + .03, z], [l.long + .04, .05, .08], DARK);
          l.cells.forEach((k, i) => pile.block([x + (i - 7.5) * c, y, z], [c * .82, .03, .05], k.map((v) => v * 2.6 + .002), 1));
          put([x, y - .15, z], 2, [0, -1, 0], 1, l.color, 0);
        }
      }
      for (const q of people) {
        if (Math.hypot(q.x - cam.eye[0], q.y - cam.eye[1]) < (q.hands ? 4.6 : 2.6)) continue;
        const hop = Math.abs(Math.sin((time * 1.05 + q.beat * .18) * Math.PI)) * .05 * (q.beat > .3 ? 1 : .2), z = q.z + hop, sway = Math.sin(time * .9 + q.beat * 6) * .03;
        pile.egg([q.x + sway, q.y, z + .09], [.17, .2, .25], SKIN);
                pile.egg([q.x + sway * .5, q.y, z - .2], [.46, .24, .3], CLOTHES);
        pile.bar([q.x + sway * .5, q.y, z - .16], [q.x, q.y, z - .9], .42, CLOTHES, 0, .24);
        for (let i = 0; i < q.hands; i++) {
          const s = i ? 1 : -1, w = Math.sin(time * 2.1 + q.beat * 5) * .06;
          const elbow = [q.x + s * (.3 + q.turn * .08), q.y + .05, z + .17], hand = [q.x + s * (.24 + q.turn * .16) + w, q.y + .1, z + .47 + q.turn * .1];
          pile.bar([q.x + s * .21, q.y, z - .1], elbow, .085, CLOTHES); pile.egg(elbow, [.085, .085, .1], CLOTHES); pile.bar(elbow, hand, .055, SKIN); pile.egg([hand[0], hand[1], hand[2] + .05], [.075, .04, .15], SKIN);
        }
      }
      fill(moving, pile, gl.DYNAMIC_DRAW);
      const glow = [0, 1, 2].map((i) => lights.reduce((s, l) => s + l.color[i], 0) / (rig.stage[0] * rig.stage[2]) * .09);

      bind(0, lamps); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, 3, 128, 0, gl.RGBA, gl.FLOAT, lampData);
      const common = (p) => { gl.useProgram(p.p); gl.uniform1i(p.at.uLamps, 0); gl.uniform1i(p.at.uCount, n); gl.uniform3fv(p.at.uEye, cam.eye); gl.uniform1f(p.at.uTime, time); if (p.at.uGlow) gl.uniform3fv(p.at.uGlow, glow); };
      gl.bindFramebuffer(gl.FRAMEBUFFER, targets.many.f); gl.viewport(0, 0, W, H);
      gl.clearColor(0, 0, 0, 0); gl.enable(gl.DEPTH_TEST); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      common(solid); gl.uniformMatrix4fv(solid.at.uView, false, cam.m);
      draw(still); draw(moving);
      gl.disable(gl.DEPTH_TEST);
      gl.bindFramebuffer(gl.READ_FRAMEBUFFER, targets.many.f); gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, targets.solid.f);
      gl.blitFramebuffer(0, 0, W, H, 0, 0, W, H, gl.COLOR_BUFFER_BIT, gl.NEAREST);

      common(beams); bind(1, targets.solid.t); gl.uniform1i(beams.at.uSolid, 1);
      gl.uniform3fv(beams.at.uRight, scale(cam.right, cam.tx)); gl.uniform3fv(beams.at.uUp, scale(cam.up, cam.ty)); gl.uniform3fv(beams.at.uAhead, cam.middle);
      full(targets.beams);

      gl.useProgram(down.p); gl.uniform1i(down.at.uA, 1); gl.uniform1i(down.at.uB, 2);
      bind(1, targets.beams.t); bind(2, targets.solid.t); gl.uniform1f(down.at.uFirst, 1);
      full(targets.bloom[0]); gl.uniform1f(down.at.uFirst, 0);
      for (let i = 1; i < targets.bloom.length; i++) { bind(1, targets.bloom[i - 1].t); full(targets.bloom[i]); }
      gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE);
      for (let i = targets.bloom.length - 1; i > 0; i--) { bind(1, targets.bloom[i].t); full(targets.bloom[i - 1]); }
      gl.disable(gl.BLEND);

      gl.useProgram(end.p); gl.uniform1i(end.at.uA, 1); gl.uniform1i(end.at.uB, 2); gl.uniform1i(end.at.uC, 3);
      gl.uniform1f(end.at.uTime, time); gl.uniform1f(end.at.uGain, gain / (1 + Math.max(0, .3 * glow[0] + .6 * glow[1] + .1 * glow[2] - .05) * 5));
      bind(1, targets.solid.t); bind(2, targets.beams.t); bind(3, targets.bloom[0].t);
      full(null);
    },
  };
}
