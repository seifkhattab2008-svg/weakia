// Panel experience: grouped tabs, search, hints, simple mode, theme, mini, kiosk, controller.
(() => {
  const { el, invoke } = wk;
  const root = document.documentElement;
  const side = document.getElementById('sidebar');
  const main = document.getElementById('content');
  const tab = page => side.querySelector(`[data-page="${page}"]`);
  let g = {};
  let mini = false;

  for (const [page, title] of [['device', 'Monitoring'], ['overlay', 'In-game overlay'], ['recording', 'Capture'],
    ['filters', 'Display'], ['performance', 'Performance and system'], ['general', 'Application']]) {
    tab(page).before(el('div', { className: 'nav-group', textContent: title }));
  }

  // Rows hidden in simple mode.
  const ADVANCED = ['Weight', 'Crisp text', 'Update interval (ms)', 'Maximum width (px, 0 = no limit)', 'Custom width',
    'Custom height', 'Bitrate (Mbps)', 'Codec', 'Record on iGPU', 'Region left', 'Region top', 'Region width',
    'Region height', 'Max file size', 'Keep free disk space', 'Auto bitrate', 'Separate microphone track',
    'Replay disk limit', 'Encode on', 'Graphics card', 'Container', 'Always run as administrator',
    'Rolling window (seconds)', 'Sessions to keep', 'Cooldown (seconds)'];
  const HINTS = {
    'Language': 'The language of the whole app.',
    'Start with Windows': 'Opens weakia when you sign in.',
    'Start minimised': 'Starts in the tray without showing the window.',
    'Always run as administrator': 'Needed for FPS and CPU temperature.',
    'Close to tray': 'The close button hides the window instead of quitting.',
    'Desktop widget': 'A small readout that stays behind other windows.',
    'Simple mode': 'Hides the advanced options.',
    'Developer mode': 'Shows the raw settings.',
    'Panel theme': 'Colours of this window.',
    'Panel accent color': 'Used by the accent theme.',
    'Mini panel': 'A small, narrow window.',
    'Open the panel with the game': 'Needs "Detect games automatically" on the Performance page.',
    'Controller navigation': 'D-pad moves, A selects, LB and RB change page.',
    'Kiosk mode': 'Locks this window on the Device page. The panel hotkey unlocks it.',
    'Update interval (ms)': 'How often the readings refresh.',
    'Lock position': 'Stops the overlay from being dragged.',
    'Bitrate (Mbps)': 'Higher looks better and makes bigger files.',
    'Codec': 'The video format of recordings.',
    'Keep a replay buffer': 'Keeps the last moments ready to save.',
  };

  const decorate = () => main.querySelectorAll('label.row > span:first-child').forEach(span => {
    const row = span.parentElement;
    const is = key => span.textContent === key || span.textContent === t(key);
    row.classList.toggle('advanced', ADVANCED.some(is));
    const key = Object.keys(HINTS).find(is);
    if (key && !row.dataset.hint) {
      row.dataset.hint = '1';
      row.after(el('small', { className: 'hint', textContent: HINTS[key] }));
    }
  });
  new MutationObserver(decorate).observe(main, { childList: true, subtree: true });

  const search = el('input', { type: 'search', id: 'setting-search', placeholder: 'Search settings' });
  const results = el('div', { id: 'search-results' });
  side.querySelector('[role=tablist]').before(search, results);
  const jump = async item => {
    search.value = '';
    results.replaceChildren();
    await window.weakiaShow(item.page, root.lang);
    const walker = document.createTreeWalker(main, NodeFilter.SHOW_TEXT);
    for (let n; (n = walker.nextNode());) {
      const text = n.nodeValue.trim();
      if (text !== item.label && text !== t(item.label)) continue;
      const target = n.parentElement.closest('.row, li, summary, button') || n.parentElement;
      for (let d = target.closest('details'); d; d = d.parentElement.closest('details')) d.open = true;
      target.classList.add('found');
      target.scrollIntoView({ block: 'center' });
      return;
    }
  };
  search.oninput = () => {
    const q = search.value.trim().toLowerCase();
    const hits = q ? Object.values(window.searchIndex).filter(i =>
      `${i.label} ${t(i.label)} ${i.group} ${t(i.group)} ${i.keywords}`.toLowerCase().includes(q)).slice(0, 8) : [];
    results.replaceChildren(...hits.map(i => {
      const b = el('button', {}, el('span', { textContent: i.label }), el('small', { textContent: i.group }));
      b.onclick = () => jump(i).catch(wk.error);
      return b;
    }));
  };

  wk.shell = async () => {
    g = (await invoke('get_settings')).general;
    const system = matchMedia('(prefers-color-scheme: light)');
    system.onchange = () => wk.shell().catch(wk.error);
    root.dataset.theme = g.panel_theme === 'system' ? (system.matches ? 'light' : 'dark') : g.panel_theme;
    if (g.panel_theme === 'accent') root.style.setProperty('--accent', g.panel_accent);
    else root.style.removeProperty('--accent');
    document.body.classList.toggle('simple', g.simple_mode);
    document.body.classList.toggle('mini', g.mini_panel);
    document.body.classList.toggle('kiosk', g.kiosk);
    if (g.mini_panel !== mini) {
      mini = g.mini_panel;
      await invoke('panel_shape', { mini });
    }
    if (g.kiosk && !tab('device').classList.contains('active')) tab('device').click();
  };

  // The last-changed stamp is read when the pointer enters a row, and CSS shows it only on hover.
  main.addEventListener('mouseover', async e => {
    const row = e.target.closest('.row[data-key]');
    if (!row || row.contains(e.relatedTarget)) return;
    const s = await invoke('get_settings');
    const at = s.maintenance.hover_changed && s.changed[row.dataset.key];
    if (at) row.dataset.changed = `${t('Changed')}: ${new Date(at).toLocaleString(root.lang)}`;
    else delete row.dataset.changed;
  });

  invoke('safe_notice').then(folder => {
    if (!folder) return;
    const box = el('div', { className: 'warning' },
      el('p', { textContent: 'Safe mode: the last start failed, so default settings are in use. Your old settings were backed up here:' }),
      el('p', { dir: 'ltr', textContent: folder }),
      el('button', { textContent: 'Close', onclick: () => box.remove() }));
    side.prepend(box);
  }).catch(wk.error);

  // Controller, through the web Gamepad API. Only while this window has focus.
  let held = [];
  setInterval(() => {
    const pad = g.panel_gamepad && document.hasFocus() && [...navigator.getGamepads()].find(Boolean);
    if (!pad) { held = []; return; }
    const down = pad.buttons.map(b => b.pressed);
    const hit = i => down[i] && !held[i];
    const items = [...document.querySelectorAll('button, input, select, summary')].filter(e => e.offsetParent && !e.disabled);
    const at = items.indexOf(document.activeElement);
    const move = step => items[(Math.max(at, 0) + step + items.length) % items.length]?.focus();
    const change = step => {
      const e = document.activeElement;
      if (e.tagName === 'SELECT') e.selectedIndex = (e.selectedIndex + step + e.length) % e.length;
      else if (e.type === 'range' || e.type === 'number') step > 0 ? e.stepUp() : e.stepDown();
      else return;
      e.dispatchEvent(new Event('change'));
    };
    if (hit(12)) move(-1);
    if (hit(13)) move(1);
    if (hit(14)) change(-1);
    if (hit(15)) change(1);
    if (hit(0)) document.activeElement.click();
    if (!g.kiosk && (hit(4) || hit(5))) {
      const tabs = [...side.querySelectorAll('[role=tab]')];
      const now = tabs.findIndex(b => b.classList.contains('active'));
      tabs[(now + (hit(5) ? 1 : tabs.length - 1)) % tabs.length].click();
    }
    held = down;
  }, 100);

  window.__TAURI__.event.listen('weakia://settings', () => wk.shell().catch(wk.error));
  i18n.ready.then(wk.shell).catch(wk.error);
})();
