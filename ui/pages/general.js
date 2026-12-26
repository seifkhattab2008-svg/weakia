window.pages.general = async function render(root) {
  const { el, invoke, field } = wk;
  const { s, save } = await wk.settings();
  const g = s.general;
  const [admin, version] = await Promise.all([invoke('admin_status'), window.__TAURI__.app.getVersion()]);
  const msg = el('p', { className: 'warning' });

  const language = field('Language', g, 'language', ['en', 'ar'], async () => {
    await save();
    i18n.setLang(g.language);
    render(root);
  });
  language.querySelector('option[value="en"]').textContent = 'English';
  language.querySelector('option[value="ar"]').textContent = 'العربية';

  const auto = { on: admin.autostart };
  const autostart = field('Start with Windows', auto, 'on', 'bool', async () => {
    const wanted = auto.on;
    await window.__TAURI__.event.emit('weakia://autostart', wanted);
    setTimeout(async () => {
      const now = (await invoke('admin_status')).autostart;
      autostart.querySelector('input').checked = g.start_with_windows = now;
      await save();
      msg.textContent = now === wanted ? '' : t('Could not change autostart.');
    }, 1500);
  });

  const refresh = async () => {
    const next = await invoke('get_settings');
    i18n.setLang(next.general.language);
    try {
      await invoke('hotkeys_set', { hotkeys: next.general.hotkeys });
      await invoke('filters_apply');
    } catch (e) { wk.error(e); }
    render(root);
  };
  const button = (text, action) => {
    const b = el('button', { textContent: text });
    b.onclick = () => action().catch(wk.error);
    return b;
  };

  const area = el('textarea', { rows: 10, dir: 'ltr', placeholder: 'Settings JSON' });
  area.style.width = '100%';

  root.replaceChildren(el('h2', { textContent: 'General' }),
    language, autostart,
    field('Start minimised', g, 'start_minimized', 'bool', save),
    field('Always run as administrator', g, 'always_admin', 'bool', save),
    field('Close to tray', g, 'close_to_tray', 'bool', save),
    ...(admin.elevated ? [] : [button('Restart as administrator', () => invoke('admin_relaunch'))]),
    el('p', {}, el('span', { textContent: 'Version' }), ' ' + version),
    button('Reset all', async () => { await invoke('reset_all'); await refresh(); }),
    button('Undo', async () => { await invoke('undo_page'); await refresh(); }),
    area,
    button('Export settings', async () => {
      area.value = JSON.stringify(await invoke('get_settings'), null, 2);
      await invoke('copy_to_clipboard', { text: area.value });
      msg.textContent = t('Copied');
    }),
    button('Import settings', async () => {
      let settings;
      try { settings = JSON.parse(area.value); }
      catch { throw 'Settings JSON is not valid.'; }
      await invoke('set_settings', { settings });
      await refresh();
    }),
    msg);
};