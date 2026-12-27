(() => {
  const AR = {
    'Alerts': 'التنبيهات',
    'No alerts yet.': 'لا توجد تنبيهات بعد.',
    'CPU temperature': 'حرارة المعالج',
    'GPU temperature': 'حرارة كرت الشاشة',
    'Disk temperature': 'حرارة القرص',
    'Low FPS': 'انخفاض الإطارات',
    'High ping': 'ارتفاع زمن الاستجابة',
    'CPU temperature alert': 'تنبيه حرارة المعالج',
    'CPU temperature limit (°C)': 'حد حرارة المعالج (°C)',
    'GPU temperature alert': 'تنبيه حرارة كرت الشاشة',
    'GPU temperature limit (°C)': 'حد حرارة كرت الشاشة (°C)',
    'Disk temperature alert': 'تنبيه حرارة القرص',
    'Disk temperature limit (°C)': 'حد حرارة القرص (°C)',
    'Low FPS alert': 'تنبيه انخفاض الإطارات',
    'FPS floor': 'الحد الأدنى للإطارات',
    'Seconds below floor': 'الثواني تحت الحد',
    'High ping alert (pings 1.1.1.1)': 'تنبيه زمن الاستجابة (يختبر 1.1.1.1)',
    'Ping limit (ms)': 'حد زمن الاستجابة (ms)',
    'Cooldown (seconds)': 'فترة التهدئة (بالثواني)',
    'Performance': 'الأداء',
    'Session': 'الجلسة',
    'Frame timing': 'توقيت الإطارات',
    'Reports': 'التقارير',
    'Coming in the next update.': 'ستتوفر في التحديث القادم.',
    'FPS values need administrator rights.': 'تحتاج قيم الإطارات إلى صلاحيات المسؤول.',
    'Detect games automatically': 'اكتشاف الألعاب تلقائيًا',
    'Rolling window (seconds)': 'النافذة الزمنية (بالثواني)',
    'Start session': 'بدء الجلسة',
    'Stop session': 'إيقاف الجلسة',
    'Session running': 'الجلسة قيد التشغيل',
    'Session stopped': 'الجلسة متوقفة',
    'Play time': 'مدة اللعب',
    'Average FPS': 'متوسط الإطارات',
    'Minimum FPS': 'أدنى معدل إطارات',
    'Maximum FPS': 'أعلى معدل إطارات',
    '1% low': 'أدنى 1%',
    '0.1% low': 'أدنى 0.1%',
    'Average frame time': 'متوسط زمن الإطار',
    'Worst frame time': 'أسوأ زمن إطار',
    'Jitter': 'تذبذب الإطارات',
    'Stutters': 'مرات التقطّع',
    'Statistics bar': 'شريط الإحصاءات',
    'Heads up display': 'العرض أثناء اللعب',
    'Statistics': 'الإحصاءات',
    'Statistics overlay': 'طبقة الإحصاءات',
    'Horizontal position': 'الموضع الأفقي',
    'Vertical position': 'الموضع الرأسي',
    'Layout': 'التخطيط',
    'Background opacity': 'عتامة الخلفية',
    'Font color': 'لون الخط',
    'Custom font color': 'لون خط مخصص',
    'Status indicators': 'مؤشرات الحالة',
    'More options': 'خيارات إضافية',
    'Off': 'إيقاف التشغيل',
    'Upper left': 'أعلى اليسار',
    'Upper middle': 'أعلى الوسط',
    'Upper right': 'أعلى اليمين',
    'Lower left': 'أسفل اليسار',
    'Lower middle': 'أسفل الوسط',
    'Lower right': 'أسفل اليمين',
    'Dragged': 'بالسحب',
    'Small': 'صغير',
    'Standard': 'قياسي',
    'Large': 'كبير',
    'Extra large': 'كبير جدًا',
    'White': 'أبيض',
    'Green': 'أخضر',
    'Yellow': 'أصفر',
    'Cyan': 'سماوي',
    'Purple': 'بنفسجي',
    'gpu voltage': 'جهد الرسوميات',
    'gpu mem clock': 'تردد ذاكرة الرسوميات',
    'Browse': 'استعراض',
    'Close': 'إغلاق',
    'Start recording': 'بدء التسجيل',
    'Stop recording': 'إيقاف التسجيل',
    'Open full control panel': 'فتح لوحة التحكم الكاملة',
    'Temperature': 'الحرارة',
    'Wear': 'الاستهلاك',
    'Link speed': 'سرعة الربط',
    'Unavailable': 'غير متاح',
    'requires admin': 'يتطلب صلاحيات المسؤول',
    'needs PawnIO': 'يتطلب تثبيت PawnIO',
    'CPU not supported': 'المعالج غير مدعوم',
    'no reading': 'لا توجد قراءة',
    'installing': 'جارٍ التثبيت',
    'Installing…': 'جارٍ التثبيت…',
    'Set up CPU temperature': 'إعداد قراءة حرارة المعالج',
    'Try again': 'إعادة المحاولة',
    'Memory integrity or a security policy may be blocking the driver. Restarting Windows can help.':
      'قد تمنع «سلامة الذاكرة» أو سياسة أمنية برنامج التشغيل. قد تساعد إعادة تشغيل ويندوز.',
    'The value shown is a Windows thermal zone, not the CPU sensor.':
      'القيمة المعروضة من منطقة حرارية في ويندوز، وليست من مستشعر المعالج.',
    'Administrator permission was declined.': 'رُفض إذن المسؤول.',
    'Restart Windows to finish installing PawnIO.': 'أعد تشغيل ويندوز لإكمال تثبيت PawnIO.',
    'PawnIO setup failed (code {a}).': 'تعذّر تثبيت PawnIO (الرمز {a}).',
    'Could not prepare the PawnIO installer: {a}': 'تعذّر تجهيز مثبّت PawnIO: {a}',
    'Gamma': 'جاما',
    'Windows refused the gamma change. HDR or the graphics driver may be blocking it.':
      'رفض ويندوز تغيير جاما. قد يكون HDR أو برنامج تشغيل الرسوميات يمنعه.',
    'Could not save the original display gamma, so it was not changed.':
      'تعذّر حفظ جاما الأصلية للشاشة، لذلك لم تُغيَّر.',
    'driver error': 'خطأ في برنامج التشغيل',
    'An audio device is unavailable; recording without it.': 'أحد أجهزة الصوت غير متاح، ويستمر التسجيل من دونه.',
    'The in-game panel needs the game in borderless or windowed mode.': 'تتطلب اللوحة داخل اللعبة تشغيلها في وضع النافذة أو بلا حدود.',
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
    'Font size': 'حجم الخط', 'Weight': 'سمك الخط', 'Crisp text': 'نص حاد', 'Scale': 'المقياس',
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
    'Could not change autostart.': 'تعذّر تغيير التشغيل التلقائي.',
    'cpu voltage': 'جهد المعالج', 'memory clock': 'تردد الذاكرة', 'vram total': 'إجمالي ذاكرة الرسوميات',
    'fan': 'المروحة', 'driver': 'برنامج التشغيل', 'ram total': 'إجمالي الذاكرة', 'charge': 'الشحن',
    'state': 'الحالة', 'time left': 'الوقت المتبقي', 'health': 'صحة البطارية', 'free': 'متاح',
    'charging': 'قيد الشحن', 'plugged': 'موصول بالكهرباء', 'discharging': 'يعمل على البطارية',
    'idle': 'خامل', 'recording': 'قيد التسجيل', 'dropped': 'إطارات مفقودة', 'encoder': 'المُرمِّز', 's': 'ث',
    '{codec} on {gpu}': '{codec} على {gpu}', 'default GPU': 'معالج الرسوميات الافتراضي',
    '{combo} is already assigned.': 'الاختصار {combo} مستخدم بالفعل.',
    'Designed, specified, assembled and built by Noor (Instinct). All source code written by Claude.':
      'صمّمه ووضع مواصفاته وجمّعه وبناه Noor (Instinct). كتب Claude الشيفرة المصدرية كلها.',
    'Preview': 'معاينة', 'Overlay enabled': 'تفعيل الطبقة العلوية', 'Accent color': 'لون التمييز',
    'Plate opacity': 'عتامة الخلفية', 'Settings JSON is not valid.': 'ملف الإعدادات JSON غير صالح.',
    'Magnification is unavailable on this system.': 'خدمة التكبير غير متاحة على هذا النظام.',
    'Windows rejected the colour effect.': 'رفض ويندوز تأثير الألوان.',
    'Hotkeys are not initialised.': 'لم تتم تهيئة اختصارات لوحة المفاتيح.',
    '{a} is already in use.': 'الاختصار {a} قيد الاستخدام.',
    '{a} is not a supported hotkey.': 'الاختصار {a} غير مدعوم.',
    'Already recording.': 'التسجيل جارٍ بالفعل.',
    'The captured display was closed; recording stopped.': 'أُغلقت الشاشة الملتقطة، فتوقف التسجيل.',
    'No frame arrived from the display; recording stopped.': 'لم تصل أي صورة من الشاشة، فتوقف التسجيل.',
    'Only PNG is supported so far.': 'الصيغة المدعومة حاليًا هي PNG فقط.',
    'Could not read the screen pixels.': 'تعذّرت قراءة محتوى الشاشة.',
    'Nothing to undo.': 'لا يوجد ما يمكن التراجع عنه.', 'Unknown page: {a}': 'صفحة غير معروفة: {a}',
    'No panel window.': 'نافذة اللوحة غير موجودة.', 'Folder not found.': 'المجلد غير موجود.',
    'No clipboard pipe.': 'تعذّر الوصول إلى الحافظة.', 'registry error {a}': 'خطأ في سجل ويندوز: {a}',
    'Administrator restart was cancelled or failed.': 'أُلغيت إعادة التشغيل كمسؤول أو تعذّرت.',
    'Only one hardware GPU is visible.': 'لا يظهر سوى معالج رسوميات واحد.',
    'No display is attached to {a}.': 'لا توجد شاشة موصولة بـ {a}.',
    'Desktop duplication failed on {a}: {b}.': 'تعذّر نسخ سطح المكتب على {a}: {b}.',
    'DXGI error: {a}.': 'خطأ DXGI: {a}.', 'Fix:': 'الحل:',
    'Enable the integrated GPU (multi-monitor) in BIOS/UEFI': 'فعّل معالج الرسوميات المدمج (تعدد الشاشات) من BIOS/UEFI',
    'Install its current driver': 'ثبّت أحدث برنامج تشغيل له',
    'Connect the captured monitor to the motherboard output, or use hybrid mode on a laptop':
      'صِل الشاشة المراد تسجيلها بمنفذ اللوحة الأم، أو استخدم الوضع الهجين في الحاسوب المحمول',
    'Press Re-check': 'اضغط «إعادة الفحص»'
  };

  let lang = 'en';
  const originals = new WeakMap();
  const has = key => Object.hasOwn(AR, key);
  const t = (key, vars = {}) => (lang === 'ar' && has(key) ? AR[key] : key)
    .replace(/\{(\w+)\}/g, (all, name) => vars[name] ?? all);

  // Rust errors arrive as English text; match them back to keys.
  const PATTERNS = [
    '{a} is already in use.', '{a} is not a supported hotkey.', 'Unknown page: {a}', 'registry error {a}',
    'No display is attached to {a}.', 'Desktop duplication failed on {a}: {b}.', 'DXGI error: {a}.',
    'PawnIO setup failed (code {a}).', 'Could not prepare the PawnIO installer: {a}'
  ].map(key => [key, new RegExp('^' + key.replace(/[.*+?^$()|[\]\\]/g, '\\$&').replace(/\{(\w)\}/g, '(?<$1>.+?)') + '$')]);

  const tError = message => {
    const s = String(message);
    if (lang !== 'ar') return s;
    if (has(s)) return t(s);
    const fix = s.match(/^(.*?) Fix: (.*)$/s);
    if (fix) return `${tError(fix[1])} ${t('Fix:')} ${fix[2].split(' → ').map(step => t(step)).join(' ← ')}`;
    const parts = s.split(/(?<=\.), /);
    if (parts.length > 1) return parts.map(tError).join('، ');
    for (const [key, pattern] of PATTERNS) {
      const found = s.match(pattern);
      if (found) return t(key, found.groups);
    }
    return s;
  };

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
  let done;
  const ready = new Promise(resolve => { done = resolve; });
  window.i18n = { t, tError, setLang, ready };
  Object.assign(window, { t, setLang });

  const start = () => {
    document.head.append(Object.assign(document.createElement('style'), {
      textContent: '[dir=rtl] td, [dir=rtl] input, [dir=rtl] .status, [dir=rtl] .ltr { unicode-bidi: plaintext; }'
    }));
    new MutationObserver(list => list.forEach(m => m.addedNodes.forEach(translate)))
      .observe(document.body, { childList: true, subtree: true });
    window.__TAURI__.core.invoke('get_settings').then(s => setLang(s.general.language)).finally(done);
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start);
  else start();
})();