window.pages.library = async root => {
  const { el, invoke } = wk;
  const list = el('div', { className: 'gallery' });
  const note = el('p');

  const length = s => s == null ? '—'
    : [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60].map(n => String(n).padStart(2, '0')).join(':');

  const action = (text, run) => {
    const b = el('button', { textContent: text });
    b.onclick = async () => {
      try { await run(b); }
      catch (e) { wk.error(e); }
    };
    return b;
  };

  const card = clip => {
    const image = el('img', { alt: '' });
    const name = el('p', { className: 'ltr', textContent: clip.name });
    const date = new Date(clip.modified_ms).toLocaleString(document.documentElement.lang);
    const info = el('p', { textContent: `${length(clip.duration_s)} · ${(clip.bytes / 1048576).toFixed(1)} MB · ${date}` });
    const edit = el('div', { hidden: true });
    const input = el('input', { type: 'text', value: clip.name.replace(/\.(mp4|mkv)$/i, '') });
    const cut = el('div', { hidden: true });
    const from = el('input', { type: 'number', min: 0, step: 0.5, value: 0 });
    const to = el('input', { type: 'number', min: 0, step: 0.5, value: clip.duration_s ?? 10 });
    cut.append(el('label', { className: 'row' }, el('span', { textContent: 'Start (seconds)' }), from),
      el('label', { className: 'row' }, el('span', { textContent: 'End (seconds)' }), to),
      action('Save trimmed copy', async b => {
        b.disabled = true;
        try {
          await invoke('library_trim', { name: clip.name, startS: Number(from.value), endS: Number(to.value) });
          await load();
        } finally { b.disabled = false; }
      }),
      el('p', { textContent: 'The cut starts on a keyframe, so it may begin slightly earlier.' }));
    edit.append(input, action('Save', async () => {
      await invoke('library_rename', { name: clip.name, newName: input.value });
      await load();
    }));
    let armed;
    const node = el('div', { className: 'card' }, image, name, info,
      action('Play', () => invoke('library_play', { name: clip.name })),
      action('Rename', () => { edit.hidden = !edit.hidden; }),
      action('Trim', () => { cut.hidden = !cut.hidden; }),
      action('Delete', async b => {
        // The first press only arms the button.
        if (!armed) {
          b.textContent = t('Press again to delete');
          armed = setTimeout(() => { armed = null; b.textContent = t('Delete'); }, 3000);
          return;
        }
        clearTimeout(armed);
        await invoke('library_delete', { name: clip.name });
        await load();
      }),
      edit, cut);
    return { node, image, name: clip.name };
  };

  let generation = 0;
  const load = async () => {
    const mine = ++generation;
    const clips = await invoke('library_list');
    const cards = clips.map(card);
    list.replaceChildren(...cards.map(c => c.node));
    note.textContent = clips.length ? '' : t('No recordings yet.');
    // One at a time, so a large folder does not start many decoders at once.
    (async () => {
      for (const c of cards) {
        if (mine !== generation || !root.isConnected) return;
        try {
          const data = await invoke('library_thumbnail', { name: c.name });
          if (data) c.image.src = 'data:image/png;base64,' + data;
        } catch { /* The card stays without a picture. */ }
      }
    })();
  };

  root.replaceChildren(el('h2', { textContent: 'Library' }),
    action('Refresh list', load), action('Open folder', () => invoke('open_recordings_folder')), note, list);
  await load();
};
