window.pages.items = async root => {
  const { el, preview } = wk;
  const { s, save } = await wk.settings();
  const o = s.overlay;
  const all = ['fps', 'frametime', 'cpu_usage', 'cpu_temp', 'cpu_power', 'cpu_clock', 'cpu_voltage',
    'gpu_usage', 'gpu_temp', 'gpu_power', 'gpu_clock', 'gpu_voltage', 'gpu_mem_clock', 'vram', 'ram'];
  const order = [...o.metrics, ...all.filter(m => !o.metrics.includes(m))];
  const on = new Set(o.metrics);
  const img = el('img', { alt: t('Preview') });
  const list = el('ul', { className: 'metrics' });
  const commit = async () => {
    o.metrics = order.filter(m => on.has(m));
    await save();
    preview(img, o.style);
  };
  let from = null;
  const draw = () => list.replaceChildren(...order.map((m, i) => {
    const box = el('input', { type: 'checkbox', checked: on.has(m) });
    box.onchange = () => { box.checked ? on.add(m) : on.delete(m); commit(); };
    const li = el('li', { draggable: true }, el('span', { textContent: '⠿ ' + t(m.replaceAll('_', ' ')) }), box);
    li.ondragstart = e => { from = i; e.dataTransfer.setData('text/plain', m); };
    li.ondragover = e => e.preventDefault();
    li.ondrop = e => {
      e.preventDefault();
      if (from === null) return;
      order.splice(i, 0, ...order.splice(from, 1));
      from = null;
      draw();
      commit();
    };
    return li;
  }));
  root.replaceChildren(el('h2', { textContent: 'Items' }),
    wk.field('Show units', o, 'show_units', 'bool', commit),
    wk.field('Show labels', o, 'show_labels', 'bool', commit),
    el('div', { className: 'split' }, list, img));
  draw();
  preview(img, o.style);
};