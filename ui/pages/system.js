window.pages.system = async function render(root) {
  const { el, invoke } = wk;
  const { s, save } = await wk.settings();
  const group = (title, key, ...kids) => {
    const box = el('details', { className: 'panel', open: s.system_ui[key] }, el('summary', { textContent: title }), ...kids);
    box.ontoggle = () => {
      if (s.system_ui[key] === box.open) return;
      s.system_ui[key] = box.open;
      save();
    };
    return box;
  };
  const snap = await invoke('get_snapshot');
  const show = (v, unit) => v == null ? '—' : `${Math.round(v)} ${unit}`;
  const rows = [
    ...snap.disks.flatMap(d => [
      [`${d.mount} ${d.model}`, t('Temperature'), show(d.temp_c, '°C')],
      [`${d.mount} ${d.model}`, t('Wear'), show(d.wear_pct, '%')]
    ]),
    ...(snap.battery.present ? [[t('Battery'), t('health'), show(snap.battery.health_pct, '%')]] : [])
  ];
  const health = el('table', {}, el('tbody', {}, ...rows.map(row =>
    el('tr', {}, ...row.map(textContent => el('td', { textContent }))))));
  const report = el('button', { textContent: 'Export health report' });
  report.onclick = async () => {
    try {
      // Fresh readings, judged only against the limits set for alerts.
      const [now, sessions, alerts, { alerts: limits }] = await Promise.all(
        ['get_snapshot', 'get_history', 'get_alerts', 'get_settings'].map(c => invoke(c)));
      const worst = key => sessions.reduce((max, r) => r[key] == null ? max : Math.max(max ?? r[key], r[key]), null);
      const judge = (v, limit) => v == null ? '—' : t(v > limit ? 'Above the limit' : 'Within the limit');
      const temp = (name, v, limit) => [name, show(v, '°C'), judge(v, limit)];
      const gpu = [...now.gpus].sort((a, b) => b.vram_total_mb - a.vram_total_mb)[0];
      const lines = [
        temp(t('cpu temp'), now.cpu.temp.value, limits.cpu_temp_limit),
        temp(t('gpu temp'), gpu?.temp.value, limits.gpu_temp_limit),
        temp(t('Highest CPU temperature'), worst('cpu_temp_max'), limits.cpu_temp_limit),
        temp(t('Highest GPU temperature'), worst('gpu_temp_max'), limits.gpu_temp_limit),
        ...now.disks.flatMap(d => [
          temp(`${d.mount} ${d.model}`, d.temp_c, limits.disk_temp_limit),
          [`${d.mount} ${t('Wear')}`, show(d.wear_pct, '%'), '—'],
          [`${d.mount} ${t('free')}`, show(d.free_gb, 'GB'), '—']
        ]),
        ...(now.battery.present ? [[t('health'), show(now.battery.health_pct, '%'), '—']] : []),
        ...alerts.map(a => [t(a.source), `${Math.round(a.value)} / ${Math.round(a.limit)}`, new Date(a.ts_ms).toLocaleString()])
      ];
      const table = el('table', {}, ...lines.map(line => el('tr', {}, ...line.map(textContent => el('td', { textContent })))));
      const { lang, dir } = document.documentElement;
      const html = `<!doctype html><html lang="${lang}" dir="${dir}"><meta charset="utf-8"><title>weakia</title>`
        + '<style>body{font-family:Segoe UI,sans-serif;margin:24px}table{border-collapse:collapse}td{border:1px solid #999;padding:6px 10px}</style>'
        + `<h1>weakia</h1><p>${new Date().toLocaleString()}</p>${table.outerHTML}</html>`;
      await invoke('open_folder', { path: await invoke('export_report', { html, health: true }) });
    } catch (e) { wk.error(e); }
  };
  const button = (text, action) => {
    const b = el('button', { textContent: text });
    b.onclick = () => Promise.resolve(action(b)).catch(e => { note.textContent = i18n.tError(e); });
    return b;
  };
  const note = el('p', { className: 'warning' });
  // The first press names what will change; the second does it.
  const sure = (text, name, action) => {
    let armed = false;
    return button(text, b => {
      if (armed) return action();
      armed = true;
      b.textContent = `${t('Confirm')}: ${t(text)} ${name}`;
    });
  };
  const line = (...cells) => el('tr', {}, ...cells.map(c => el('td', {}, c)));

  const startup = el('table');
  const listStartup = async () => startup.replaceChildren(...(await invoke('startup_list')).map(x => {
    const set = async () => { await invoke('startup_set', { id: x.id, on: !x.on }); await listStartup(); };
    return line(x.name, x.command, x.on ? sure('Disable', x.name, set) : button('Enable', set));
  }));

  const processes = el('table');
  const listProcesses = async () => {
    const [list, { game }] = await Promise.all([invoke('process_list'), invoke('get_session')]);
    const rank = p => (p.name === game ? 1e9 : p.cpu * 1e5 + p.ram_mb);
    processes.replaceChildren(...list.sort((a, b) => rank(b) - rank(a)).slice(0, 25).map(p => {
      const row = line(p.name, `${p.cpu.toFixed(1)} %`, `${Math.round(p.ram_mb)} MB`,
        sure('End', p.name, async () => { await invoke('process_end', { pid: p.pid, name: p.name }); await listProcesses(); }));
      if (p.name === game) {
        row.className = 'found';
        row.append(el('td', {}, button('Raise priority', async () => {
          note.textContent = t(await invoke('process_boost', { pid: p.pid }) ? 'Priority raised.' : 'Windows refused. Task Manager was opened.');
        })));
      }
      return row;
    }));
  };

  const report2 = el('pre', { dir: 'ltr' });
  const diagnose = async () => {
    const check = async (name, run) => {
      try { return `${name}: ${await run()}`; } catch (e) { return `${name}: FAILED (${e})`; }
    };
    report2.textContent = (await Promise.all([
      check('Admin', async () => (await invoke('admin_status')).elevated ? 'yes' : 'no'),
      check('PawnIO / CPU temperature', async () => { const p = await invoke('cpu_temp_status'); return `${p.state}, installed ${p.installed}`; }),
      check('Sensors', async () => { const n = await invoke('get_snapshot'); return `CPU ${n.cpu.usage.value != null}, GPU ${n.gpus.length}, FPS ${n.fps.value != null}`; }),
      check('Disk space', async () => (await invoke('get_snapshot')).disks.map(d => `${d.mount} ${d.free_gb.toFixed(1)} GB${d.free_gb < 5 ? ' LOW' : ''}`).join(', ')),
      check('Settings', async () => (await invoke('get_settings')) && 'readable'),
      check('Encoders', async () => JSON.stringify(await invoke('encoder_list'))),
      check('Filters', async () => (await invoke('filters_available')) ? 'available' : 'unavailable'),
    ])).join('\n');
  };

  const verdict = el('p');
  const classify = async () => {
    verdict.textContent = t('Checking…');
    const [session, [lost, worst]] = await Promise.all([invoke('get_session'), invoke('ping_sample')]);
    const network = lost > 0 || worst > s.alerts.ping_limit;
    const device = session.stutters > 0;
    const avg = name => session.metrics.find(m => m.name === name)?.avg;
    const [cpu, gpu] = [avg('cpu usage'), avg('gpu usage')];
    const load = cpu == null && gpu == null ? '—' : t(gpu >= 70 || cpu >= 60 ? 'Heavy' : 'Light');
    verdict.textContent = `${t('Stutter source')}: ${t(network && device ? 'Network and device' : network ? 'Network' : device ? 'Device' : 'None detected')}`
      + ` (${t('stutters')} ${session.stutters}, ${t('lost pings')} ${lost}/10, ${Math.round(worst)} ms) · ${t('Game load')}: ${session.game || '—'} ${load}`;
  };

  const external = el('table');
  const readExternal = async () => {
    const list = await invoke('hwinfo_read');
    external.replaceChildren(...(list ? list.map(([label, v, unit]) => line(label, `${v.toFixed(1)} ${unit}`)) : [line('HWiNFO', '—')]));
  };

  // s.alerts is read for the ping limit.
  root.replaceChildren(el('h2', { textContent: 'System' }), note,
    group('Diagnostics', 'diagnostics_open', health, report,
      button('Run full diagnostic', diagnose), button('Copy', () => invoke('copy_to_clipboard', { text: report2.textContent })), report2,
      button('Check stutter and game load', classify), verdict,
      button('Flush DNS cache', async () => { await invoke('dns_flush'); note.textContent = t('DNS cache flushed.'); })),
    group('Startup', 'startup_open', button('Show startup entries', listStartup), startup),
    group('Processes', 'processes_open', button('Refresh list', listProcesses), processes),
    el('div', { className: 'panel' }, el('h3', { textContent: 'HWiNFO (external)' }),
      wk.field('Read HWiNFO sensors', s.system_ui, 'hwinfo', 'bool', save),
      button('Read now', readExternal), external));
};
