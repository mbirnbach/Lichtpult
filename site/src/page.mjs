// The HTML of every page. Words come from text/, switches from ../config.mjs.
const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const SYSTEMS = ['mac', 'windows', 'linux'];

const head = ({ t, config, stamp, title = t.title, extra = '' }) => `<!doctype html>
<html lang="${t.lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}</title>
<meta name="theme-color" content="#000000">
<meta name="color-scheme" content="dark">
<link rel="icon" href="/icon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="/icon.png">
<link rel="preload" href="/fonts/manrope.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="${stamp['style.css']}">
${extra}</head>`;

const bar = (t, config, links, other = t.other.path) => `<header class="bar">
<a class="mark" href="${t.path}" aria-label="Lichtpult"><img src="/logo.svg" width="145" height="32" alt="Lichtpult"></a>
<nav aria-label="${esc(t.nav.menu)}">${links}<a class="tongue" href="${other}" hreflang="${t.other.lang}" lang="${t.other.lang}" data-lang="${t.other.lang}">${t.other.label}</a></nav>
</header>`;

const foot = (t, config) => `<footer>
<p>${esc(t.foot.lightkey)}</p>
<p>${esc(t.foot.privacy)}</p>
<p class="ends">${config.imprint ? `<a href="${t.path}${t.lang === 'de' ? 'impressum' : 'imprint'}">${t.foot.imprint}</a>` : ''}${config.repoPublic ? `<a href="${config.repo}">GitHub</a>` : ''}<a href="${t.other.path}" hreflang="${t.other.lang}" lang="${t.other.lang}" data-lang="${t.other.lang}">${t.other.label}</a></p>
</footer>`;

const rows = (list) => `<dl>${list.map(([a, b]) => `<div><dt>${esc(a)}</dt><dd>${esc(b)}</dd></div>`).join('')}</dl>`;

const part = (t) => (c, i) => `<div class="part" id="app-${c.id}" role="tabpanel" aria-labelledby="tab-${c.id}"${i ? ' data-later' : ''}>
<img class="shot" src="/shots/${t.lang}/${c.shot}.webp" srcset="/shots/${t.lang}/${c.shot}-small.webp 1364w, /shots/${t.lang}/${c.shot}.webp 2728w" sizes="(min-width: 1500px) 1400px, 94vw" width="2728" height="1688" loading="lazy" decoding="async" alt="${esc(c.alt)}">
<div class="about"><div><h3>${esc(c.h2)}</h3><p>${esc(c.text)}</p></div>${rows(c.rows)}</div>
</div>`;

const files = (config, os) => Object.entries(config.files[os]).map(([kind, f]) => [kind, `${config.repo}/releases/download/v${config.version}/${f.replace('{v}', config.version)}`]);

export function page({ t, config, stamp, rigs }) {
  const here = config.url + t.path;
  const about = {
    '@context': 'https://schema.org', '@type': 'SoftwareApplication', name: 'Lichtpult', url: here, description: t.description, inLanguage: t.lang,
    applicationCategory: 'MultimediaApplication', operatingSystem: 'macOS, Windows, Linux', license: 'https://www.gnu.org/licenses/gpl-3.0.html',
    offers: { '@type': 'Offer', price: 0, priceCurrency: 'EUR' },
  };
  const words = config.released ? t.get.ready : t.get.soon;
  const extra = `<meta name="description" content="${esc(t.description)}">
<link rel="canonical" href="${here}">
<link rel="alternate" hreflang="${t.lang}" href="${here}">
<link rel="alternate" hreflang="${t.other.lang}" href="${config.url}${t.other.path}">
<link rel="alternate" hreflang="x-default" href="${config.url}/">
<meta property="og:type" content="website">
<meta property="og:title" content="${esc(t.title)}">
<meta property="og:description" content="${esc(t.description)}">
<meta property="og:url" content="${here}">
<meta property="og:image" content="${config.url}/preview.jpg">
<meta property="og:locale" content="${t.lang === 'de' ? 'de_DE' : 'en_GB'}">
<meta name="twitter:card" content="summary_large_image">
<script src="${stamp['lang.js']}"></script>
<script type="module" src="${stamp['app.js']}"></script>
<link rel="modulepreload" href="/stage.js">
<link rel="modulepreload" href="/show.js">
<script type="application/ld+json">${JSON.stringify(about).replace(/</g, '\\u003c')}</script>
`;
  const pad = (attr, name, on, more = '') => `<button type="button" class="pad" ${attr} aria-pressed="${on}"><span>${esc(name)}</span>${more}</button>`;
  const { hero, scenes } = t;
  return `${head({ t, config, stamp, extra })}
<body data-words="${esc(JSON.stringify({ get: words, curve: scenes.curve }))}">
<a class="skip" href="#main">${esc(t.skip)}</a>
<canvas id="stage" role="img" aria-label="${esc(hero.stage)}"></canvas>
<div id="tags" aria-hidden="true"></div>
${bar(t, config, `<a href="#live">${esc(t.nav.play)}</a><a href="#app">${esc(t.nav.app)}</a><a href="#connect">${esc(t.nav.connect)}</a><a class="handy" href="${t.manual.path}">${esc(t.manual.name)}</a><a href="#download">${esc(t.nav.download)}</a>`)}
<main id="main">
<section class="scene hero" data-shot="hero" data-cue="0"><div class="view">
<h1>${esc(hero.h1)}</h1>
<div class="below">
<div class="lead"><p>${esc(hero.lead)}</p><a class="go" href="#download" data-get>${esc(words.other)}</a></div>
<div class="pads rigs" role="group" aria-label="${esc(hero.choose)}">${Object.entries(hero.rigs).map(([k, n]) => pad(`data-rig="${k}"`, n, k === 'club', `<small><span>${rigs[k].lights} ${esc(hero.lights)},</span> <span>${rigs[k].channels} ${esc(hero.channels)}</span></small>`)).join('')}</div>
</div>
</div></section>
<section class="scene side" id="lamps" data-shot="truss" data-cue="2"><div class="view"><div class="say"><h2>${esc(scenes.patch.h2)}</h2><p>${esc(scenes.patch.text)}</p></div></div></section>
<section class="scene side aim" id="aim" data-shot="desk" data-cue="1"><div class="view"><div class="say"><h2>${esc(scenes.aim.h2)}</h2><p class="mouse">${esc(scenes.aim.text)}</p><p class="touch">${esc(scenes.aim.touch)}</p></div></div></section>
<section class="scene draw" id="effect" data-shot="low" data-cue="0"><div class="view">
<div class="say"><h2>${esc(scenes.curve.h2)}</h2><p>${esc(scenes.curve.text)}</p><button type="button" class="quiet" id="again">${esc(scenes.curve.reset)}</button></div>
<div id="curve" role="group" aria-label="${esc(scenes.curve.label)}"></div>
</div></section>
<section class="scene play" id="live" data-shot="front" data-cue="3"><div class="view">
<div class="say"><h2>${esc(scenes.live.h2)}</h2><p>${esc(scenes.live.text)}</p></div>
<div class="desk"><div class="pads cues" role="group" aria-label="${esc(scenes.live.keys)}">${scenes.live.names.map((c, i) => pad(`data-go="${i}"`, c, i === 3)).join('')}</div>
<div class="pads hold">${pad('id="freeze"', scenes.live.freeze, false)}${pad('id="blackout"', scenes.live.blackout, false)}</div>
<canvas id="dmx" aria-hidden="true"></canvas></div>
</div></section>
<div class="day">
<section id="app">
<div class="top"><h2>${esc(t.app.h2)}</h2><p>${esc(t.app.text)}</p></div>
<div class="tabs" role="tablist" aria-label="${esc(t.app.tabs)}" hidden>${t.tour.map((c, i) => `<button type="button" role="tab" id="tab-${c.id}" aria-controls="app-${c.id}" aria-selected="${!i}"${i ? ' tabindex="-1"' : ''}>${esc(c.name)}</button>`).join('')}</div>
${t.tour.map(part(t)).join('\n')}
</section>
<section id="connect">
<h2>${esc(t.connect.h2)}</h2>
<div class="ways">${t.connect.groups.map(([n, l]) => `<div><h3>${esc(n)}</h3>${rows(l)}</div>`).join('')}</div>
</section>
<section class="ai">
<p class="quote">${esc(t.connect.ai.quote)}</p>
<div><h2>${esc(t.connect.ai.h3)}</h2><p>${esc(t.connect.ai.text)}</p>
<p class="cmd">${esc(t.connect.ai.others)}<code>claude mcp add --transport http lichtpult http://127.0.0.1:21680/mcp</code></p></div>
<img class="shot" src="${t.manual.path}pictures/assistant.webp" width="2768" height="1568" loading="lazy" decoding="async" alt="${esc(t.connect.ai.alt)}">
</section>
<section class="free">
<h2>${esc(t.open.h2)}</h2>
<div><p>${esc(t.open.text)}</p>
<p>${config.repoPublic ? `<a href="${config.repo}">${esc(t.open.repo)}</a>` : esc(t.open.repoSoon)}</p></div>
<div class="yet"><h3>${esc(t.open.notYet)}</h3><p>${esc(t.open.missing)}</p></div>
</section>
</div>
<section class="scene last" id="download" data-shot="band" data-cue="0"><div class="view">
<h2>${esc(t.download.h2)}</h2>
<p>${esc(config.released ? t.download.ready.replace('{v}', config.version) : t.download.soon)}</p>${config.released ? `
<p class="mobile" hidden>${esc(t.download.mobile)}</p>` : ''}
<ul>${SYSTEMS.map((os) => `<li data-os="${os}"><span>${t.download.names[os]}</span>${config.released
    ? `<div class="files">${files(config, os).map(([kind, u]) => `<a class="${kind === 'usb' ? 'more' : 'go'}" href="${u}">${esc(t.download.kinds[kind])}<span class="hush"> ${t.download.names[os]}</span></a>`).join('')}</div>`
    : `<em>${esc(t.download.wait)}</em>`}<small hidden>${esc(t.download.yours)}</small></li>`).join('')}</ul>${config.released ? `
<p class="help"><a href="${t.manual.path}#${t.manual.installing}">${esc(t.download.help)}</a></p>` : ''}
${foot(t, config)}
</div></section>
</main>
</body>
</html>
`;
}

const contents = (heads) => `<ol>${heads.filter((h) => h.level === 2).map((h) => `<li><a href="#${h.id}">${esc(h.text)}</a></li>`).join('')}</ol>`;

/** The manual as a page: the contents stay beside it on wide screens. */
export const manual = ({ t, config, stamp, book, other }) => `${head({ t, config, stamp, title: `Lichtpult: ${t.manual.name}`, extra: `<meta name="description" content="${esc(t.manual.lead)}">
<link rel="canonical" href="${config.url}${t.manual.path}">
<link rel="alternate" hreflang="${t.lang}" href="${config.url}${t.manual.path}">
<link rel="alternate" hreflang="${t.other.lang}" href="${config.url}${other}">
<script src="${stamp['lang.js']}"></script>
` })}
<body class="manual">
<a class="skip" href="#main">${esc(t.skip)}</a>
<div class="cover">
${bar(t, config, `<a href="${t.path}#app">${esc(t.nav.app)}</a><a href="${t.path}#download">${esc(t.nav.download)}</a>`, other)}
<div class="lead"><h1>${esc(t.manual.name)}</h1><p>${esc(t.manual.lead)}</p><a class="go" href="${t.manual.pdf}" download>${esc(t.manual.print)}</a></div>
</div>
<div class="day"><div class="book">
<nav class="toc" aria-label="${esc(t.manual.contents)}"><details open><summary>${esc(t.manual.contents)}</summary>${contents(book.heads)}</details></nav>
<main id="main">
${book.chapters.filter(Boolean).map((c) => `<section>\n${c}\n</section>`).join('\n')}
</main>
</div></div>
<div class="end">${foot(t, config)}</div>
</body>
</html>
`;

/** The same for paper. `pages` says on which page each heading is, once that is known. */
export const paper = ({ t, config, book, pages = {} }) => `<!doctype html>
<html lang="${t.lang}">
<head><meta charset="utf-8"><title>Lichtpult: ${esc(t.manual.name)}</title><link rel="stylesheet" href="print.css"></head>
<body>
<section class="front"><img class="icon" src="icon.svg" alt=""><h1>Lichtpult</h1><p class="what">${esc(t.manual.name)}</p>
<img class="stage" src="stage.webp" alt="">
<p class="version">${esc(t.manual.version.replace('{v}', config.version))}<br>${esc(config.url.replace('https://', ''))}</p></section>
<section class="contents"><h2>${esc(t.manual.contents)}</h2>${book.heads.map((h) => `<p class="l${h.level}"><a href="#${h.id}"><span>${esc(h.text)}</span><i></i><b>${pages[h.id] ?? ''}</b></a></p>`).join('')}</section>
${book.chapters.filter(Boolean).map((c) => `<section class="chapter">\n${c.replace(/<a href="#([^"]+)">(.*?)<\/a>/g, (_, to, x) => `<a href="#${to}">${x}</a> (${esc(t.manual.page)} ${pages[to] ?? '00'})`).replace(/ loading="lazy" decoding="async"/g, '')}\n</section>`).join('\n')}
<section class="legal"><p>${esc(t.manual.legal)}</p><p>${esc(t.foot.lightkey)}</p></section>
</body>
</html>
`;

export const missing = ({ texts, config, stamp }) => `${head({ t: texts[0], config, stamp, title: 'Lichtpult: 404', extra: '<meta name="robots" content="noindex">\n' })}
<body class="plain">
${bar(texts[0], config, '')}
<main>${texts.map((t) => `<section lang="${t.lang}"><h1>${esc(t.missing.h1)}</h1><p>${esc(t.missing.text)} <a href="${t.path}">${esc(t.missing.back)}</a></p></section>`).join('')}</main>
</body>
</html>
`;

export const imprint = ({ t, config, stamp }) => `${head({ t, config, stamp, title: `Lichtpult: ${t.foot.imprint}`, extra: '<meta name="robots" content="noindex">\n' })}
<body class="plain">
${bar(t, config, '')}
<main><h1>${t.foot.imprint}</h1><p>${config.imprint.map(esc).join('<br>')}</p><p>${esc(t.foot.privacy)}</p></main>
</body>
</html>
`;
