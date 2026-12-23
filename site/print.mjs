// Prints the manual into PDFs with Chrome: node site/print.mjs, or node site/print.mjs de
// Needs Chrome or Chromium (CHROME says where, if not found) pdftotext from Poppler and ImageMagick.
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import config from './config.mjs';
import { paper } from './src/page.mjs';
import { manual } from './src/markdown.mjs';
import en from './src/text/en.mjs';
import de from './src/text/de.mjs';

const root = dirname(fileURLToPath(import.meta.url));
const books = join(root, '../docs/manual');
const chrome = process.env.CHROME ?? ['/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(existsSync);
if (!chrome) throw new Error('Chrome was not found. Set CHROME to its path.');
const work = mkdtempSync(join(tmpdir(), 'lichtpult-print-'));
const same = (s) => s.replace(/\s+/g, ' ').trim();

const only = process.argv[2];
for (const t of [en, de].filter((x) => !only || x.lang === only)) {
  const at = join(work, t.lang);
  mkdirSync(at);
  // JPEG goes into a PDF as it is; WebP would be unpacked and make it many times larger.
  mkdirSync(join(at, 'pictures'));
  const jpeg = (from, to) => execFileSync('magick', [from, '-quality', '88', '-sampling-factor', '4:4:4', to]);
  for (const f of readdirSync(join(books, 'pictures', t.lang))) jpeg(join(books, 'pictures', t.lang, f), join(at, 'pictures', f.replace('.webp', '.jpg')));
  jpeg(join(root, 'src/static/stage.webp'), join(at, 'stage.jpg'));
  cpSync(join(root, 'src/print.css'), join(at, 'print.css'));
  for (const f of ['icon.svg', 'fonts/manrope.woff2']) cpSync(join(root, 'src/static', f), join(at, f.split('/').at(-1)));
  const book = manual(readFileSync(join(books, `${t.lang}.md`), 'utf8'), books, 'pictures/');
  const pdf = join(at, 'manual.pdf');
  // The page numbers are known only once it has been printed, so it is printed until they stay the same.
  let pages = {};
  for (let round = 0; ; round++) {
    writeFileSync(join(at, 'index.html'), paper({ t, config, book, pages }).replace(/(src="[^"]+)\.webp"/g, '$1.jpg"'));
    execFileSync(chrome, ['--headless=new', '--disable-gpu', '--no-first-run', '--disable-background-networking', `--user-data-dir=${join(work, 'profile')}`, '--no-pdf-header-footer', '--generate-pdf-document-outline', `--print-to-pdf=${pdf}`, `file://${join(at, 'index.html')}`], { stdio: 'ignore', timeout: 120000 });
    const sheets = execFileSync('pdftotext', ['-layout', pdf, '-'], { encoding: 'utf8', maxBuffer: 1 << 26 }).split('\f');
    const found = {};
    let from = sheets.findIndex((s) => s.split('\n').some((l) => same(l) === book.heads[0].text));
    for (const h of book.heads) {
      // Long headings fill two lines.
      const start = (l) => l.length > 2 && (h.text === l || (h.text.startsWith(`${l} `) && l.length > 14));
      const n = sheets.findIndex((s, i) => i >= from && s.split('\n').some((l) => start(same(l))));
      if (n < 0) throw new Error(`"${h.text}" was not found in the PDF.`);
      found[h.id] = n + 1;
      from = n;
    }
    const done = JSON.stringify(found) === JSON.stringify(pages);
    pages = found;
    if (done) break;
    if (round > 4) throw new Error('The page numbers do not settle.');
  }
  const to = join(root, 'src/static', t.manual.pdf);
  mkdirSync(dirname(to), { recursive: true });
  cpSync(pdf, to);
  console.log(to, `${Math.round(readFileSync(to).length / 1024)} KB`);
}
rmSync(work, { recursive: true, force: true });
