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
  en: { device: "Device", styles: "Styles", items: "Items", overlay: "Overlay", recording: "Recording", screenshots: "Screenshots", filters: "Filters", general: "General", about: "About", soon: "Coming in the next build", usage: "Usage", temp: "Temperature", power: "Power", clock: "Clock", vram: "VRAM", fan: "Fan", used: "Used", now: "Now", min: "Min", max: "Max", cores: "cores", threads: "threads", total: "total" },
  ar: { device: "الجهاز", styles: "الأنماط", items: "العناصر", overlay: "الطبقة", recording: "التسجيل", screenshots: "لقطات الشاشة", filters: "المرشحات", general: "عام", about: "حول", soon: "قادم في الإصدار التالي", usage: "الاستخدام", temp: "الحرارة", power: "الطاقة", clock: "التردد", vram: "ذاكرة الرسوميات", fan: "المروحة", used: "المستخدم", now: "الآن", min: "الأدنى", max: "الأعلى", cores: "أنوية", threads: "خيوط", total: "الإجمالي" },
};

let lang = "en";
let page = "device";
let last = null;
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
  if (last) render(last);
}

const fmt = (value, unit, digits = 0) => (value == null ? "—" : `${value.toFixed(digits)} ${unit}`);

function table(id, rows) {
  const head = `<tr><th></th><th>${t("now")}</th><th>${t("min")}</th><th>${t("max")}</th></tr>`;
  $(id).innerHTML = head + rows
    .filter(([, r]) => r)
    .map(([label, r]) => `<tr><td>${t(label)}</td><td><bdi>${fmt(r.value, r.unit)}</bdi></td><td><bdi>${fmt(r.min, r.unit)}</bdi></td><td><bdi>${fmt(r.max, r.unit)}</bdi></td></tr>`)
    .join("");
}

function render(s) {
  last = s;
  const cpu = s.cpu;
  $("cpu-name").textContent = cpu.name ? `${cpu.name} · ${cpu.cores} ${t("cores")} / ${cpu.threads} ${t("threads")}` : "—";
  $("cpu-big").textContent = fmt(cpu.usage.value, "%");
  table("cpu-table", [["usage", cpu.usage], ["temp", cpu.temp], ["power", cpu.power], ["clock", cpu.clock_mhz]]);

  const gpu = s.gpus[0];
  $("gpu-name").textContent = gpu ? gpu.name : "—";
  $("gpu-big").textContent = gpu ? fmt(gpu.usage.value, "%") : "—";
  table("gpu-table", gpu ? [["usage", gpu.usage], ["temp", gpu.temp], ["power", gpu.power], ["clock", gpu.clock_mhz], ["vram", gpu.vram_used_mb], ["fan", gpu.fan_pct]] : []);

  const used = s.ram_used_mb.value;
  $("ram-name").textContent = s.ram_total_mb ? `${(s.ram_total_mb / 1024).toFixed(1)} GB ${t("total")}` : "—";
  $("ram-big").textContent = used == null || !s.ram_total_mb ? "—" : `${((used / s.ram_total_mb) * 100).toFixed(0)} %`;
  table("ram-table", [["used", s.ram_used_mb]]);
}

async function init() {
  buildNav();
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
    await listen("weakia://snapshot", (e) => render(e.payload));
    await listen("weakia://error", (e) => ($("error").textContent = e.payload));
    render(await invoke("get_snapshot"));
  } catch (e) {
    $("error").textContent = String(e);
  }
}

init();