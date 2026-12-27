window.pages.performance = async function render(root) {
  const { el, invoke, field } = wk;
  const { s, save } = await wk.settings();

  const group = (title, key, ...kids) => {
    const box = el('details', { className: 'panel', open: s.performance_ui[key] }, el('summary', { textContent: title }), ...kids);
    box.ontoggle = () => {
      if (s.performance_ui[key] === box.open) return;
      s.performance_ui[key] = box.open;
      save();
    };
    return box;
  };

  const cells = [];
  const table = rows => el('table', {}, el('tbody', {}, ...rows.map(([label, unit, get]) => {
    const value = el('td', { textContent: '—' });
    cells.push([value, get]);
    return el('tr', {}, el('td', { textContent: label }), value, el('td', { textContent: unit }));
  })));

  const num = v => v == null ? '—' : v.toFixed(1);
  const clock = n => [n / 3600, n / 60 % 60, n % 60].map(v => String(Math.floor(v)).padStart(2, '0')).join(':');

  const button = (text, command) => {
    const b = el('button', { textContent: text });
    b.onclick = () => invoke(command).then(refresh).catch(wk.error);
    return b;
  };
  const state = el('p');

  const list = el('ul', { className: 'metrics' });

  const refresh = async () => {
    const alerts = await invoke('get_alerts');
    list.replaceChildren(...(alerts.length ? alerts.map(a => el('li', {},
      el('span', { textContent: t(a.source) }),
      el('span', { className: 'ltr', textContent: `${Math.round(a.value)} / ${Math.round(a.limit)} · ${new Date(a.ts_ms).toLocaleTimeString()}` })))
      : [el('li', { textContent: t('No alerts yet.') })]));
    const data = await invoke('get_session');
    state.textContent = t(data.running ? 'Session running' : 'Session stopped');
    cells.forEach(([cell, get]) => { cell.textContent = get(data); });
  };

  root.replaceChildren(el('h2', { textContent: 'Performance' }),
    el('p', { className: 'warning', textContent: 'FPS values need administrator rights.' }),
    group('Session', 'session_open',
      field('Detect games automatically', s.session, 'auto_detect', 'bool', save),
      field('Rolling window (seconds)', s.session, 'window_s', 'number', save, { min: 10, max: 600 }),
      state, button('Start session', 'session_start'), button('Stop session', 'session_stop'),
      table([
        ['Play time', '', d => clock(d.elapsed_s)],
        ['Average FPS', 'fps', d => num(d.avg_fps)],
        ['Minimum FPS', 'fps', d => num(d.min_fps)],
        ['Maximum FPS', 'fps', d => num(d.max_fps)],
        ['1% low', 'fps', d => num(d.low_1_fps)],
        ['0.1% low', 'fps', d => num(d.low_01_fps)]
      ])),
    group('Frame timing', 'frames_open', table([
      ['Average frame time', 'ms', d => num(d.frame_avg_ms)],
      ['Worst frame time', 'ms', d => num(d.frame_worst_ms)],
      ['Jitter', 'ms', d => num(d.jitter_ms)],
      ['Stutters', '', d => d.avg_fps == null ? '—' : String(d.stutters)]
    ])),
    group('Alerts', 'alerts_open',
      field('CPU temperature alert', s.alerts, 'cpu_temp_on', 'bool', save),
      field('CPU temperature limit (°C)', s.alerts, 'cpu_temp_limit', 'number', save),
      field('GPU temperature alert', s.alerts, 'gpu_temp_on', 'bool', save),
      field('GPU temperature limit (°C)', s.alerts, 'gpu_temp_limit', 'number', save),
      field('Disk temperature alert', s.alerts, 'disk_temp_on', 'bool', save),
      field('Disk temperature limit (°C)', s.alerts, 'disk_temp_limit', 'number', save),
      field('Low FPS alert', s.alerts, 'fps_on', 'bool', save),
      field('FPS floor', s.alerts, 'fps_floor', 'number', save),
      field('Seconds below floor', s.alerts, 'fps_seconds', 'number', save),
      field('High ping alert (pings 1.1.1.1)', s.alerts, 'ping_on', 'bool', save),
      field('Ping limit (ms)', s.alerts, 'ping_limit', 'number', save),
      field('Cooldown (seconds)', s.alerts, 'cooldown_s', 'number', save),
      list),
    group('Reports', 'reports_open', el('p', { textContent: 'Coming in the next update.' })));

  await refresh();
  // Stops by itself once another page replaces this one.
  const tick = () => setTimeout(async () => {
    if (!root.isConnected) return;
    await refresh().catch(wk.error);
    tick();
  }, 1000);
  tick();
};
