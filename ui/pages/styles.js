window.pages.styles = async root => {
  const { el, invoke, preview } = wk;
  const { s, save } = await wk.settings();
  const styles = await invoke('get_styles');
  const grid = el('div', { className: 'gallery' });
  const draw = () => grid.replaceChildren(...styles.map(st => {
    const img = el('img', { alt: t(st.name) });
    const card = el('div', { className: 'card' + (s.overlay.style === st.id ? ' selected' : '') },
      el('h3', { textContent: st.name }), img);
    card.onclick = async e => {
      if (e.target.closest('.options')) return;
      s.overlay.style = st.id;
      await save();
      draw();
    };
    const reset = el('button', { textContent: 'Use default metrics' });
    reset.onclick = async () => { s.overlay.metrics = [...st.default_metrics]; await save(); draw(); };
    const options = el('div', { className: 'options' }, reset);
    if (st.supports_name) {
      options.append(wk.field('CPU name', s.overlay, 'show_cpu_name', 'bool', async () => { await save(); draw(); }));
    }
    card.append(options);
    preview(img, st.id);
    return card;
  }));
  root.replaceChildren(el('h2', { textContent: 'Styles' }), grid);
  draw();
};