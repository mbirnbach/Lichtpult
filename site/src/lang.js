// The start page is English. Browsers that prefer German go to /de/, unless someone chose a language here before.
(() => {
  document.documentElement.classList.add('js');
  let chosen = null;
  try { chosen = localStorage.getItem('lang'); } catch {}
  if (location.pathname === '/') {
    const first = (navigator.languages || [navigator.language || 'en']).find((l) => /^(de|en)\b/i.test(l)) || 'en';
    if ((chosen || first).toLowerCase().startsWith('de')) location.replace('/de/' + location.search + location.hash);
  }
  addEventListener('click', (e) => {
    const a = e.target.closest?.('[data-lang]');
    if (!a) return;
    try { localStorage.setItem('lang', a.dataset.lang); } catch {}
  });
})();
