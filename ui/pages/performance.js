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

  const metrics = el('tbody');
  const report = el('tbody');
  const month = el('div');
  month.style.cssText = 'display:grid;grid-template-columns:repeat(7,32px);gap:4px;margin:12px 0';

  const exportButton = el('button', { textContent: 'Export HTML report' });
  exportButton.onclick = async () => {
    try {
      const sessions = await invoke('get_history');
      const cell = (tag, v) => el(tag, { textContent: v });
      const head = ['Date', 'Game', 'Play time', 'Average FPS', '1% low', '0.1% low', 'Worst frame time', 'Stutters',
        'Highest CPU temperature', 'Highest GPU temperature'];
      const rows = sessions.map(r => el('tr', {}, ...[new Date(r.ended_ms).toLocaleString(), r.game || '—', clock(r.elapsed_s),
        num(r.avg_fps), num(r.low_1_fps), num(r.low_01_fps), num(r.frame_worst_ms), String(r.stutters),
        num(r.cpu_temp_max), num(r.gpu_temp_max)].map(v => cell('td', v))));
      const table = el('table', {}, el('tr', {}, ...head.map(h => cell('th', t(h)))), ...rows);
      const { lang, dir } = document.documentElement;
      const html = `<!doctype html><html lang="${lang}" dir="${dir}"><meta charset="utf-8"><title>weakia</title>`
        + '<style>body{font-family:Segoe UI,sans-serif;margin:24px}table{border-collapse:collapse}td,th{border:1px solid #999;padding:6px 10px}</style>'
        + `<h1>weakia</h1>${table.outerHTML}</html>`;
      await invoke('open_folder', { path: await invoke('export_report', { html }) });
    } catch (e) { wk.error(e); }
  };

  const cardButton = el('button', { textContent: 'Save share card' });
  cardButton.onclick = async () => {
    try {
      const [r] = await invoke('get_history');
      if (!r) throw t('No saved sessions yet.');
      const canvas = el('canvas', { width: 800, height: 450 });
      const c = canvas.getContext('2d');
      const rtl = document.documentElement.dir === 'rtl';
      c.fillStyle = '#17121f';
      c.fillRect(0, 0, 800, 450);
      c.direction = rtl ? 'rtl' : 'ltr';
      const x = rtl ? 750 : 50;
      c.fillStyle = '#a855f7';
      c.font = 'bold 40px Segoe UI';
      c.fillText(`weakia · ${r.game || ''}`, x, 80, 700);
      c.fillStyle = '#fff';
      c.font = '30px Segoe UI';
      [['Play time', clock(r.elapsed_s)], ['Average FPS', num(r.avg_fps)], ['1% low', num(r.low_1_fps)], ['0.1% low', num(r.low_01_fps)]]
        .forEach(([label, value], i) => c.fillText(`${t(label)}: ${value}`, x, 160 + i * 65));
      const png = Array.from(atob(canvas.toDataURL('image/png').split(',')[1]), ch => ch.charCodeAt(0));
      await invoke('open_folder', { path: await invoke('save_card', { png }) });
    } catch (e) { wk.error(e); }
  };
  // Two clicks, because there is no undo.
  const clearButton = el('button', { textContent: 'Clear history' });
  clearButton.onclick = () => {
    if (clearButton.textContent !== t('Press again to delete')) {
      clearButton.textContent = t('Press again to delete');
      setTimeout(() => { clearButton.textContent = t('Clear history'); }, 3000);
      return;
    }
    invoke('clear_history').then(refresh).catch(wk.error);
  };

  const games = el('ul', { className: 'metrics' });
  const drawGames = () => games.replaceChildren(...s.profiles.games.map(g => {
    const remove = el('button', { textContent: 'Remove' });
    remove.onclick = () => { s.profiles.games = s.profiles.games.filter(o => o.exe !== g.exe); save(); drawGames(); };
    return el('li', {}, el('span', { className: 'ltr', textContent: `${g.exe} · ${g.style}` }), remove);
  }));
  const addGame = el('button', { textContent: 'Save current overlay for this game' });
  addGame.onclick = async () => {
    try {
      const { game } = await invoke('get_session');
      if (!game) throw t('No game detected yet.');
      const { style, metrics } = (await invoke('get_settings')).overlay;
      s.profiles.games = [...s.profiles.games.filter(o => o.exe !== game), { exe: game, style, metrics }];
      await save();
      drawGames();
    } catch (e) { wk.error(e); }
  };
  drawGames();

  // Speed test, program lists, logs and the fan chart.
  const speed = el('p', { textContent: 'Not tested yet.' });
  const speedButton = el('button', { textContent: 'Run speed test' });
  speedButton.onclick = async () => {
    if (!confirm(t('This downloads 25 MB from and uploads 10 MB to speed.cloudflare.com. Continue?'))) return;
    speedButton.disabled = true;
    speed.textContent = t('Testing…');
    try {
      const [down, up] = await invoke('speed_test');
      speed.textContent = `↓ ${num(down)} Mbps   ↑ ${num(up)} Mbps`;
    } catch (e) { speed.textContent = i18n.tError(e); }
    speedButton.disabled = false;
  };
  const ramList = el('tbody'), cpuList = el('tbody'), throttleList = el('tbody'), crashList = el('tbody');
  const minutes = el('p', { className: 'ltr' });
  const energy = el('p');
  const fanPoints = [];
  const fanCanvas = el('canvas', { width: 480, height: 180 });
  const fanBox = el('div', { hidden: true }, el('h3', { textContent: 'Fan speed against GPU temperature' }), fanCanvas);
  const rowsOf = (body, rows, empty) => body.replaceChildren(...(rows.length ? rows : [[t(empty)]])
    .map(cells => el('tr', {}, ...cells.map(textContent => el('td', { textContent })))));
  const extras = async data => {
    const [logs, snap] = [await invoke('get_logs'), await invoke('get_snapshot')];
    rowsOf(ramList, logs.top_ram.map(([name, mb]) => [name, `${Math.round(mb)} MB`]), 'No reading');
    rowsOf(cpuList, logs.top_cpu.map(([name, pct]) => [name, `${pct.toFixed(1)} %`]), 'No reading');
    const when = ms => new Date(ms).toLocaleString();
    rowsOf(throttleList, logs.throttles.map(e => [when(e.ts_ms), e.part, t(e.reason), e.clock_mhz == null ? '—' : `${Math.round(e.clock_mhz)} MHz`]), 'Nothing logged.');
    rowsOf(crashList, logs.crashes.map(e => [when(e.ts_ms), e.name, e.code == null ? t('Did not close cleanly') : '0x' + e.code.toString(16).toUpperCase()]), 'Nothing logged.');
    minutes.textContent = data.minute_fps.length ? data.minute_fps.map(v => v.toFixed(0)).join('  ') : '—';
    energy.textContent = data.energy_wh == null ? '—' : `${data.energy_wh.toFixed(2)} Wh`;
    // The chart stays hidden on machines that report no fan.
    const gpu = [...snap.gpus].sort((a, b) => b.vram_total_mb - a.vram_total_mb)[0];
    if (gpu?.temp.value == null || gpu?.fan_pct.value == null) return;
    fanPoints.push([gpu.temp.value, gpu.fan_pct.value]);
    if (fanPoints.length > 300) fanPoints.shift();
    fanBox.hidden = false;
    const c = fanCanvas.getContext('2d');
    c.clearRect(0, 0, 480, 180);
    c.strokeStyle = c.fillStyle = '#888';
    c.strokeRect(36, 8, 436, 148);
    c.fillText('100%', 4, 14); c.fillText('0%', 16, 156); c.fillText('20 °C', 36, 172); c.fillText('100 °C', 440, 172);
    c.fillStyle = '#A855F7';
    for (const [temp, fan] of fanPoints) {
      c.fillRect(36 + Math.min(Math.max(temp - 20, 0), 80) / 80 * 432, 152 - Math.min(fan, 100) / 100 * 144, 4, 4);
    }
  };

  const refresh = async () => {
    const sessions = await invoke('get_history');
    const [last, before] = sessions;
    const today = new Date();
    const played = {};
    sessions.forEach(r => {
      const d = new Date(r.ended_ms);
      if (d.getMonth() === today.getMonth() && d.getFullYear() === today.getFullYear())
        played[d.getDate()] = (played[d.getDate()] || 0) + r.elapsed_s;
    });
    const days = new Date(today.getFullYear(), today.getMonth() + 1, 0).getDate();
    month.replaceChildren(...Array.from({ length: days }, (_, i) => {
      const seconds = played[i + 1] || 0;
      const box = el('div', { textContent: String(i + 1), title: clock(seconds) });
      // Full colour from three hours of play.
      box.style.cssText = `text-align:center;padding:6px 0;border-radius:4px;border:1px solid #8884;`
        + `background:rgba(168,85,247,${seconds ? 0.2 + 0.8 * Math.min(seconds / 10800, 1) : 0})`;
      return box;
    }));
    const rows = [['Game', r => r.game || '—'], ['Play time', r => clock(r.elapsed_s)], ['Average FPS', r => num(r.avg_fps)], ['1% low', r => num(r.low_1_fps)],
      ['0.1% low', r => num(r.low_01_fps)], ['Worst frame time', r => num(r.frame_worst_ms)], ['Stutters', r => String(r.stutters)],
      ['Highest CPU temperature', r => num(r.cpu_temp_max)], ['Highest GPU temperature', r => num(r.gpu_temp_max)]];
    const line = (tag, cells) => el('tr', {}, ...cells.map(textContent => el(tag, { textContent })));
    report.replaceChildren(...(last ? [line('th', ['', 'Last session', 'Previous session']),
      ...rows.map(([label, get]) => line('td', [t(label), get(last), before ? get(before) : '—']))]
      : [line('td', ['No saved sessions yet.'])]));
    const alerts = await invoke('get_alerts');
    list.replaceChildren(...(alerts.length ? alerts.map(a => el('li', {},
      el('span', { textContent: t(a.source) }),
      el('span', { className: 'ltr', textContent: `${Math.round(a.value)} / ${Math.round(a.limit)} · ${new Date(a.ts_ms).toLocaleTimeString()}` })))
      : [el('li', { textContent: t('No alerts yet.') })]));
    const data = await invoke('get_session');
    const head = el('tr', {}, ...['', 'Min', 'Max', 'Average', 'Unit'].map(textContent => el('th', { textContent })));
    metrics.replaceChildren(head, ...data.metrics.map(m => el('tr', {},
      ...[t(m.name), num(m.min), num(m.max), num(m.avg), m.unit].map(textContent => el('td', { textContent })))));
    state.textContent = t(data.running ? 'Session running' : 'Session stopped');
    cells.forEach(([cell, get]) => { cell.textContent = get(data); });
    await extras(data);
  };

  root.replaceChildren(el('h2', { textContent: 'Performance' }),
    el('p', { className: 'warning', textContent: 'FPS values need administrator rights.' }),
    group('Session', 'session_open',
      field('Detect games automatically', s.session, 'auto_detect', 'bool', save),
      field('Show the overlay with the game', s.session, 'auto_show', 'bool', save),
      field('Rolling window (seconds)', s.session, 'window_s', 'number', save, { min: 10, max: 600 }),
      field('Keep 1% and 0.1% lows', s.session, 'keep_lows', 'bool', save),
      field('Sessions to keep', s.session, 'retain_sessions', 'number', save, { min: 1, max: 200 }),
      state, button('Start session', 'session_start'), button('Stop session', 'session_stop'),
      table([
        ['Play time', '', d => clock(d.elapsed_s)],
        ['Average FPS', 'fps', d => num(d.avg_fps)],
        ['Minimum FPS', 'fps', d => num(d.min_fps)],
        ['Maximum FPS', 'fps', d => num(d.max_fps)],
        ['1% low', 'fps', d => num(d.low_1_fps)],
        ['0.1% low', 'fps', d => num(d.low_01_fps)]
      ]),
      el('table', {}, metrics)),
    group('Frame timing', 'frames_open', table([
      ['Average frame time', 'ms', d => num(d.frame_avg_ms)],
      ['Worst frame time', 'ms', d => num(d.frame_worst_ms)],
      ['Jitter', 'ms', d => num(d.jitter_ms)],
      ['Stutters', '', d => d.avg_fps == null ? '—' : String(d.stutters)]
    ])),
    group('Metrics', 'metrics_open',
      el('h3', { textContent: 'Network speed test' }), speedButton, speed,
      el('h3', { textContent: 'Session energy' }), energy,
      el('h3', { textContent: 'FPS per minute' }), minutes,
      el('h3', { textContent: 'Top programs by memory' }), el('table', {}, ramList),
      el('h3', { textContent: 'Top programs by CPU' }), el('table', {}, cpuList),
      el('p', { textContent: 'Network use per program is not shown: Windows process counters do not separate network traffic.' }),
      fanBox,
      el('h3', { textContent: 'Throttling log' }), el('table', {}, throttleList),
      el('h3', { textContent: 'Crash log' }), el('table', {}, crashList)),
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
    group('Reports', 'reports_open', el('table', {}, report), el('p', { textContent: 'Play time this month' }), month, exportButton, cardButton, clearButton),
    group('Game profiles', 'profiles_open', addGame, games));

  await refresh();
  // Stops by itself once another page replaces this one.
  const tick = () => setTimeout(async () => {
    if (!root.isConnected) return;
    await refresh().catch(wk.error);
    tick();
  }, 1000);
  tick();
};
