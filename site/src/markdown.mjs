// Turns the manual (docs/manual/*.md) into HTML. Knows only what the manual uses.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

/** The address of a heading, the same as on GitHub. */
export const slug = (s) => s.toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, '').trim().replace(/\s/g, '-');

/** Width and height of a WebP file. */
export function size(file) {
  const b = readFileSync(file);
  const kind = b.toString('latin1', 12, 16);
  if (kind === 'VP8X') return [1 + b.readUIntLE(24, 3), 1 + b.readUIntLE(27, 3)];
  if (kind === 'VP8L') { const n = b.readUInt32LE(21); return [1 + (n & 0x3fff), 1 + ((n >> 14) & 0x3fff)]; }
  if (kind === 'VP8 ') return [b.readUInt16LE(26) & 0x3fff, b.readUInt16LE(28) & 0x3fff];
  throw new Error(`${file} is not a WebP picture.`);
}

/** Returns the title, the headings and the HTML in parts: before the first chapter, then one per chapter. */
export function manual(text, folder, pictures) {
  const heads = [];
  const links = [];
  const inline = (s) => s.split(/(`[^`]+`)/).map((x) => (x.length > 2 && x[0] === '`'
    ? `<code>${esc(x.slice(1, -1))}</code>`
    : esc(x).replace(/\*\*(.+?)\*\*/g, '<b>$1</b>').replace(/\*(.+?)\*/g, '<em>$1</em>')
      .replace(/\[([^\]]+)\]\(#([^)]+)\)/g, (_, t, to) => { links.push(to); return `<a href="#${to}">${t}</a>`; }))).join('');
  const lines = text.replace(/\r/g, '').split('\n');
  const chapters = [[]];
  const out = (h) => chapters.at(-1).push(h);
  let title = '';
  let i = 0;
  const list = /^(- |\d+\. )/;
  const starts = /^(#|- |\d+\. |\||>|```|!\[)/;
  while (i < lines.length) {
    const l = lines[i];
    let m;
    if (!l.trim()) { i++; } else if ((m = l.match(/^(#{1,3}) (.+)/))) {
      i++;
      if (m[1].length === 1) { title = m[2]; continue; }
      const h = { level: m[1].length, text: m[2], id: slug(m[2]) };
      if (heads.some((o) => o.id === h.id)) throw new Error(`Two headings are called "${h.text}".`);
      heads.push(h);
      if (h.level === 2) chapters.push([]);
      out(`<h${h.level} id="${h.id}">${inline(h.text)}</h${h.level}>`);
    } else if (l.startsWith('```')) {
      const from = ++i;
      while (i < lines.length && !lines[i].startsWith('```')) i++;
      out(`<pre><code>${esc(lines.slice(from, i++).join('\n'))}</code></pre>`);
    } else if ((m = l.match(/^!\[([^\]]*)\]\(([^)]+)\)$/))) {
      const name = m[2].split('/').at(-1);
      const [w, h] = size(join(folder, m[2]));
      // Small windows are not blown up: the pictures have two dots per point.
      out(`<figure${w < 1500 ? ' class="small"' : ''}><img src="${pictures}${name}" width="${w}" height="${h}" loading="lazy" decoding="async" alt="${esc(m[1])}"></figure>`);
      i++;
    } else if (l.startsWith('|')) {
      const rows = [];
      while (i < lines.length && lines[i].startsWith('|')) rows.push(lines[i++].trim().replace(/^\||\|$/g, '').split(/(?<!\\)\|/).map((c) => inline(c.trim().replace(/\\\|/g, '|'))));
      const [top, , ...rest] = rows;
      out(`<table><thead><tr>${top.map((c) => `<th scope="col">${c}</th>`).join('')}</tr></thead><tbody>${rest.map((r) => `<tr>${r.map((c) => `<td>${c}</td>`).join('')}</tr>`).join('')}</tbody></table>`);
    } else if (l.startsWith('>')) {
      const box = [];
      while (i < lines.length && lines[i].startsWith('>')) box.push(lines[i++].replace(/^> ?/, ''));
      out(`<aside><p>${inline(box.join(' '))}</p></aside>`);
    } else if (list.test(l)) {
      const kind = l.startsWith('- ') ? 'ul' : 'ol';
      const from = kind === 'ol' ? Number.parseInt(l, 10) : 1;
      const items = [];
      while (i < lines.length && lines[i].trim() && (list.test(lines[i]) || /^\s/.test(lines[i]))) {
        if (list.test(lines[i])) items.push(lines[i].replace(list, '')); else items[items.length - 1] += ` ${lines[i].trim()}`;
        i++;
      }
      out(`<${kind}${from > 1 ? ` start="${from}"` : ''}>${items.map((x) => `<li>${inline(x)}</li>`).join('')}</${kind}>`);
    } else {
      const p = [];
      while (i < lines.length && lines[i].trim() && (!p.length || !starts.test(lines[i]))) p.push(lines[i++].trim());
      out(`<p>${inline(p.join(' '))}</p>`);
    }
  }
  const lost = links.filter((to) => !heads.some((h) => h.id === to));
  if (lost.length) throw new Error(`Links to headings that are not there: ${lost.join(', ')}`);
  return { title, heads, chapters: chapters.map((c) => c.join('\n')) };
}
