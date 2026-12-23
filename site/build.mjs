// Builds the website into dist/. Needs only Node, no packages.
//   node build.mjs          build
//   node build.mjs serve    build and show at http://localhost:4173, again on every reload
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { dirname, extname, join, normalize } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = dirname(fileURLToPath(import.meta.url));
const src = join(root, 'src');
const dist = join(root, 'dist');

async function build() {
  // A new address each time, or Node would hand back the old module while serving.
  const load = async (f) => (await import(`${pathToFileURL(join(root, f)).href}?${statSync(join(root, f)).mtimeMs}`));
  const { default: config } = await load('config.mjs');
  const { page, manual, missing, imprint } = await load('src/page.mjs');
  const markdown = await load('src/markdown.mjs');
  const texts = [(await load('src/text/en.mjs')).default, (await load('src/text/de.mjs')).default];

  rmSync(dist, { recursive: true, force: true });
  mkdirSync(join(dist, 'de'), { recursive: true });
  cpSync(join(src, 'static'), dist, { recursive: true });

  const stamp = {};
  for (const f of ['style.css', 'app.js', 'stage.js', 'show.js', 'lang.js']) {
    const text = readFileSync(join(src, f));
    stamp[f] = `/${f}?${createHash('sha256').update(text).digest('hex').slice(0, 10)}`;
    writeFileSync(join(dist, f), text);
  }
  const rig = JSON.parse(readFileSync(join(src, 'static/rigs/club.json'), 'utf8'));
  const SIZE = { head: 9, par: 5, strip: 48 };
  const rigs = Object.fromEntries(['room', 'club', 'hall'].map((n) => {
    const { lights } = JSON.parse(readFileSync(join(src, `static/rigs/${n}.json`), 'utf8'));
    return [n, { lights: lights.length, channels: lights.reduce((s, l) => s + SIZE[l[0]], 0) }];
  }));
  const urls = [];
  const books = join(root, '../docs/manual');
  for (const t of texts) {
    const all = { t, config, stamp, rigs };
    if (t.scenes.live.names.length !== rig.cues.length) throw new Error(`${t.lang}: the rigs have ${rig.cues.length} cues`);
    writeFileSync(join(dist, t.path, 'index.html'), page(all));
    urls.push(t.path);
    // The manual is written in docs/manual, so that it can be read there too.
    const at = join(dist, t.manual.path);
    mkdirSync(at, { recursive: true });
    const book = markdown.manual(readFileSync(join(books, `${t.lang}.md`), 'utf8'), books, `${t.manual.path}pictures/`);
    cpSync(join(books, 'pictures', t.lang), join(at, 'pictures'), { recursive: true });
    writeFileSync(join(at, 'index.html'), manual({ ...all, book, other: texts.find((o) => o !== t).manual.path }));
    if (config.imprint) {
      const name = t.lang === 'de' ? 'impressum' : 'imprint';
      writeFileSync(join(dist, t.path, `${name}.html`), imprint(all));
    }
  }
  writeFileSync(join(dist, '404.html'), missing({ texts, config, stamp }));
  const alternates = texts.map((t) => `<xhtml:link rel="alternate" hreflang="${t.lang}" href="${config.url}${t.path}"/>`).join('');
  writeFileSync(join(dist, 'sitemap.xml'), `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
${urls.map((u) => `<url><loc>${config.url}${u}</loc>${alternates}</url>`).join('\n')}
${texts.map((t) => `<url><loc>${config.url}${t.manual.path}</loc>${texts.map((o) => `<xhtml:link rel="alternate" hreflang="${o.lang}" href="${config.url}${o.manual.path}"/>`).join('')}</url>`).join('\n')}
</urlset>
`);
  writeFileSync(join(dist, 'robots.txt'), `User-agent: *\nAllow: /\nSitemap: ${config.url}/sitemap.xml\n`);

  const keys = (o, at = '') => Object.entries(o).flatMap(([k, v]) => (v && typeof v === 'object' ? keys(v, `${at}${k}.`) : [`${at}${k}`]));
  const [a, b] = texts.map((t) => keys(t));
  const odd = [...a.filter((k) => !b.includes(k)), ...b.filter((k) => !a.includes(k))];
  if (odd.length) throw new Error(`Only in one language: ${odd.join(', ')}`);
  if (!config.imprint) console.warn('Note: no imprint in config.mjs.');
  if (!config.released) console.warn('Note: downloads are shown as not out yet (config.mjs).');
}

const types = { '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'text/javascript', '.json': 'application/json', '.svg': 'image/svg+xml', '.webp': 'image/webp', '.png': 'image/png', '.woff2': 'font/woff2', '.xml': 'application/xml', '.pdf': 'application/pdf' };

await build();
if (process.argv[2] === 'serve') {
  // The same content policy as on Cloudflare, so that a breach shows here first.
  const policy = readFileSync(join(src, 'static/_headers'), 'utf8').match(/Content-Security-Policy: (.+)/)[1];
  createServer(async (req, res) => {
    const path = normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname));
    if (path.endsWith('/')) await build().catch((e) => console.error(e));
    let file = join(dist, path.endsWith('/') ? `${path}index.html` : path);
    if (!existsSync(file) && existsSync(`${file}.html`)) file += '.html';
    const found = file.startsWith(dist) && existsSync(file) && statSync(file).isFile();
    if (!found) file = join(dist, '404.html');
    res.writeHead(found ? 200 : 404, { 'content-type': types[extname(file)] ?? 'application/octet-stream', 'cache-control': 'no-store', 'content-security-policy': policy });
    res.end(readFileSync(file));
  }).listen(4173, '127.0.0.1', () => console.log('http://localhost:4173'));
}
