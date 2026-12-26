(() => {
  const AR = {
    'Device': 'الجهاز', 'Overlay': 'الطبقة العلوية', 'Items': 'العناصر', 'Styles': 'الأنماط',
    'Recording': 'التسجيل', 'Screenshots': 'لقطات الشاشة', 'Filters': 'المرشحات', 'General': 'عام', 'About': 'حول',
    'CPU': 'المعالج', 'GPU': 'معالج الرسوميات', 'RAM': 'الذاكرة', 'Storage': 'التخزين', 'Network': 'الشبكة',
    'Battery': 'البطارية', 'Now': 'الآن', 'Min': 'الأدنى', 'Max': 'الأقصى', 'Unit': 'الوحدة',
    'Line': 'خط', 'Afterburner': 'أفتربيرنر', 'Chips': 'بطاقات صغيرة', 'Bars': 'أشرطة', 'Compact': 'مدمج',
    'Card': 'بطاقة', 'Minimal': 'بسيط', 'Stack': 'مكدّس', 'Neon': 'نيون', 'Classic': 'كلاسيكي',
    'Use default metrics': 'استخدام المقاييس الافتراضية', 'CPU name': 'اسم المعالج',
    'Show units': 'إظهار الوحدات', 'Show labels': 'إظهار التسميات',
    'fps': 'إطارات في الثانية', 'frametime': 'زمن الإطار',
    'cpu usage': 'استخدام المعالج', 'cpu temp': 'حرارة المعالج', 'cpu power': 'طاقة المعالج', 'cpu clock': 'تردد المعالج',
    'gpu usage': 'استخدام الرسوميات', 'gpu temp': 'حرارة الرسوميات', 'gpu power': 'طاقة الرسوميات', 'gpu clock': 'تردد الرسوميات',
    'vram': 'ذاكرة الرسوميات', 'ram': 'الذاكرة',
    'Position': 'الموضع', 'Monitor': 'الشاشة', 'Lock position': 'تثبيت الموضع', 'Font': 'الخط',
    'Font size': 'حجم الخط', 'Weight': 'سُمك الخط', 'Crisp text': 'نص حاد', 'Scale': 'المقياس',
    'Update interval (ms)': 'فترة التحديث (مللي ثانية)', 'Show CPU name': 'إظهار اسم المعالج',
    'Hotkeys': 'اختصارات لوحة المفاتيح', 'Toggle overlay': 'إظهار أو إخفاء الطبقة', 'Open panel': 'فتح اللوحة',
    'Record': 'تسجيل', 'Screenshot': 'لقطة شاشة', 'Press keys': 'اضغط المفاتيح',
    'top-left': 'أعلى اليسار', 'top': 'أعلى', 'top-right': 'أعلى اليمين', 'bottom-left': 'أسفل اليسار',
    'bottom': 'أسفل', 'bottom-right': 'أسفل اليمين', 'custom': 'مخصص',
    'Resolution': 'الدقة', 'Custom width': 'عرض مخصص', 'Custom height': 'ارتفاع مخصص', 'FPS': 'إطارات في الثانية',
    'Bitrate (Mbps)': 'معدل البت (ميغابت/ث)', 'Quality': 'الجودة', 'Codec': 'الترميز', 'Container': 'صيغة الملف',
    'System audio': 'صوت النظام', 'Microphone': 'الميكروفون', 'Target': 'الهدف', 'Folder': 'المجلد',
    'Filename': 'اسم الملف', 'Hide overlay': 'إخفاء الطبقة', 'Record on iGPU': 'التسجيل بالمعالج الرسومي المدمج',
    'Start': 'بدء', 'Stop': 'إيقاف', 'Re-check': 'إعادة الفحص', 'source': 'دقة المصدر',
    'low': 'منخفضة', 'medium': 'متوسطة', 'high': 'عالية', 'monitor': 'شاشة', 'window': 'نافذة',
    'Format': 'الصيغة', 'Delay (seconds)': 'التأخير (ثوانٍ)', 'Take screenshot': 'التقاط الشاشة',
    'Open folder': 'فتح المجلد', 'No screenshot yet.': 'لا توجد لقطة بعد.', 'Saved:': 'تم الحفظ:',
    'Preset': 'إعداد جاهز', 'None': 'بلا', 'Vivid': 'حيوي', 'Night': 'ليلي', 'Warm': 'دافئ', 'Cool': 'بارد',
    'Custom': 'مخصص', 'Brightness': 'السطوع', 'Contrast': 'التباين', 'Saturation': 'التشبع', 'Hue': 'تدرج اللون',
    'Warmth': 'الدفء', 'Show original': 'عرض الأصل', 'Reset': 'إعادة ضبط',
    'Filters are not available on this system.': 'المرشحات غير متاحة على هذا النظام.',
    'Version': 'الإصدار', 'License: MIT': 'الرخصة: MIT', 'Diagnostics': 'التشخيص',
    'Copy diagnostics': 'نسخ بيانات التشخيص', 'Copied': 'تم النسخ',
    'Language': 'اللغة', 'Start with Windows': 'التشغيل مع ويندوز', 'Start minimised': 'البدء مصغّرًا',
    'Always run as administrator': 'التشغيل دائمًا كمسؤول', 'Close to tray': 'الإغلاق إلى شريط النظام',
    'Restart as administrator': 'إعادة التشغيل كمسؤول', 'Reset all': 'إعادة ضبط الكل', 'Undo': 'تراجع',
    'Export settings': 'تصدير الإعدادات', 'Import settings': 'استيراد الإعدادات', 'Settings JSON': 'ملف الإعدادات JSON',
    'Could not change autostart.': 'تعذّر تغيير التشغيل التلقائي.'
  };

  let lang = 'en';
  const originals = new WeakMap();
  const has = key => Object.hasOwn(AR, key);
  const t = key => (lang === 'ar' && has(key) ? AR[key] : key);

  const text = node => {
    const src = originals.get(node) ?? node.nodeValue;
    const key = src.trim().replace(/^⠿ /, '');
    if (!has(key)) return;
    originals.set(node, src);
    node.nodeValue = lang === 'ar' ? src.replace(key, AR[key]) : src;
  };
  const placeholder = e => {
    const key = e.dataset.placeholder || e.placeholder;
    if (!has(key)) return;
    e.dataset.placeholder = key;
    e.placeholder = t(key);
  };
  const translate = node => {
    if (node.nodeType === 3) return text(node);
    if (node.nodeType !== 1 || node.closest('pre, textarea, script')) {
      if (node.matches?.('textarea')) placeholder(node);
      return;
    }
    const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    for (let n; (n = walker.nextNode());) {
      if (!n.parentElement.closest('pre, textarea, script')) text(n);
    }
    if (node.matches('[placeholder]')) placeholder(node);
    node.querySelectorAll('[placeholder]').forEach(placeholder);
  };

  const setLang = next => {
    lang = next === 'ar' ? 'ar' : 'en';
    document.documentElement.lang = lang;
    document.documentElement.dir = lang === 'ar' ? 'rtl' : 'ltr';
    translate(document.body);
  };
  window.i18n = { t, setLang };
  Object.assign(window, { t, setLang });

  const start = () => {
    document.head.append(Object.assign(document.createElement('style'), {
      textContent: '[dir=rtl] td, [dir=rtl] input, [dir=rtl] .status, [dir=rtl] .ltr { unicode-bidi: plaintext; }'
    }));
    new MutationObserver(list => list.forEach(m => m.addedNodes.forEach(translate)))
      .observe(document.body, { childList: true, subtree: true });
    window.__TAURI__.core.invoke('get_settings').then(s => setLang(s.general.language));
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start);
  else start();
})();