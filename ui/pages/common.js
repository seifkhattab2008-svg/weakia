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
      return W.el('label', { className: 'row' }, W.el('span', { textContent: label }), input);
    },
    async preview(img, styleId) {
      try { img.src = 'data:image/png;base64,' + await W.invoke('preview_style', { styleId }); }
      catch (e) { img.alt = i18n.tError(e); }
    }
  };
})();