// Recent screenshots with their actions, the quick editor and the before/after view.
wk.shotGallery = () => {
  const { el, invoke, section } = wk;
  const list = el('div', { className: 'gallery' });
  const note = el('p');
  const result = el('textarea', { rows: 6, hidden: true, readOnly: true });
  result.style.width = '100%';
  const editor = el('div', {}, el('p', { textContent: 'Choose Edit on a screenshot.' }));
  const compare = el('div', {}, el('p', { textContent: 'Choose Before and After on two screenshots.' }));
  const pair = [null, null];

  const action = (text, run) => {
    const b = el('button', { textContent: text });
    b.onclick = async () => {
      b.disabled = true;
      try { await run(b); }
      catch (e) { wk.error(e); }
      b.disabled = false;
    };
    return b;
  };
  const copy = async text => {
    await invoke('copy_to_clipboard', { text });
    result.value = text;
    result.hidden = false;
    wk.error('Copied');
  };
  const picture = async name => {
    const img = new Image();
    img.src = await invoke('shot_data', { name });
    await img.decode();
    return img;
  };

  const drawCompare = () => {
    if (!pair[0] || !pair[1]) return;
    const [before, after] = pair.map(src => el('img', { src, alt: '' }));
    const stack = el('div', { dir: 'ltr' }, before, after);
    stack.style.cssText = 'position:relative;max-width:900px';
    before.style.cssText = 'display:block;width:100%';
    after.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;object-fit:contain;clip-path:inset(0 0 0 50%)';
    const slider = el('input', { type: 'range', min: 0, max: 100, value: 50, dir: 'ltr' });
    slider.style.width = '100%';
    slider.oninput = () => { after.style.clipPath = `inset(0 0 0 ${slider.value}%)`; };
    compare.replaceChildren(stack, slider);
  };

  const openEditor = async name => {
    const img = await picture(name);
    const canvas = el('canvas', { width: img.naturalWidth, height: img.naturalHeight });
    canvas.style.cssText = 'max-width:100%;cursor:crosshair;touch-action:none';
    const ctx = canvas.getContext('2d');
    const shapes = [];
    let tool = 'arrow';
    let drag = null;
    const size = Math.max(3, Math.round(img.naturalWidth / 400));
    const text = el('input', { type: 'text', placeholder: 'Type the text, then click on the picture' });

    const shape = (c, s) => {
      c.strokeStyle = c.fillStyle = '#ff3b30';
      c.lineWidth = size;
      c.lineCap = 'round';
      if (s.tool === 'rect') c.strokeRect(s.x, s.y, s.x2 - s.x, s.y2 - s.y);
      if (s.tool === 'arrow') {
        const angle = Math.atan2(s.y2 - s.y, s.x2 - s.x);
        c.beginPath();
        c.moveTo(s.x, s.y);
        c.lineTo(s.x2, s.y2);
        for (const side of [-0.5, 0.5]) {
          c.moveTo(s.x2, s.y2);
          c.lineTo(s.x2 - size * 5 * Math.cos(angle + side), s.y2 - size * 5 * Math.sin(angle + side));
        }
        c.stroke();
      }
      if (s.tool === 'text') {
        c.font = `700 ${size * 8}px "Segoe UI", sans-serif`;
        c.textBaseline = 'top';
        c.direction = /[\u0591-\u08FF]/.test(s.text) ? 'rtl' : 'ltr';
        c.textAlign = 'left';
        c.fillText(s.text, s.x, s.y);
      }
    };
    const box = s => [Math.round(Math.min(s.x, s.x2)), Math.round(Math.min(s.y, s.y2)),
      Math.round(Math.abs(s.x2 - s.x)), Math.round(Math.abs(s.y2 - s.y))];
    const draw = () => {
      ctx.drawImage(img, 0, 0);
      for (const s of [...shapes, ...(drag ? [drag] : [])]) {
        if (s.tool !== 'crop') shape(ctx, s);
      }
      const crop = drag?.tool === 'crop' ? drag : shapes.findLast(s => s.tool === 'crop');
      if (crop) {
        ctx.setLineDash([size * 3, size * 2]);
        ctx.strokeStyle = '#fff';
        ctx.lineWidth = size;
        ctx.strokeRect(...box(crop));
        ctx.setLineDash([]);
      }
    };
    const point = e => {
      const r = canvas.getBoundingClientRect();
      const clamp = (v, max) => Math.max(0, Math.min(max, v));
      return [clamp((e.clientX - r.left) * canvas.width / r.width, canvas.width),
        clamp((e.clientY - r.top) * canvas.height / r.height, canvas.height)];
    };
    canvas.onpointerdown = e => {
      const [x, y] = point(e);
      if (tool === 'text') {
        if (text.value) { shapes.push({ tool, x, y, text: text.value }); draw(); }
        return;
      }
      canvas.setPointerCapture(e.pointerId);
      drag = { tool, x, y, x2: x, y2: y };
    };
    canvas.onpointermove = e => {
      if (!drag) return;
      [drag.x2, drag.y2] = point(e);
      draw();
    };
    canvas.onpointerup = () => {
      if (drag && Math.abs(drag.x2 - drag.x) + Math.abs(drag.y2 - drag.y) > 4) shapes.push(drag);
      drag = null;
      draw();
    };

    const tools = [['crop', 'Crop'], ['arrow', 'Arrow'], ['rect', 'Rectangle'], ['text', 'Text']].map(([id, label]) => {
      const b = el('button', { textContent: label });
      b.onclick = () => { tool = id; tools.forEach(other => { other.disabled = other === b; }); };
      return b;
    });
    tools[1].disabled = true;

    const saveCopy = action('Save copy', async () => {
      // The crop frame is only a guide, so the output is drawn afresh.
      const full = el('canvas', { width: canvas.width, height: canvas.height });
      const c = full.getContext('2d');
      c.drawImage(img, 0, 0);
      shapes.filter(s => s.tool !== 'crop').forEach(s => shape(c, s));
      const crop = shapes.findLast(s => s.tool === 'crop');
      const [x, y, w, h] = crop ? box(crop) : [0, 0, full.width, full.height];
      const out = el('canvas', { width: Math.max(1, w), height: Math.max(1, h) });
      out.getContext('2d').drawImage(full, x, y, w, h, 0, 0, w, h);
      await invoke('shot_save_copy', { name, data: out.toDataURL('image/png').split(',')[1] });
      await load();
    });

    editor.replaceChildren(el('p', { className: 'ltr', textContent: name }), ...tools,
      action('Undo', () => { shapes.pop(); draw(); }), saveCopy, text, el('div', { dir: 'ltr' }, canvas));
    draw();
    editorGroup.open = true;
    editorGroup.scrollIntoView();
  };

  const card = shot => {
    const image = el('img', { alt: '' });
    let armed = false;
    const upload = action('Upload', async b => {
      // The first press only arms the button, because the upload cannot be undone.
      if (!armed) {
        armed = true;
        b.textContent = t('Press again: the link is public and permanent');
        setTimeout(() => { armed = false; b.textContent = t('Upload'); }, 5000);
        return;
      }
      armed = false;
      b.textContent = t('Upload');
      await copy(await invoke('shot_upload', { name: shot.name }));
    });
    const side = (label, index) => action(label, async () => {
      pair[index] = (await picture(shot.name)).src;
      drawCompare();
    });
    const node = el('div', { className: 'card' }, image, el('p', { className: 'ltr', textContent: shot.name }),
      action('Edit', () => openEditor(shot.name)),
      action('Copy text', async () => copy(await invoke('shot_text', { name: shot.name }))),
      action('Copy path', async () => copy(await invoke('shot_full_path', { name: shot.name }))),
      upload, side('Before', 0), side('After', 1));
    return { node, image, name: shot.name };
  };

  let generation = 0;
  const load = async () => {
    const mine = ++generation;
    const cards = (await invoke('shot_list')).map(card);
    list.replaceChildren(...cards.map(c => c.node));
    note.textContent = cards.length ? '' : t('No screenshots yet.');
    (async () => {
      for (const c of cards) {
        if (mine !== generation || !list.isConnected) return;
        try {
          const data = await invoke('shot_thumbnail', { name: c.name });
          if (data) c.image.src = 'data:image/png;base64,' + data;
        } catch { /* The card stays without a picture. */ }
      }
    })();
  };

  const editorGroup = section('Quick editor', editor);
  editorGroup.open = false;
  const compareGroup = section('Before and after', compare);
  const listGroup = section('Recent screenshots', note,
    el('p', { textContent: 'Upload sends the picture to catbox.moe. Anyone with the link can see it.' }), result, list);
  return { load, sections: [listGroup, editorGroup, compareGroup] };
};
