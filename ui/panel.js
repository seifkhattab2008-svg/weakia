// The in-game panel. Self-contained: it does not use the main window's helpers.
(async () => {
  const { invoke } = window.__TAURI__.core;
  const drawer = document.getElementById('drawer');
  const el = (tag, props = {}, ...children) => {
    const node = Object.assign(document.createElement(tag), props);
    node.append(...children);
    return node;
  };
  const close = () => invoke('ingame_close');
  addEventListener('keydown', e => { if (e.key === 'Escape') close(); });
  // A click on the dimmed game area closes the panel.
  document.body.addEventListener('click', e => { if (e.target === document.body) close(); });

  await i18n.ready;
  const s = await invoke('get_settings');
  const o = s.overlay;
  const message = el('p', { className: 'warning' });
  const fail = e => { message.textContent = i18n.tError(e); };
  const save = () => invoke('ingame_save', { settings: s }).catch(fail);
  const row = (label, control) => el('label', { className: 'row' }, el('span', { textContent: label }), control);
  const toggle = (label, obj, key) => {
    const box = el('input', { type: 'checkbox', checked: obj[key] });
    box.onchange = () => { obj[key] = box.checked; save(); };
    return row(label, box);
  };
  const select = (label, obj, key, choices) => {
    const list = el('select', {}, ...choices.map(([value, text]) => el('option', { value, textContent: text })));
    list.value = obj[key];
    list.onchange = () => { obj[key] = typeof obj[key] === 'number' ? Number(list.value) : list.value; save(); };
    return row(label, list);
  };
  const button = (text, action) => {
    const b = el('button', { textContent: text });
    b.onclick = () => action().catch(fail);
    return b;
  };

  const metrics = ['fps', 'frametime', 'cpu_usage', 'cpu_temp', 'cpu_power', 'cpu_clock', 'cpu_voltage',
    'gpu_usage', 'gpu_temp', 'gpu_power', 'gpu_clock', 'gpu_voltage', 'gpu_mem_clock', 'vram', 'ram', 'session_time', 'alert'];
  const checks = metrics.map(id => {
    const box = el('input', { type: 'checkbox', checked: o.metrics.includes(id) });
    box.onchange = () => {
      o.metrics = box.checked ? [...o.metrics, id] : o.metrics.filter(m => m !== id);
      save();
    };
    return row(id.replaceAll('_', ' '), box);
  });

  const styles = await invoke('get_styles');
  const opacity = el('input', { type: 'range', min: 0, max: 1, step: 0.05, value: o.plate_opacity });
  opacity.onchange = () => { o.plate_opacity = Number(opacity.value); save(); };

  const record = el('button');
  const refresh = async () => {
    const status = await invoke('recording_status');
    record.textContent = t(status.state === 'recording' ? 'Stop recording' : 'Start recording');
    if (status.error) message.textContent = i18n.tError(status.error);
  };
  record.onclick = async () => {
    try {
      const status = await invoke('recording_status');
      await invoke(status.state === 'recording' ? 'recording_stop' : 'recording_start');
      await refresh();
    } catch (e) { fail(e); }
  };

  const macros = (s.recording.macros || []).map((m, i) => ({ ...m, i })).filter(m => m.keys)
    .map(m => button(m.name || m.keys, () => invoke('macro_run', { index: m.i })));

  drawer.replaceChildren(
    el('header', {}, el('h2', { textContent: 'weakia' }), button('Close', close)),
    el('div', { className: 'actions' }, record, button('Take screenshot', () => invoke('ingame_screenshot')),
      button('Open folder', () => invoke('open_recordings_folder')),
      ...(s.recording.replay ? [button('Save replay', async () => {
        await invoke('replay_save');
        message.textContent = t('Replay saved.');
      })] : [])),
    message,
    ...(macros.length ? [el('h3', { textContent: 'Macro buttons' }),
      el('p', { className: 'warning', textContent: 'These send input to the game; anti-cheat may forbid it.' }),
      el('div', { className: 'actions' }, ...macros)] : []),
    el('h3', { textContent: 'Overlay' }),
    toggle('Overlay enabled', o, 'enabled'),
    select('Position', o, 'position', ['top-left', 'top', 'top-right', 'bottom-left', 'bottom', 'bottom-right',
      ...(['custom', 'percent'].includes(o.position) ? [o.position] : [])].map(p => [p, p === 'percent' ? 'custom' : p])),
    select('Layout', o, 'style', styles.map(x => [x.id, x.name])),
    select('Font size', o, 'font_size', [[12, 'Small'], [16, 'Standard'], [20, 'Large'], [26, 'Extra large']]),
    row('Background opacity', opacity),
    el('h3', { textContent: 'Items' }), ...checks,
    el('h3', { textContent: 'Recording' }),
    select('Quality', s.recording, 'quality', [['low', 'low'], ['medium', 'medium'], ['high', 'high']]),
    toggle('System audio', s.recording, 'system_audio'),
    toggle('Microphone', s.recording, 'mic'),
    button('Open full control panel', () => invoke('ingame_open_main')));
  await refresh();
  setInterval(() => refresh().catch(fail), 1000);
})();
