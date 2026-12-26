window.pages.screenshots = async root => {
  const { el, invoke, field } = wk;
  const { s, save } = await wk.settings();
  const c = s.screenshots;
  let last = await invoke('screenshot_last');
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
  root.replaceChildren(el('h2', { textContent: 'Screenshots' }),
    field('Format', c, 'format', ['png'], save),
    field('Folder', c, 'folder', 'text', async () => { await save(); show(); }),
    field('Filename', c, 'filename', 'text', save),
    field('Delay (seconds)', c, 'delay_s', 'number', save, { min: 0, max: 30 }),
    take, open, el('p', {}, label, path));
  show();
};