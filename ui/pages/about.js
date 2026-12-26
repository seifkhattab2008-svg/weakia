window.pages.about = async root => {
  const { el, invoke } = wk;
  const [admin, magnification, snap, version] = await Promise.all([
    invoke('admin_status'), invoke('filters_available'), invoke('get_snapshot'),
    window.__TAURI__.app.getVersion()
  ]);
  const report = [
    `weakia ${version}`,
    `Elevated: ${admin.elevated ? 'yes' : 'no'}`,
    `Magnification: ${magnification ? 'yes' : 'no'}`,
    `FPS source: ${snap.fps.source || 'n/a'}`,
    ...snap.gpus.map(g => `GPU: ${g.name}, driver ${g.driver || 'n/a'}`)
  ].join('\n');

  const logo = el('div', { textContent: 'w' });
  logo.style.cssText = 'width:64px;height:64px;border-radius:16px;background:#a855f7;color:#fff;font:700 40px/60px Segoe UI;text-align:center';
  const copy = el('button', { textContent: 'Copy diagnostics' });
  copy.onclick = async () => {
    try { await invoke('copy_to_clipboard', { text: report }); copy.textContent = t('Copied'); }
    catch (e) { wk.error(e); }
  };

  root.replaceChildren(el('h2', { textContent: 'About' }), logo,
    el('p', {}, el('span', { textContent: 'Version' }), ' ' + version),
    el('p', { textContent: t('Designed, specified, assembled and built by Noor (Instinct). All source code written by Claude.') }),
    el('p', { textContent: 'License: MIT' }),
    el('h3', { textContent: 'Diagnostics' }),
    el('pre', { textContent: report, dir: 'ltr' }),
    copy);
};