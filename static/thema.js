// Thema kiezen voordat er iets getekend wordt, anders flitst de pagina eerst wit. app.js regelt de knoppen.
(() => {
  const dark = matchMedia('(prefers-color-scheme: dark)');
  window.thema = {
    keuze() { try { return localStorage.getItem('thema') || 'auto'; } catch { return 'auto'; } },
    toepassen(k = this.keuze()) {
      document.documentElement.dataset.theme = k === 'dark' || (k !== 'light' && dark.matches) ? 'dark' : 'light';
    },
    systeem: dark,
  };
  thema.toepassen();
})();
