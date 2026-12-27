(() => {
  const rows = document.getElementById('rows');
  const { invoke } = window.__TAURI__.core;
  const show = (r, unit) => r?.value == null ? '—' : `${Math.round(r.value)} ${unit}`;
  const draw = s => {
    // The graphics card with the most memory, as in the session statistics.
    const g = [...s.gpus].sort((a, b) => b.vram_total_mb - a.vram_total_mb)[0];
    rows.replaceChildren(...[
      ['cpu usage', show(s.cpu.usage, '%')], ['cpu temp', show(s.cpu.temp, '°C')],
      ['gpu usage', show(g?.usage, '%')], ['gpu temp', show(g?.temp, '°C')],
      ['ram', s.ram_used_mb.value == null ? '—' : `${(s.ram_used_mb.value / 1024).toFixed(1)} GB`]
    ].map(([label, value]) => {
      const row = document.createElement('div');
      row.style.cssText = 'display:flex;justify-content:space-between;padding:3px 0;pointer-events:none';
      row.append(...[t(label), value].map(textContent => Object.assign(document.createElement('span'), { textContent })));
      return row;
    }));
  };
  document.body.onmousedown = e => { if (e.button === 0) window.__TAURI__.window.getCurrentWindow().startDragging(); };
  window.__TAURI__.event.listen('weakia://snapshot', e => draw(e.payload));
  i18n.ready.then(() => invoke('get_snapshot')).then(draw);
})();
