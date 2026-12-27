window.pages.overlay = async root => {
  const { el, invoke, field } = wk;
  const { s, save } = await wk.settings();
  const o = s.overlay;
  const [snap, styles] = await Promise.all([invoke('get_snapshot'), invoke('get_styles')]);

  const img = el('img', { alt: t('Preview') });
  const stage = el('div', { className: 'hud-preview', dir: 'ltr' }, img);
  const place = () => {
    img.style.left = `${o.pos_x}%`;
    img.style.top = `${o.pos_y}%`;
    img.style.transform = `translate(-${o.pos_x}%, -${o.pos_y}%)`;
    img.hidden = !o.enabled;
  };
  const preview = async () => {
    place();
    try { img.src = 'data:image/png;base64,' + await invoke('preview_style', { styleId: o.style }); }
    catch (e) { wk.error(e); }
  };
  let timer = 0;
  const applyOverlay = () => {
    clearTimeout(timer);
    timer = setTimeout(() => invoke('overlay_set_options', { options: o }).then(preview).catch(wk.error), 60);
  };

  // A "< value >" row. choices: [[value, label], ...]
  const stepper = (label, choices, get, set) => {
    const value = el('span', { className: 'value' });
    const show = () => {
      const found = choices.find(c => c[0] === get());
      value.textContent = t(found ? found[1] : String(get()));
    };
    const move = step => {
      const at = choices.findIndex(c => c[0] === get());
      set(choices[(Math.max(at, 0) + step + choices.length) % choices.length][0]);
      show();
      refreshSliders();
      applyOverlay();
    };
    const back = el('button', { textContent: '‹', type: 'button' });
    const next = el('button', { textContent: '›', type: 'button' });
    back.onclick = () => move(-1);
    next.onclick = () => move(1);
    show();
    const row = el('div', { className: 'row stepper' }, el('span', { textContent: label }), el('div', {}, back, value, next));
    row.refresh = show;
    return row;
  };

  const sliders = [];
  const refreshSliders = () => sliders.forEach(f => f());
  const slider = (label, get, set) => {
    const range = el('input', { type: 'range', min: 0, max: 100, step: 1 });
    const number = el('span', { className: 'number' });
    const show = () => { range.value = number.textContent = Math.round(get()); };
    range.oninput = () => {
      set(Number(range.value));
      number.textContent = range.value;
      place();
      applyOverlay();
    };
    sliders.push(show);
    show();
    return el('label', { className: 'slider' }, el('span', { textContent: label }), el('div', {}, range, number));
  };

  const presets = {
    'top-left': [0, 0, 'Upper left'], top: [50, 0, 'Upper middle'], 'top-right': [100, 0, 'Upper right'],
    'bottom-left': [0, 100, 'Lower left'], bottom: [50, 100, 'Lower middle'], 'bottom-right': [100, 100, 'Lower right']
  };
  const positions = [['off', 'Off'], ...Object.entries(presets).map(([k, v]) => [k, v[2]]),
    ['percent', 'custom'], ...(o.position === 'custom' ? [['custom', 'Dragged']] : [])];
  const overlayRow = stepper('Statistics overlay', positions,
    () => (o.enabled ? o.position : 'off'),
    v => {
      o.enabled = v !== 'off';
      if (v === 'off') return;
      o.position = v;
      if (presets[v]) [o.pos_x, o.pos_y] = presets[v];
    });
  const move = key => v => { o[key] = v; o.position = 'percent'; overlayRow.refresh(); };

  const corners = [['off', 'Off'], ...Object.entries(presets).map(([k, v]) => [k, v[2]])];
  const sizes = [[12, 'Small'], [16, 'Standard'], [20, 'Large'], [26, 'Extra large']];
  const colors = [['#FFFFFF', 'White'], ['#76B900', 'Green'], ['#FACC15', 'Yellow'], ['#22D3EE', 'Cyan'], ['#C084FC', 'Purple']];

  const gpu = field('GPU', o, 'gpu_index', snap.gpus.map(g => g.index), applyOverlay);
  gpu.querySelectorAll('option').forEach((opt, i) => opt.textContent = snap.gpus[i].name);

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

  const micRow = capture('Mute microphone', 'mic_mute');
  const clear = el('button', { textContent: 'Clear' });
  clear.onclick = async e => {
    e.preventDefault();
    try {
      await invoke('hotkeys_set', { hotkeys: { ...keys, mic_mute: '' } });
      keys.mic_mute = micRow.querySelector('input').value = '';
      warn.textContent = '';
    } catch (err) { warn.textContent = i18n.tError(err); }
  };
  micRow.append(clear);

  const sources = await invoke('capture_sources');
  const toggle = (label, key) => field(label, o, key, 'bool', applyOverlay);
  const note = text => el('p', { className: 'note', textContent: text });

  // [metric, label, amber, red]. The defaults mirror tone() in styles.rs.
  const floor = Math.max(s.alerts.fps_floor, 1);
  const limitRows = [
    ['fps', 'FPS', floor * 1.5, floor], ['frametime', 'Frame time (ms)', 1000 / (floor * 1.5), 1000 / floor],
    ['cpu_temp', 'CPU temperature', s.alerts.cpu_temp_limit - 10, s.alerts.cpu_temp_limit],
    ['gpu_temp', 'GPU temperature', s.alerts.gpu_temp_limit - 10, s.alerts.gpu_temp_limit],
    ['cpu_usage', 'CPU usage', 80, 95], ['gpu_usage', 'GPU usage', 80, 95],
    ['ram', 'RAM (%)', 80, 95], ['vram', 'VRAM (%)', 80, 95]
  ].map(([id, label, amber, red]) => {
    const inputs = [amber, red].map((fallback, n) => {
      const input = el('input', { type: 'number', min: 0, value: Math.round((o.limits[id]?.[n] ?? fallback) * 10) / 10 });
      input.onchange = () => {
        o.limits[id] = inputs.map(x => Number(x.value));
        applyOverlay();
      };
      return input;
    });
    return el('div', { className: 'row' }, el('span', { textContent: label }), el('div', {}, ...inputs));
  });

  const hint = el('div');
  const showHint = async () => {
    const found = await invoke('suggest_style');
    if (!found || !root.isConnected) return hint.replaceChildren();
    const name = styles.find(x => x.id === found.style)?.name || found.style;
    const use = el('button', { type: 'button', textContent: 'Use it' });
    const no = el('button', { type: 'button', textContent: 'Dismiss' });
    use.onclick = () => { o.style = found.style; layout.refresh(); hint.replaceChildren(); applyOverlay(); };
    no.onclick = () => { o.dismissed_hints.push(found.key); hint.replaceChildren(); applyOverlay(); };
    hint.replaceChildren(el('div', { className: 'group' },
      el('p', { textContent: t('Suggested style for {game}: {style}', { game: found.game, style: t(name) }) }), use, no));
  };
  const layout = stepper('Layout', styles.map(x => [x.id, x.name]), () => o.style, v => { o.style = v; });
  const hints = field('Suggest a style for the game', o, 'style_hints', 'bool',
    () => invoke('overlay_set_options', { options: o }).then(showHint).catch(wk.error));
  const panelMonitor = wk.choose('Panel monitor', o, 'panel_monitor',
    [[-1, 'Same as the game'], ...wk.monitorOptions(sources.monitors, o.panel_monitor).filter(([i]) => i >= 0)], applyOverlay);

  root.replaceChildren(el('div', { className: 'hud-page' },
    el('h2', { textContent: 'Heads up display' }),
    el('h3', { textContent: 'Statistics' }),
    overlayRow,
    slider('Horizontal position', () => o.pos_x, move('pos_x')),
    slider('Vertical position', () => o.pos_y, move('pos_y')),
    hint,
    layout,
    slider('Background opacity', () => o.plate_opacity * 100, v => { o.plate_opacity = v / 100; }),
    stepper('Font size', sizes, () => o.font_size, v => { o.font_size = v; }),
    stepper('Font color', colors, () => o.text_color, v => { o.text_color = v; }),
    field('Custom font color', o, 'text_color', 'color', applyOverlay),
    el('h3', { textContent: 'Status indicators' }),
    stepper('Record', corners, () => o.record_indicator, v => { o.record_indicator = v; }),
    stepper('Microphone', corners, () => o.mic_indicator, v => { o.mic_indicator = v; }),
    el('h3', { textContent: 'Preview' }),
    stage,
    el('h3', { textContent: 'More options' }),
    field('Accent color', o, 'accent', 'color', applyOverlay),
    field('Monitor', o, 'monitor', 'number', applyOverlay, { min: 0 }),
    field('Lock position', o, 'locked', 'bool', applyOverlay),
    field('Font', o, 'font_family', ['Segoe UI', 'Consolas', 'Arial', 'Bahnschrift'], applyOverlay),
    field('Weight', o, 'font_weight', [400, 700], applyOverlay),
    field('Crisp text', o, 'crisp', 'bool', applyOverlay),
    field('Scale', o, 'ui_scale', 'range', applyOverlay, { min: 0.5, max: 2.5, step: 0.1 }),
    field('Update interval (ms)', o, 'interval_ms', [250, 500, 1000, 2000], save),
    gpu,
    field('Show CPU name', o, 'show_cpu_name', 'bool', applyOverlay),
    wk.section('Value colours', toggle('Colour values by limits', 'color_values'),
      note('First box: amber. Second box: red.'), ...limitRows),
    wk.section('Metric icons', toggle('Show an icon before each value', 'metric_icons')),
    wk.section('Recording indicator', toggle('Hide the recording indicator', 'hide_record_indicator')),
    wk.section('Plate', toggle('Darker background (instead of blur)', 'dim_plate')),
    wk.section('Bar width', field('Maximum width (px, 0 = no limit)', o, 'max_width', 'number', applyOverlay, { min: 0, step: 10 })),
    wk.section('Style suggestion', hints),
    wk.section('Game exit', toggle('Hide the overlay when the game closes', 'hide_on_game_exit'),
      note('Needs a game session (automatic detection or started by hand).')),
    wk.section('In-game panel', panelMonitor),
    wk.section('Quick filters', toggle('Filter buttons in the bar', 'quick_filters'),
      note('The buttons appear only while the position is unlocked.')),
    el('h3', { textContent: 'Hotkeys' }),
    capture('Toggle overlay', 'overlay'),
    capture('Open panel', 'panel'),
    capture('Record', 'record'),
    capture('Screenshot', 'screenshot'),
    micRow,
    warn));
  preview();
  showHint().catch(wk.error);
};
