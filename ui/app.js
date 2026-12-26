const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const appWindow = window.__TAURI__.window.getCurrentWindow();
const $ = (id) => document.getElementById(id);

const PAGES = {
  device: '<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>',
  styles: '<circle cx="12" cy="12" r="9"/><path d="M12 3v18"/>',
  items: '<path d="M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01"/>',
  overlay: '<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M13 7h4v4"/>',
  recording: '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3"/>',
  screenshots: '<path d="M4 8h4l2-3h4l2 3h4v11H4z"/><circle cx="12" cy="13" r="3"/>',
  filters: '<path d="M4 5h16l-6 8v6l-4-2v-4z"/>',
  general: '<path d="M4 7h16M4 17h16"/><circle cx="9" cy="7" r="2"/><circle cx="15" cy="17" r="2"/>',
  about: '<circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7h.01"/>',
};

const TEXT = {
  en: {
    device: "Device", styles: "Styles", items: "Items", overlay: "Overlay", recording: "Recording", screenshots: "Screenshots", filters: "Filters", general: "General", about: "About", soon: "Coming in the next build",
    usage: "Usage", temp: "Temperature", power: "Power", voltage: "Voltage", clock: "Clock", memClock: "Memory clock", vram: "VRAM", fan: "Fan", used: "Used", charge: "Charge",
    now: "Now", min: "Min", max: "Max", unit: "Unit", cores: "cores", threads: "threads", total: "total", arch: "Architecture", baseClock: "Base clock",
    vendor: "Vendor", vramTotal: "Total VRAM", shared: "Shared memory", driver: "Driver", available: "Available", cached: "Cached", commit: "Committed", speed: "Speed", type: "Type",
    storage: "Storage", network: "Network", battery: "Battery", free: "Free", link: "Link", down: "Download", up: "Upload", sessionDown: "Session download", sessionUp: "Session upload",
    noBattery: "No battery", state: "State", charging: "Charging", plugged: "Plugged in", discharging: "Discharging", timeLeft: "Time left", health: "Health",
    reset: "Reset min/max", copy: "Copy report", copied: "Copied", copyFailed: "Copy failed",
  },
  ar: {
    device: "الجهاز", styles: "الأنماط", items: "العناصر", overlay: "الطبقة", recording: "التسجيل", screenshots: "لقطات الشاشة", filters: "المرشحات", general: "عام", about: "حول", soon: "قادم في الإصدار التالي",
    usage: "الاستخدام", temp: "الحرارة", power: "الطاقة", voltage: "الجهد", clock: "التردد", memClock: "تردد الذاكرة", vram: "ذاكرة الرسوميات", fan: "المروحة", used: "المستخدم", charge: "الشحن",
    now: "الآن", min: "الأدنى", max: "الأعلى", unit: "الوحدة", cores: "أنوية", threads: "خيوط", total: "الإجمالي", arch: "المعمارية", baseClock: "التردد الأساسي",
    vendor: "الشركة", vramTotal: "إجمالي ذاكرة الرسوميات", shared: "الذاكرة المشتركة", driver: "التعريف", available: "المتاح", cached: "المخزنة مؤقتًا", commit: "المحجوزة", speed: "السرعة", type: "النوع",
    storage: "التخزين", network: "الشبكة", battery: "البطارية", free: "الفارغ", link: "الاتصال", down: "التنزيل", up: "الرفع", sessionDown: "تنزيل الجلسة", sessionUp: "رفع الجلسة",
    noBattery: "لا توجد بطارية", state: "الحالة", charging: "قيد الشحن", plugged: "موصول بالكهرباء", discharging: "على البطارية", timeLeft: "الوقت المتبقي", health: "صحة البطارية",
    reset: "تصفير الأدنى والأعلى", copy: "نسخ التقرير", copied: "تم النسخ", copyFailed: "فشل النسخ",
  },
};

let lang = "en";
let page = "device";
const t = (key) => TEXT[lang][key] || key;

function buildNav() {
  for (const [id, icon] of Object.entries(PAGES)) {
    const button = document.createElement("button");
    button.dataset.page = id;
    button.innerHTML = `<svg viewBox="0 0 24 24">${icon}</svg><span data-i18n="${id}"></span>`;
    button.onclick = () => showPage(id);
    $("nav").appendChild(button);
  }
}

function showPage(id) {
  page = id;
  document.querySelectorAll("nav button").forEach((b) => {
    b.classList.toggle("active", b.dataset.page === id);
    if (b.dataset.page === id) $("indicator").style.transform = `translateY(${b.offsetTop}px)`;
  });
  $("page-device").classList.toggle("active", id === "device");
  $("page-soon").classList.toggle("active", id !== "device");
  if (id !== "device") $("soon-title").textContent = t(id);
}

function setLanguage(next) {
  lang = next === "ar" ? "ar" : "en";
  document.documentElement.lang = lang;
  document.documentElement.dir = lang === "ar" ? "rtl" : "ltr";
  $("lang").textContent = lang === "ar" ? "EN" : "ع";
  document.querySelectorAll("[data-i18n]").forEach((el) => (el.textContent = t(el.dataset.i18n)));
  showPage(page);
  DevicePage.relabel();
}

async function refreshInfo() {
  if (page !== "device" || document.hidden) return;
  try {
    DevicePage.setInfo(await invoke("get_device_info"));
  } catch (e) {
    $("error").textContent = String(e);
  }
}

async function init() {
  buildNav();
  DevicePage.init($("device-root"), t);
  $("min").onclick = () => appWindow.minimize();
  $("close").onclick = () => appWindow.close();
  $("lang").onclick = async () => {
    setLanguage(lang === "en" ? "ar" : "en");
    try {
      const settings = await invoke("get_settings");
      settings.general.language = lang;
      await invoke("set_settings", { settings });
    } catch (e) {
      $("error").textContent = String(e);
    }
  };
  setLanguage("en");
  try {
    setLanguage((await invoke("get_settings")).general.language);
    await listen("weakia://snapshot", (e) => DevicePage.update(e.payload));
    await listen("weakia://error", (e) => ($("error").textContent = e.payload));
    DevicePage.update(await invoke("get_snapshot"));
    await refreshInfo();
    setInterval(refreshInfo, 2000);
  } catch (e) {
    $("error").textContent = String(e);
  }
}

init();