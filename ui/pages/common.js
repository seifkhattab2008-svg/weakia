(() => {
  window.pages = window.pages || {};
  const W = window.wk = {
    invoke: (cmd, args) => window.__TAURI__.core.invoke(cmd, args),
    el(tag, props = {}, ...kids) {
      const e = Object.assign(document.createElement(tag), props);
      e.append(...kids);
      return e;
    },
    error(msg) { alert(String(msg)); },
    async settings() {
      const s = await W.invoke('get_settings');
      // Names each section, for the last-changed stamps. Not serialised.
      for (const [name, part] of Object.entries(s)) Object.defineProperty(part, 'section', { value: name });
      return { s, save: () => W.invoke('set_settings', { settings: s }).catch(W.error) };
    },
    // type: 'bool' | 'text' | 'number' | 'range' | 'color' | array of options
    field(label, obj, key, type, save, attrs = {}) {
      let input;
      if (Array.isArray(type)) {
        input = W.el('select', {}, ...type.map(v => W.el('option', { value: v, textContent: v })));
        input.value = obj[key];
        input.onchange = () => { obj[key] = type.find(v => String(v) === input.value); save(); };
      } else if (type === 'bool') {
        input = W.el('input', { type: 'checkbox', checked: !!obj[key] });
        input.onchange = () => { obj[key] = input.checked; save(); };
      } else {
        input = W.el('input', { type, ...attrs });
        input.value = obj[key] ?? '';
        input.onchange = () => { obj[key] = type === 'number' || type === 'range' ? Number(input.value) : input.value; save(); };
      }
      const row = W.el('label', { className: 'row' }, W.el('span', { textContent: label }), input);
      if (obj.section) row.dataset.key = `${obj.section}.${key}`;
      return row;
    },
    // A drop-down whose values differ from their labels. options: [[value, label]]
    choose(label, obj, key, options, save) {
      const input = W.el('select', {}, ...options.map(([value, text]) => W.el('option', { value, textContent: text })));
      input.value = String(obj[key]);
      input.onchange = () => { obj[key] = options.find(o => String(o[0]) === input.value)[0]; save(); };
      const row = W.el('label', { className: 'row' }, W.el('span', { textContent: label }), input);
      if (obj.section) row.dataset.key = `${obj.section}.${key}`;
      return row;
    },
    // A collapsible group of settings.
    section(title, ...kids) {
      return W.el('details', { className: 'group', open: true }, W.el('summary', { textContent: title }), ...kids);
    },
    monitorOptions(monitors, chosen) {
      const list = monitors.map(m => [m.index,
        `${m.index + 1}: ${m.width}×${m.height}${m.primary ? ' (' + t('primary') + ')' : ''}`]);
      if (!monitors.some(m => m.index === chosen)) list.push([chosen, `${chosen + 1}: ${t('not connected')}`]);
      return list;
    },
    // Whole monitor, one window or a region. cfg holds target, monitor, window_* and region_*.
    sourcePicker(cfg, sources, save) {
      const picker = W.el('div');
      const draw = () => {
        const rows = [W.choose('Source', cfg, 'target',
          [['monitor', 'Whole monitor'], ['window', 'One window'], ['region', 'Part of a monitor']],
          () => { save(); draw(); })];
        if (cfg.target === 'window') {
          const key = w => JSON.stringify([w.exe, w.title]);
          const current = JSON.stringify([cfg.window_exe, cfg.window_title]);
          const select = W.el('select', {}, W.el('option', { value: '', textContent: 'Choose a window' }),
            ...sources.windows.map(w => W.el('option', { value: key(w), textContent: `${w.exe} — ${w.title}` })));
          if (cfg.window_exe && !sources.windows.some(w => key(w) === current)) {
            select.append(W.el('option', { value: current, textContent: `${cfg.window_exe} — ${cfg.window_title}` }));
          }
          select.value = cfg.window_exe ? current : '';
          select.onchange = () => {
            [cfg.window_exe, cfg.window_title] = select.value ? JSON.parse(select.value) : ['', ''];
            save();
          };
          rows.push(W.el('label', { className: 'row' }, W.el('span', { textContent: 'Window' }), select));
        } else {
          rows.push(W.choose('Capture monitor', cfg, 'monitor', W.monitorOptions(sources.monitors, cfg.monitor), save));
        }
        if (cfg.target === 'region') {
          for (const [label, name] of [['Region left', 'region_x'], ['Region top', 'region_y'],
            ['Region width', 'region_width'], ['Region height', 'region_height']]) {
            rows.push(W.field(label, cfg, name, 'number', save, { min: 0, step: 1 }));
          }
        }
        const refresh = W.el('button', { textContent: 'Refresh list' });
        refresh.onclick = async () => {
          try { sources = await W.invoke('capture_sources'); draw(); }
          catch (e) { W.error(e); }
        };
        picker.replaceChildren(...rows, refresh);
      };
      draw();
      return picker;
    },
    gamepadOptions: () => [['off', 'Off'], ['back+start', 'Back + Start'], ['back+a', 'Back + A'], ['back+b', 'Back + B'],
      ['back+x', 'Back + X'], ['back+y', 'Back + Y'], ['lb+rb+start', 'LB + RB + Start'], ['l3+r3', 'L3 + R3']],
    // A key combination box with a Clear button, for one entry of general.hotkeys.
    hotkey(label, keys, key) {
      const warn = W.el('p', { className: 'warning' });
      const input = W.el('input', { readOnly: true, value: keys[key] || '', placeholder: 'Press keys' });
      const set = async combo => {
        try {
          await W.invoke('hotkeys_set', { hotkeys: { ...keys, [key]: combo } });
          keys[key] = input.value = combo;
          warn.textContent = '';
        } catch (e) { warn.textContent = i18n.tError(e); }
      };
      input.onkeydown = e => {
        if (e.key === 'Tab') return;
        e.preventDefault();
        if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return;
        const combo = W.combo(e);
        if (!combo) { input.blur(); return; }
        if (Object.entries(keys).some(([k, v]) => k !== key && v === combo)) {
          warn.textContent = t('{combo} is already assigned.', { combo });
          return;
        }
        set(combo);
      };
      const clear = W.el('button', { textContent: 'Clear' });
      clear.onclick = e => { e.preventDefault(); set(''); };
      return W.el('div', {}, W.el('label', { className: 'row' }, W.el('span', { textContent: label }), input, clear), warn);
    },
    // The combination of a key press in the form hotkeys.rs reads, or null.
    combo(e) {
      const supported = /^(Key[A-Z]|Digit[0-9]|Numpad[0-9]|F([1-9]|1[0-9]|2[0-4])|Space|PageUp|PageDown|End|Home|PrintScreen|Insert|Delete)$/;
      if (e.key === 'Escape' || !supported.test(e.code)) return null;
      return [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super', e.code]
        .filter(Boolean).join('+');
    },
    async preview(img, styleId) {
      try { img.src = 'data:image/png;base64,' + await W.invoke('preview_style', { styleId }); }
      catch (e) { img.alt = i18n.tError(e); }
    }
  };
})();