window.pages.recording = async root => {
  const { el, invoke, field } = wk;
  const { s, save } = await wk.settings();
  const r = s.recording;
  const status = el('p', { className: 'status' });
  const encoder = value => {
    const found = value.match(/^(\S+) on (.*)$/);
    return found ? t('{codec} on {gpu}', { codec: found[1], gpu: t(found[2]) }) : value;
  };
  const show = st => {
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

  root.replaceChildren(el('h2', { textContent: 'Recording' }),
    field('Resolution', r, 'resolution', ['source', '1280x720', '1920x1080', '2560x1440', '3840x2160', 'custom'], save),
    field('Custom width', r, 'custom_width', 'number', save, { min: 320, step: 2 }),
    field('Custom height', r, 'custom_height', 'number', save, { min: 240, step: 2 }),
    field('FPS', r, 'fps', [30, 60, 120], save),
    field('Bitrate (Mbps)', r, 'bitrate_mbps', 'number', save, { min: 1, max: 200 }),
    field('Codec', r, 'codec', ['h264', 'hevc'], save),
    field('Folder', r, 'folder', 'text', save),
    field('Filename', r, 'filename', 'text', save),
    field('Hide overlay', r, 'hide_overlay', 'bool', save),
    field('Record on iGPU', r, 'use_igpu', 'bool', async () => { await save(); check(); }),
    box, status,
    button('Start', 'recording_start'), button('Stop', 'recording_stop'));

  window.wkUnlisten?.();
  window.wkUnlisten = await window.__TAURI__.event.listen('weakia://recording', e => show(e.payload));
  show(await invoke('recording_status'));
  check();
};