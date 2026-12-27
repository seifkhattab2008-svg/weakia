window.pages.filters = async function render(root) {
  const { el, invoke, field } = wk;
  const { s, save } = await wk.settings();
  const f = s.filters;
  const base = { brightness: 0, contrast: 1, saturation: 1, gamma: 1, hue: 0, warmth: 0 };
  const presets = {
    None: {},
    Vivid: { contrast: 1.1, saturation: 1.35 },
    Night: { brightness: -0.08, contrast: 0.95, saturation: 0.9, warmth: 0.7 },
    Warm: { warmth: 0.4 },
    Cool: { warmth: -0.4 }
  };
  const current = Object.keys(presets).find(n =>
    Object.entries({ ...base, ...presets[n] }).every(([k, v]) => Math.abs(f[k] - v) < 0.001)) || 'Custom';

  const warn = el('p', { className: 'warning' });
  const apply = async () => {
    await save();
    try { await invoke('filters_apply'); warn.textContent = ''; }
    catch (e) { warn.textContent = i18n.tError(e); }
  };

  const colours = [[239, 68, 68], [34, 197, 94], [59, 130, 246], [245, 222, 179], [128, 128, 128]];
  const swatches = colours.map(() => {
    const d = el('div');
    d.style.cssText = 'width:48px;height:48px;border-radius:8px';
    return d;
  });
  const paint = () => swatches.forEach((d, i) => {
    const [r, g, b] = colours[i].map(v => 255 * (v / 255) ** (1 / f.gamma));
    d.style.background = `rgb(${r * (1 + 0.2 * f.warmth)}, ${g}, ${b * (1 - 0.2 * f.warmth)})`;
    d.style.filter = `brightness(${1 + f.brightness}) contrast(${f.contrast}) saturate(${f.saturation}) hue-rotate(${f.hue}deg)`;
  });
  const row = el('div', {}, ...swatches);
  row.style.cssText = 'display:flex;gap:8px;margin:12px 0';

  const slider = (label, key, min, max, step) => {
    const node = field(label, f, key, 'range', apply, { min, max, step });
    const input = node.querySelector('input');
    input.oninput = () => { f[key] = Number(input.value); paint(); };
    return node;
  };

  const pick = { preset: current };
  const preset = field('Preset', pick, 'preset', [...Object.keys(presets), 'Custom'], async () => {
    if (pick.preset === 'Custom') return;
    Object.assign(f, base, presets[pick.preset]);
    await apply();
    render(root);
  });

  const original = { on: false };
  const reset = el('button', { textContent: 'Reset' });
  reset.onclick = async () => {
    try { await invoke('reset_page', { page: 'filters' }); render(root); }
    catch (e) { wk.error(e); }
  };

  const button = (text, action) => {
    const b = el('button', { textContent: text });
    b.onclick = () => Promise.resolve(action(b)).catch(wk.error);
    return b;
  };
  const values = () => ['brightness', 'contrast', 'saturation', 'gamma', 'hue', 'warmth'].map(k => f[k]);
  const redraw = async () => { await apply(); render(root); };
  const { game } = await invoke('get_session');
  const flip = button('Switch A/B', async () => {
    const slot = f.on_b ? f.slot_a : f.slot_b;
    if (!slot) return;
    [f.brightness, f.contrast, f.saturation, f.gamma, f.hue, f.warmth] = slot;
    f.on_b = !f.on_b;
    await redraw();
  });
  const names = [...new Set([...f.hide_games, ...Object.keys(f.games)])];
  const games = wk.section('Games',
    el('p', { textContent: t('Needs "Detect games automatically" on the Performance page.') }),
    ...(game ? [el('p', { dir: 'ltr', textContent: game }),
      button('Hide the filter in this game', async () => { f.hide_games = [...new Set([...f.hide_games, game])]; await redraw(); }),
      button('Save these values for this game', async () => { f.games[game] = values(); await redraw(); })] : []),
    ...names.map(name => el('p', {}, el('span', { dir: 'ltr', textContent: `${name} ` }),
      el('span', { textContent: f.hide_games.includes(name) ? 'Hidden' : 'Own profile' }),
      button('Remove', async () => { f.hide_games = f.hide_games.filter(n => n !== name); delete f.games[name]; await redraw(); }))));

  const displays = await invoke('filters_displays');
  const target = { name: f.monitor };
  const confirm = el('div');
  const monitor = wk.choose('Filter monitor', target, 'name', [['', 'All monitors'], ...displays.map(d => [d, d])], () => {
    confirm.replaceChildren(button('Apply', async () => { f.monitor = target.name; await redraw(); }),
      el('span', { textContent: target.name || t('All monitors') }));
  });

  root.replaceChildren(el('h2', { textContent: 'Filters' }), preset,
    slider('Brightness', 'brightness', -0.5, 0.5, 0.01),
    slider('Contrast', 'contrast', 0.5, 1.5, 0.01),
    slider('Saturation', 'saturation', 0, 2, 0.05),
    slider('Gamma', 'gamma', 0.5, 2, 0.05),
    slider('Hue', 'hue', -180, 180, 1),
    slider('Warmth', 'warmth', -1, 1, 0.05),
    row,
    field('Show original', original, 'on', 'bool', () =>
      invoke('filters_original', { original: original.on }).catch(e => { warn.textContent = i18n.tError(e); })),
    reset, warn,
    wk.choose('Colour-blind mode', f, 'colorblind', [['off', 'Off'], ['deuteranopia', 'Deuteranopia'], ['protanopia', 'Protanopia'], ['tritanopia', 'Tritanopia']], apply),
    button('Save as A', async () => { f.slot_a = values(); f.on_b = false; await save(); }),
    button('Save as B', async () => { f.slot_b = values(); f.on_b = true; await save(); }), flip,
    monitor, confirm,
    el('p', { textContent: 'One monitor gets brightness, contrast, gamma and warmth only. Saturation, hue and colour-blind modes work on all monitors.' }),
    games);
  paint();
  if (!await invoke('filters_available')) warn.textContent = t('Filters are not available on this system.');
};