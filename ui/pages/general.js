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

  const apply = async () => { await save(); await wk.shell(); };
  const theme = wk.choose('Panel theme', g, 'panel_theme', [['dark', 'Always dark'], ['light', 'Always light'], ['system', 'Follow Windows'], ['contrast', 'High contrast'], ['accent', 'Accent']], apply);
  const kiosk = field('Kiosk mode', g, 'kiosk', 'bool', async () => {
    if (g.kiosk && !g.hotkeys.panel) {
      g.kiosk = kiosk.querySelector('input').checked = false;
      msg.textContent = t('Assign a panel hotkey first.');
      return;
    }
    await apply();
  });
  const panel = wk.section('Panel',
    field('Simple mode', g, 'simple_mode', 'bool', apply),
    field('Developer mode', g, 'developer_mode', 'bool', async () => { await save(); render(root); }),
    theme, field('Panel accent color', g, 'panel_accent', 'color', apply),
    field('Mini panel', g, 'mini_panel', 'bool', apply),
    field('Open the panel with the game', g, 'panel_with_game', 'bool', save),
    field('Controller navigation', g, 'panel_gamepad', 'bool', apply),
    kiosk,
    ...(g.developer_mode ? [el('pre', { dir: 'ltr', textContent: JSON.stringify(s, null, 2) })] : []));
  // A full reset asks a second time, in the page itself.
  let armed = false;
  const reset = button('Reset all', async () => {
    if (!armed) {
      armed = true;
      reset.textContent = t('Confirm reset');
      msg.textContent = t('Every setting and game profile returns to its default. Press again to confirm.');
      return;
    }
    await invoke('reset_all');
    await refresh();
  });

  const m = s.maintenance;
  const notifications = wk.section('Notifications', ...[['Notify when recording starts', 'notify_record_start'],
    ['Notify when recording stops', 'notify_record_stop'], ['Notify on alerts', 'notify_alert'],
    ['Notify when an export finishes', 'notify_export'], ['Notify over fullscreen games', 'notify_fullscreen']]
    .map(([label, key]) => field(label, m, key, 'bool', save)));
  const update = el('p');
  const check = button('Check for updates', async () => {
    update.textContent = t('Checking…');
    try {
      const newer = await invoke('update_check');
      if (!newer) { update.textContent = t('Up to date'); return; }
      update.replaceChildren(el('span', { textContent: t('Newer version:') + ' ' + newer[0] + ' ' }),
        button('Open release page', () => invoke('open_release', { url: newer[1] })));
    } catch (e) { update.textContent = i18n.tError(e); }
  });
  const logBox = el('div');
  const showLog = button('Show run log', async () => {
    const [path, text] = await invoke('run_log');
    const lines = text.trim().split('\n').slice(-300).map(line => line.replace(/^\d+/, n => new Date(n * 1000).toLocaleString()));
    logBox.replaceChildren(el('p', { dir: 'ltr', textContent: path }), el('pre', { dir: 'ltr', textContent: lines.join('\n') }));
  });
  const maintenance = wk.section('Maintenance',
    field('Show when a setting was changed', m, 'hover_changed', 'bool', apply),
    field('Safe mode after a failed start', m, 'safe_mode', 'bool', save),
    check, update,
    ...(g.developer_mode ? [showLog, logBox] : []),
    el('p', { textContent: 'Uninstalling asks before removing settings, logs, history, reports, cache and the startup entry. Recordings, screenshots and PawnIO are kept.' }));

  root.replaceChildren(el('h2', { textContent: 'General' }),
    language, autostart,
    field('Start minimised', g, 'start_minimized', 'bool', save),
    field('Always run as administrator', g, 'always_admin', 'bool', save),
    field('Close to tray', g, 'close_to_tray', 'bool', save),
    field('Desktop widget', g, 'widget', 'bool', save),
    panel, notifications, maintenance,
    ...(admin.elevated ? [] : [button('Restart as administrator', () => invoke('admin_relaunch'))]),
    el('p', {}, el('span', { textContent: 'Version' }), ' ' + version),
    reset,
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
  await wk.shell();
};