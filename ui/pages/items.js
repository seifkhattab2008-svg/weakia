window.pages.items = async root => {
  const { el, preview } = wk;
  const { s, save } = await wk.settings();
  const o = s.overlay;
  o.names ||= {};
  // [id, English name, note shown under it]
  const GROUPS = {
    'Usage and clocks': [['fps', 'fps'], ['cpu_usage', 'cpu usage'], ['cpu_clock', 'cpu clock'], ['cpu_voltage', 'cpu voltage'],
      ['gpu_usage', 'gpu usage'], ['gpu_clock', 'gpu clock'], ['gpu_voltage', 'gpu voltage'], ['gpu_mem_clock', 'gpu mem clock'],
      ['session_time', 'session time'], ['alert', 'alert']],
    'Power': [['cpu_power', 'cpu power'], ['gpu_power', 'gpu power'], ['power_total', 'Total power (CPU + GPU)', 'The processor package and the graphics card only, not the whole computer.'],
      ['session_wh', 'Session energy', 'Needs a running session.'], ['power_limit', 'CPU power limit', 'Intel only. Needs PawnIO and administrator.'],
      ['charger', 'Charger wattage', 'Windows does not report the adapter wattage, so this stays a dash.']],
    'Memory': [['ram', 'ram'], ['vram', 'vram'], ['top_ram', 'Top program by memory']],
    'Storage': [['disk_read', 'Disk read'], ['disk_write', 'Disk write'], ['drive_hours', 'Drive power-on hours', 'Read from the system drive. Usually needs administrator.']],
    'Network': [['speed_down', 'Download speed', 'Shows the last test. Run it on the Performance page.'], ['speed_up', 'Upload speed', 'Shows the last test. Run it on the Performance page.']],
    'Display': [['resolution', 'Resolution'], ['refresh', 'Refresh rate'], ['hdr', 'HDR']],
    'Frame timing': [['frametime', 'frametime'], ['low_1', '1% low', 'Needs a running session.'], ['low_01', '0.1% low', 'Needs a running session.'],
      ['fps_minute', 'FPS of the last minute', 'Needs a running session.'], ['bottleneck', 'Bottleneck', 'GPU when it is at 95% or more. CPU when the GPU is under 80% and the processor or one of its threads is at 90% or more.'],
      ['gpu_latency', 'GPU latency', 'Needs PresentMon, which weakia does not include, so this stays a dash.']],
    'Thermal': [['cpu_temp', 'cpu temp'], ['gpu_temp', 'gpu temp'], ['device_temp', 'Device temperature (summary)', 'The hottest of the CPU, the GPU and the drives.'],
      ['gpu_fan', 'GPU fan'], ['temp_fps', 'Temperature and FPS correlation', 'From -1 to 1. Needs a session and a temperature change of 3 degrees.'],
      ['throttle_cpu', 'CPU throttling', 'Intel only. Needs PawnIO and administrator.'], ['throttle_gpu', 'GPU throttling', 'NVIDIA only.']],
    'Process': [['top_cpu', 'Top program by CPU'], ['uptime', 'Uptime'], ['crashes', 'Logged crashes']]
  };
  const names = Object.fromEntries(Object.values(GROUPS).flat().map(([id, name]) => [id, name]));
  const order = o.metrics.filter(m => names[m]);
  const on = new Set(order);
  const img = el('img', { alt: t('Preview') });
  const list = el('ul', { className: 'metrics' });
  const boxes = {};
  const commit = async () => {
    o.metrics = order.filter(m => on.has(m));
    await save();
    preview(img, o.style);
  };
  const label = id => o.names[id] || t(names[id]);
  let from = null;
  const draw = () => list.replaceChildren(...order.map((m, i) => {
    const li = el('li', { draggable: true }, el('span', { textContent: '⠿ ' + label(m) }));
    li.ondragstart = e => { from = i; e.dataTransfer.setData('text/plain', m); };
    li.ondragover = e => e.preventDefault();
    li.ondrop = e => {
      e.preventDefault();
      if (from === null) return;
      order.splice(i, 0, ...order.splice(from, 1));
      from = null;
      draw();
      commit();
    };
    return li;
  }));
  const row = ([id, name, note]) => {
    const box = boxes[id] = el('input', { type: 'checkbox', checked: on.has(id) });
    box.onchange = () => {
      if (box.checked) { on.add(id); order.push(id); } else { on.delete(id); order.splice(order.indexOf(id), 1); }
      draw();
      commit();
    };
    const custom = el('input', { type: 'text', value: o.names[id] || '', maxLength: 24, placeholder: t('Custom name') });
    custom.onchange = () => {
      const value = custom.value.trim();
      if (value) o.names[id] = value; else delete o.names[id];
      draw();
      commit();
    };
    const line = el('div', { className: 'metric-row' }, el('label', {}, box, el('span', { textContent: name })), custom);
    return note ? el('div', {}, line, el('p', { className: 'note', textContent: note })) : line;
  };
  root.replaceChildren(el('h2', { textContent: 'Items' }),
    wk.field('Show units', o, 'show_units', 'bool', commit),
    wk.field('Show labels', o, 'show_labels', 'bool', commit),
    el('div', { className: 'split' },
      el('div', {}, el('h3', { textContent: 'Shown (drag to reorder)' }), list,
        ...Object.entries(GROUPS).map(([title, items]) => wk.section(title, ...items.map(row)))),
      img));
  draw();
  preview(img, o.style);
};
