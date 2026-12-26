window.pages.overlay = async root => {
  const { el, invoke, field } = wk;
  const { s, save } = await wk.settings();
  const o = s.overlay;
  const snap = await invoke('get_snapshot');
  const gpu = field('GPU', o, 'gpu_index', snap.gpus.map(g => g.index), save);
  gpu.querySelectorAll('option').forEach((opt, i) => opt.textContent = snap.gpus[i].name);

  const applyOverlay = () => invoke('overlay_set_options', { options: o }).catch(wk.error);
  const keys = s.general.hotkeys;
  const warn = el('p', { className: 'warning' });
  // Mirrors virtual_key() in hotkeys.rs.
  const supported = /^(Key[A-Z]|Digit[0-9]|Numpad[0-9]|F([1-9]|1[0-9]|2[0-4])|Space|PageUp|PageDown|End|Home|PrintScreen|Insert|Delete)$/;
  const capture = (label, key) => {
    const input = el('input', { readOnly: true, value: keys[key] || '', placeholder: 'Press keys' });
    input.onkeydown = async e => {

      if (e.key === 'Tab') return;
      e.preventDefault();
      if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return;
      // Escape and unsupported keys cancel; the existing binding stays.
      if (e.key === 'Escape' || !supported.test(e.code)) {
        warn.textContent = '';
        input.blur();
        return;
      }
      const combo = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super', e.code]
        .filter(Boolean).join('+');
      if (Object.entries(keys).some(([k, v]) => k !== key && v === combo)) {
        warn.textContent = t('{combo} is already assigned.', { combo });
        return;
      }
      try {

        await invoke('hotkeys_set', { hotkeys: { ...keys, [key]: combo } });
        keys[key] = input.value = combo;
        warn.textContent = '';
      } catch (err) { warn.textContent = i18n.tError(err); }
    };
    return el('label', { className: 'row' }, el('span', { textContent: label }), input);
  };

  root.replaceChildren(el('h2', { textContent: 'Overlay' }),
    field('Overlay enabled', o, 'enabled', 'bool', applyOverlay),
    field('Accent color', o, 'accent', 'color', applyOverlay),
    field('Plate opacity', o, 'plate_opacity', 'range', applyOverlay, { min: 0, max: 1, step: 0.05 }),
    field('Position', o, 'position', ['top-left', 'top', 'top-right', 'bottom-left', 'bottom', 'bottom-right', 'custom'], save),
    field('Monitor', o, 'monitor', 'number', save, { min: 0 }),
    field('Lock position', o, 'locked', 'bool', save),
    field('Font', o, 'font_family', ['Segoe UI', 'Consolas', 'Arial', 'Bahnschrift'], save),

    field('Font size', o, 'font_size', 'number', save, { min: 8, max: 48 }),
    field('Weight', o, 'font_weight', [400, 700], save),
    field('Crisp text', o, 'crisp', 'bool', save),
    field('Scale', o, 'ui_scale', 'range', save, { min: 0.5, max: 2.5, step: 0.1 }),
    field('Update interval (ms)', o, 'interval_ms', [250, 500, 1000, 2000], save),
    gpu,
    field('Show CPU name', o, 'show_cpu_name', 'bool', save),
    el('h3', { textContent: 'Hotkeys' }),
    capture('Toggle overlay', 'overlay'),
    capture('Open panel', 'panel'),
    capture('Record', 'record'),
    capture('Screenshot', 'screenshot'),
    warn);
};
