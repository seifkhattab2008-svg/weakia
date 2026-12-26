(() => {
  const { el, invoke } = wk;
  const { listen, emit } = window.__TAURI__.event;
  const main = document.getElementById('content');
  const toastBox = document.getElementById('toast');
  const tabs = [...document.querySelectorAll('[role=tab]')];
  let current = 'device';
  let live = null;
  let timer;

  const toast = msg => {
    toastBox.textContent = i18n.tError(msg);
    toastBox.classList.add('show');
    clearTimeout(timer);
    timer = setTimeout(() => toastBox.classList.remove('show'), 4000);
  };
  wk.error = toast;

  const fmt = v => v == null ? '—' : Number.isInteger(v) ? String(v) : v.toFixed(1);
  const reading = (label, r) => [t(label), fmt(r?.value), fmt(r?.min), fmt(r?.max), r?.unit || ''];
  const plain = (label, value, unit = '', max = null) =>
    [t(label), typeof value === 'string' ? value || '—' : fmt(value), '—', fmt(max), unit];

  const groups = s => [
    [t('CPU'), `${s.cpu.name} (${s.cpu.cores}C / ${s.cpu.threads}T)`, [
      reading('cpu usage', s.cpu.usage), reading('cpu temp', s.cpu.temp), reading('cpu power', s.cpu.power),
      reading('cpu voltage', s.cpu.voltage), reading('cpu clock', s.cpu.clock_mhz)
    ]],
    ...s.gpus.map(g => [t('GPU'), g.name, [
      reading('gpu usage', g.usage), reading('gpu temp', g.temp), reading('gpu power', g.power),
      reading('gpu clock', g.clock_mhz), reading('memory clock', g.mem_clock_mhz),
      reading('vram', g.vram_used_mb), plain('vram total', g.vram_total_mb, 'MB'),
      reading('fan', g.fan_pct), plain('driver', g.driver)
    ]]),
    [t('RAM'), '', [reading('ram', s.ram_used_mb), plain('ram total', s.ram_total_mb, 'MB')]],
    [t('Storage'), '', s.disks.map(d => plain(`${d.mount} ${d.label} (${t('free')})`, d.free_gb, 'GB', d.total_gb))],
    [t('Network'), '', s.nets.flatMap(n => [
      plain(`${n.name} ↓ ${n.ipv4}`, n.down_bps / 1e6, 'Mbps', n.link_mbps),
      plain(`${n.name} ↑`, n.up_bps / 1e6, 'Mbps', n.link_mbps)
    ])],
    [t('Battery'), '', s.battery.present ? [
      reading('charge', s.battery.percent), plain('state', t(s.battery.state)),
      plain('time left', s.battery.minutes_left, 'min'), plain('health', s.battery.health_pct, '%')
    ] : [plain('Battery', t('None'))]]
  ];

  window.pages.device = async root => {
    let shape = '';
    let cells = [];
    const update = snap => {
      const data = groups(snap);
      const next = JSON.stringify(data.map(([t, name, rows]) => [t, name, rows.map(r => r[0])]));
      if (next === shape) {
        data.flatMap(g => g[2]).forEach((row, i) => row.forEach((v, j) => {
          if (j && cells[i][j].textContent !== v) cells[i][j].textContent = v;
        }));
        return;
      }
      shape = next;
      cells = [];
      root.replaceChildren(el('h2', { textContent: 'Device' }), ...data.map(([title, name, rows]) => {
        const head = el('tr', {}, ...['', 'Now', 'Min', 'Max', 'Unit'].map(h => el('th', { textContent: h })));
        const body = el('tbody', {}, ...rows.map(row => {
          const tds = row.map(v => el('td', { textContent: v }));
          cells.push(tds);
          return el('tr', {}, ...tds);
        }));
        return el('div', { className: 'panel' },
          el('h3', {}, el('span', { textContent: title }), el('small', { textContent: ' ' + name })),
          el('table', {}, el('thead', {}, head), body));
      }));
    };
    update(await invoke('get_snapshot'));
    if (root.isConnected) live = update;
  };

  const show = async name => {
    current = name;
    live = null;
    tabs.forEach(b => {
      const on = b.dataset.page === name;
      b.classList.toggle('active', on);
      b.setAttribute('aria-selected', on);
      b.tabIndex = on ? 0 : -1;
    });
    const view = el('section', { className: 'view' });
    view.setAttribute('role', 'tabpanel');
    main.replaceChildren(view);
    try { await window.pages[name](view); }
    catch (e) { toast(e); }
  };

  tabs.forEach((b, i) => {
    b.onclick = () => show(b.dataset.page);
    b.onkeydown = e => {
      const n = tabs.length;
      const next = { ArrowDown: (i + 1) % n, ArrowUp: (i + n - 1) % n, Home: 0, End: n - 1 }[e.key];
      if (next === undefined) return;
      e.preventDefault();
      tabs[next].focus();
      show(tabs[next].dataset.page);
    };
  });

  document.getElementById('lang').onclick = async () => {
    try {
      const settings = await invoke('get_settings');
      settings.general.language = settings.general.language === 'ar' ? 'en' : 'ar';
      await invoke('set_settings', { settings });
      i18n.setLang(settings.general.language);
      show(current);
    } catch (e) { toast(e); }
  };

  window.weakiaShow = async (name, lang) => {
    i18n.setLang(lang);
    await show(name);
  };

  listen('weakia://snapshot', e => live?.(e.payload));
  listen('weakia://error', e => toast(e.payload));
  // Sent after a hotkey toggle or an overlay drag, so pages never save stale settings.
  listen('weakia://settings', () => show(current));
  i18n.ready.then(() => show(current)).then(() => emit('weakia://ready'));
})();