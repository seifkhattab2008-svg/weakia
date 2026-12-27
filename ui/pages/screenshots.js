window.pages.screenshots = async root => {
  const { el, invoke, field, choose, section } = wk;
  const { s, save } = await wk.settings();
  const c = s.screenshots;
  let last = await invoke('screenshot_last');
  const sources = await invoke('capture_sources');
  const label = el('span');
  const path = el('span', { className: 'ltr' });
  const open = el('button', { textContent: 'Open folder' });
  const take = el('button', { textContent: 'Take screenshot' });
  const show = () => {
    label.textContent = t(last ? 'Saved:' : 'No screenshot yet.');
    path.textContent = last ? ' ' + last : '';
    open.disabled = !last && !c.folder;
  };
  take.onclick = async () => {
    take.disabled = true;
    try { last = await invoke('screenshot_take'); show(); }
    catch (e) { wk.error(e); }
    take.disabled = false;
  };
  open.onclick = () => {
    const dir = last ? last.replace(/[\\/][^\\/]*$/, '') : c.folder;
    invoke('open_folder', { path: dir }).catch(wk.error);
  };
  const folder = field('Folder', c, 'folder', 'text', async () => { await save(); show(); });
  const browse = el('button', { textContent: 'Browse' });
  browse.onclick = async () => {
    try {
      const chosen = await invoke('pick_folder', { start: c.folder });
      if (!chosen) return;
      c.folder = folder.querySelector('input').value = chosen;
      await save();
      show();
    } catch (e) { wk.error(e); }
  };
  const gallery = wk.shotGallery();
  const repeat = el('button', { textContent: 'Repeat last shot' });
  repeat.onclick = async () => {
    repeat.disabled = true;
    try { last = await invoke('screenshot_repeat'); show(); await gallery.load(); }
    catch (e) { wk.error(e); }
    repeat.disabled = false;
  };
  const metric = ([id, name]) => {
    const box = el('input', { type: 'checkbox', checked: c.metrics.includes(id) });
    box.onchange = () => {
      c.metrics = box.checked ? [...c.metrics, id] : c.metrics.filter(m => m !== id);
      save();
    };
    return el('label', { className: 'row' }, el('span', { textContent: name }), box);
  };

  root.replaceChildren(el('h2', { textContent: 'Screenshots' }),
    take, repeat, open, el('p', {}, label, path),
    section('Capture',
      wk.sourcePicker(c, sources, save),
      field('Include cursor', c, 'cursor', 'bool', save),
      field('Delay (seconds)', c, 'delay_s', 'number', save, { min: 0, max: 30 }),
      field('Show countdown', c, 'countdown', 'bool', save),
      choose('Capture with controller', c, 'gamepad', wk.gamepadOptions(), save)),
    section('Metrics on the picture',
      field('Burn in metrics', c, 'burn_metrics', 'bool', save),
      ...[['fps', 'FPS'], ['cpu_usage', 'CPU usage'], ['cpu_temp', 'CPU temperature'], ['gpu_usage', 'GPU usage'],
        ['gpu_temp', 'GPU temperature'], ['ram', 'RAM']].map(metric),
      el('p', { textContent: 'FPS is available only while the overlay is measuring it.' })),
    section('Files',
      el('div', { className: 'folder-row' }, folder, browse),
      choose('Format', c, 'format', [['png', 'PNG'], ['jpg', 'JPEG']], save),
      choose('JPEG quality', c, 'jpeg_quality', [60, 75, 90, 100].map(n => [n, `${n}%`]), save),
      field('Smart name', c, 'smart_name', 'bool', save),
      el('p', { textContent: 'Smart name uses the game or window title with the date and time.' }),
      field('Filename', c, 'filename', 'text', save),
      el('p', { textContent: 'Filename tags: {game} {title} {date} {time} {counter} {ts}' })),
    ...gallery.sections);
  take.addEventListener('click', () => setTimeout(() => gallery.load(), 500 + c.delay_s * 1000));
  show();
  await gallery.load();
};