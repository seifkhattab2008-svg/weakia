window.pages.recording = async root => {
  const { el, invoke, field, choose, section } = wk;
  const { s, save } = await wk.settings();
  const r = s.recording;
  const status = el('p', { className: 'status' });
  const encoder = value => {
    const found = value.match(/^(\S+) on (.*)$/);
    return found ? t('{codec} on {gpu}', { codec: found[1], gpu: t(found[2]) }) : value;
  };
  const meters = el('div');
  const meter = (label, value) => el('label', { className: 'row' },
    el('span', { textContent: t(label) }), el('meter', { min: 0, max: 100, high: 90, value }));
  const show = st => {
    const live = st.state === 'recording';
    meters.replaceChildren(
      ...(live && st.system_level != null ? [meter('System audio', st.system_level)] : []),
      ...(live && st.mic_level != null ? [meter(st.mic_muted ? 'Microphone muted' : 'Microphone', st.mic_level)] : []));
    status.textContent = `${t(st.state)} · ${st.elapsed_s} ${t('s')} · ${(st.bytes / 1048576).toFixed(1)} MB · ` +
      `${t('dropped')} ${st.dropped}` +
      (st.encoder ? ` · ${t('encoder')}: ${encoder(st.encoder)}` : '') +
      (st.error ? ` · ${i18n.tError(st.error)}` : '');
  };
  const box = el('div', { className: 'warning-box', hidden: true });
  const reason = el('p');
  const recheck = el('button', { textContent: 'Re-check' });
  const check = async () => {
    box.hidden = true;
    if (!r.use_igpu) return;
    try { await invoke('recording_recheck'); }
    catch (e) { reason.textContent = i18n.tError(e); box.hidden = false; }
  };
  recheck.onclick = check;
  box.append(reason, recheck);

  const button = (text, cmd) => {
    const b = el('button', { textContent: text });
    b.onclick = async () => {
      try { await invoke(cmd); show(await invoke('recording_status')); }
      catch (e) { wk.error(e); }
    };
    return b;
  };

  const folder = field('Folder', r, 'folder', 'text', save);
  const browse = el('button', { textContent: 'Browse' });
  browse.onclick = async () => {
    try {
      const chosen = await invoke('pick_folder', { start: r.folder });
      if (!chosen) return;
      r.folder = folder.querySelector('input').value = chosen;
      await save();
    } catch (e) { wk.error(e); }
  };

  const sources = await invoke('capture_sources');
  const picker = wk.sourcePicker(r, sources, save);

  const keys = s.general.hotkeys;

  // Instant replay
  const replayStatus = el('p', { className: 'status' });
  const showReplay = st => {
    replayStatus.textContent = st.state === 'recording'
      ? `${t('Replay buffer running')} · ${(st.bytes / 1048576).toFixed(0)} MB` + (st.error ? ` · ${i18n.tError(st.error)}` : '')
      : t('Replay buffer off') + (st.error ? ` · ${i18n.tError(st.error)}` : '');
  };
  const replayToggle = el('input', { type: 'checkbox', checked: r.replay });
  replayToggle.onchange = async () => {
    try { await invoke('replay_set', { on: replayToggle.checked }); r.replay = replayToggle.checked; }
    catch (e) { wk.error(e); r.replay = replayToggle.checked = false; }
    showReplay(await invoke('replay_status'));
  };
  const saved = el('p', { className: 'ltr' });
  const saveReplay = el('button', { textContent: 'Save replay' });
  saveReplay.onclick = async () => {
    saveReplay.disabled = true;
    try { saved.textContent = await invoke('replay_save'); }
    catch (e) { wk.error(e); }
    saveReplay.disabled = false;
  };
  // A running buffer is restarted so that a changed length or cap takes effect.
  const saveAndRestart = async () => {
    await save();
    if (r.replay) await invoke('replay_set', { on: true }).catch(wk.error);
  };
  const restart = el('button', { textContent: 'Restart replay buffer' });
  restart.onclick = saveAndRestart;

  // Encoder
  const encoders = await invoke('encoder_list');
  const adapters = [[-1, 'Default'], ...encoders.gpus.map((name, i) => [i, name])];
  if (!adapters.some(a => a[0] === r.gpu_adapter)) adapters.push([r.gpu_adapter, t('not connected')]);

  // Macro buttons: four fixed slots.
  while (r.macros.length < 4) r.macros.push({ name: '', keys: '' });
  const macro = (m, i) => {
    const name = el('input', { type: 'text', value: m.name, placeholder: 'Name' });
    name.onchange = () => { m.name = name.value; save(); };
    const key = el('input', { readOnly: true, value: m.keys, placeholder: 'Press keys' });
    key.onkeydown = e => {
      if (e.key === 'Tab') return;
      e.preventDefault();
      if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return;
      const combo = wk.combo(e);
      if (combo) { m.keys = key.value = combo; save(); }
    };
    const mouse = el('select', {}, ...[['', 'Keyboard'], ['MouseLeft', 'Left click'], ['MouseRight', 'Right click'],
      ['MouseMiddle', 'Middle click']].map(([value, textContent]) => el('option', { value, textContent })));
    mouse.value = m.keys.startsWith('Mouse') ? m.keys : '';
    mouse.onchange = () => { m.keys = key.value = mouse.value; save(); };
    const clear = el('button', { textContent: 'Clear' });
    clear.onclick = () => { m.name = name.value = m.keys = key.value = mouse.value = ''; save(); };
    return el('div', { className: 'row' }, el('span', { textContent: String(i + 1) }), name, key, mouse, clear);
  };

  const minutes = n => [n * 60, t('{n} min', { n })];
  const size = mb => [mb, mb >= 1024 ? `${mb / 1024} GB` : `${mb} MB`];

  root.replaceChildren(el('h2', { textContent: 'Recording' }),
    status, meters, button('Start', 'recording_start'), button('Stop', 'recording_stop'),
    section('Capture source', picker),
    section('Video',
      field('Resolution', r, 'resolution', ['source', '1280x720', '1920x1080', '2560x1440', '3840x2160', 'custom'], save),
      field('Custom width', r, 'custom_width', 'number', save, { min: 320, step: 2 }),
      field('Custom height', r, 'custom_height', 'number', save, { min: 240, step: 2 }),
      field('FPS', r, 'fps', [30, 60, 120], save),
      field('Bitrate (Mbps)', r, 'bitrate_mbps', 'number', save, { min: 1, max: 200 }),
      field('Codec', r, 'codec', ['h264', 'hevc'], save),
      field('Quality', r, 'quality', ['low', 'medium', 'high'], save),
      field('Auto bitrate', r, 'auto_bitrate', 'bool', save),
      el('p', { textContent: 'Auto bitrate never goes above the bitrate set here; it lowers it while frames are being dropped.' }),
      field('Hide overlay', r, 'hide_overlay', 'bool', save),
      field('Hide cursor', r, 'hide_cursor', 'bool', save),
      field('Watermark', r, 'watermark', 'bool', save),
      field('Watermark text', r, 'watermark_text', 'text', save),
      field('Record on iGPU', r, 'use_igpu', 'bool', async () => { await save(); check(); }),
      box),
    section('Audio',
      field('System audio', r, 'system_audio', 'bool', save),
      field('Microphone', r, 'mic', 'bool', save),
      field('Separate microphone track', r, 'separate_mic', 'bool', save),
      el('p', { textContent: 'The microphone is saved as a .mic.m4a file next to the video. Not used for instant replay.' })),
    section('Instant replay',
      el('label', { className: 'row' }, el('span', { textContent: 'Keep a replay buffer' }), replayToggle),
      choose('Replay length', r, 'replay_seconds', [[15, t('{n} s', { n: 15 })], [30, t('{n} s', { n: 30 })],
        ...[1, 2, 5, 10].map(minutes)], saveAndRestart),
      choose('Replay disk limit', r, 'replay_max_mb', [256, 512, 1024, 2048, 4096].map(size), saveAndRestart),
      wk.hotkey('Save replay hotkey', keys, 'save_replay'),
      replayStatus, saveReplay, restart, saved,
      el('p', { textContent: 'The buffer is kept in temporary files and records continuously while it is on. A saved clip can be a few seconds longer than chosen.' })),
    section('Encoder',
      choose('Encode on', r, 'encoder', [['gpu', 'GPU'], ['cpu', 'CPU']], saveAndRestart),
      choose('Graphics card', r, 'gpu_adapter', adapters, saveAndRestart),
      el('p', {}, el('span', { textContent: 'CPU' }), ': ', el('span', { className: 'ltr', textContent: encoders.cpu })),
      el('p', { textContent: 'CPU encoding costs game performance and may not support HEVC.' })),
    section('Camera overlay',
      field('Camera', r, 'camera', 'bool', save),
      choose('Camera size', r, 'camera_size', [10, 15, 20, 25, 33].map(n => [n, `${n}%`]), save),
      choose('Camera position', r, 'camera_position', [['top-left', 'Upper left'], ['top-right', 'Upper right'],
        ['bottom-left', 'Lower left'], ['bottom-right', 'Lower right']], save),
      field('Round camera', r, 'camera_round', 'bool', save)),
    section('Controller',
      choose('Record with controller', r, 'gamepad', wk.gamepadOptions(), save)),
    section('Macro buttons',
      el('p', { className: 'warning-box', textContent: 'Macro buttons send keyboard or mouse input to the game in front. Some games and anti-cheat systems forbid this and may ban your account.' }),
      el('p', { textContent: 'The buttons appear in the in-game panel.' }),
      ...r.macros.slice(0, 4).map(macro)),
    section('Limits',
      choose('Stop after', r, 'stop_after_s',
        [[0, 'Off'], [30, t('{n} s', { n: 30 })], ...[1, 2, 5, 10, 15, 30, 60, 120].map(minutes)], save),
      choose('Max file size', r, 'max_size_mb', [[0, 'Off'], ...[100, 500, 1024, 2048, 4096, 8192, 16384].map(size)], save),
      choose('Keep free disk space', r, 'min_free_mb', [[0, 'Off'], ...[500, 1024, 2048, 5120, 10240].map(size)], save)),
    section('Files',
      el('div', { className: 'folder-row' }, folder, browse, button('Open folder', 'open_recordings_folder')),
      field('Filename', r, 'filename', 'text', save),
      el('p', { textContent: 'Filename tags: {game} {title} {date} {time} {counter} {ts}' }),
      choose('Container', r, 'container', [['mp4', 'MP4'], ['mkv', 'MKV']], save),
      el('p', { textContent: 'MKV is made from the MP4 after recording stops.' })));

  window.wkUnlisten?.();
  window.wkUnlisten = await window.__TAURI__.event.listen('weakia://recording', e => show(e.payload));
  show(await invoke('recording_status'));
  showReplay(await invoke('replay_status'));
  const poll = setInterval(async () => {
    if (!replayStatus.isConnected) { clearInterval(poll); return; }
    showReplay(await invoke('replay_status'));
  }, 2000);
  check();
};