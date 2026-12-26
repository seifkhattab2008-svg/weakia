window.DevicePage = (() => {
  let root, t, signature = "", bindings = [], last = null, info = null;

  const el = (tag, cls, text) => {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    return node;
  };

  function tween(node, value, digits) {
    cancelAnimationFrame(node._frame);
    if (value == null) {
      node._value = null;
      node.textContent = "N/A";
      return;
    }
    const from = node._value ?? value;
    const start = performance.now();
    const step = (now) => {
      const p = Math.min(1, Math.max(0, (now - start) / 350));
      node._value = from + (value - from) * p;
      node.textContent = node._value.toFixed(digits);
      if (p < 1) node._frame = requestAnimationFrame(step);
    };
    step(start);
  }

  function card(title, subtitle) {
    const node = el("article", "card");
    node.style.animationDelay = `${root.querySelectorAll(".card").length * 60}ms`;
    node.append(el("h2", null, title), el("p", "name", subtitle));
    root.querySelector(".cards").append(node);
    return node;
  }

  function bar(parent, percent) {
    const outer = el("div", "bar");
    const inner = el("i");
    outer.append(inner);
    parent.append(outer);
    bindings.push((s) => (inner.style.width = `${Math.min(100, percent(s) ?? 0)}%`));
  }

  function readings(parent, rows) {
    const table = el("table");
    const head = el("tr");
    ["", t("now"), t("min"), t("max"), t("unit")].forEach((h) => head.append(el("th", null, h)));
    table.append(head);
    for (const [label, get, digits = 0] of rows) {
      const row = el("tr");
      const cells = [el("td"), el("td"), el("td")];
      const unit = el("td");
      row.append(el("td", null, t(label)), ...cells, unit);
      table.append(row);
      bindings.push((s) => {
        const r = get(s);
        [r?.value, r?.min, r?.max].forEach((v, i) => tween(cells[i], v, digits));
        unit.textContent = r?.unit || "";
        row.title = r?.source || "";
      });
    }
    parent.append(table);
  }

  function facts(parent, rows) {
    const list = el("dl");
    for (const [label, get] of rows) {
      const value = el("dd");
      list.append(el("dt", null, t(label)), value);
      bindings.push((s) => (value.textContent = get(s) ?? "N/A"));
    }
    parent.append(list);
  }

  const size = (mb) => (mb == null ? null : `${(mb / 1024).toFixed(1)} GB`);
  const bytes = (n) => {
    if (n == null) return null;
    const units = ["B", "KB", "MB", "GB", "TB"];
    let i = 0;
    while (n >= 1024 && i < units.length - 1) { n /= 1024; i++; }
    return `${n.toFixed(i ? 1 : 0)} ${units[i]}`;
  };
  const ratio = (used, total) => (used == null || !total ? null : (used / total) * 100);

  function build(s) {
    bindings = [];
    root.replaceChildren();
    const tools = el("div", "tools");
    const reset = el("button", "action", t("reset"));
    reset.onclick = () => window.__TAURI__.core.invoke("reset_extremes");
    const copy = el("button", "action", t("copy"));
    copy.onclick = async () => {
      try {
        await navigator.clipboard.writeText(report());
        copy.textContent = t("copied");
      } catch {
        copy.textContent = t("copyFailed");
      }
      setTimeout(() => (copy.textContent = t("copy")), 1500);
    };
    tools.append(reset, copy);
    root.append(tools, el("div", "cards"));

    const cpu = card("CPU", `${s.cpu.name || "N/A"} · ${s.cpu.cores} ${t("cores")} / ${s.cpu.threads} ${t("threads")}`);
    bar(cpu, (x) => x.cpu.usage.value);
    readings(cpu, [
      ["usage", (x) => x.cpu.usage], ["temp", (x) => x.cpu.temp], ["power", (x) => x.cpu.power, 1],
      // Hidden when the machine cannot report it.
      ...(s.cpu.voltage.value == null ? [] : [["voltage", (x) => x.cpu.voltage, 2]]),
      ["clock", (x) => x.cpu.clock_mhz],
    ]);
    const why = el("p", "warning");
    const action = el("button", "action");
    why.hidden = action.hidden = true;
    cpu.append(why, action);
    let asked = 0, status = null, failed = "";
    const say = (key) => window.i18n.t(key);
    const show = () => {
      const state = status?.state;
      const fine = !state || state === "ok" || state === "starting";
      const message = failed || status?.message;
      const lines = [];
      if (!fine) lines.push(`${say("cpu temp")}: ${say(state)}`);
      if (state === "driver error") {
        lines.push(say("Memory integrity or a security policy may be blocking the driver. Restarting Windows can help.") +
          (status.detail ? ` (${status.detail})` : ""));
      }
      if (message) lines.push(window.i18n.tError(message));
      if (!fine && last?.cpu.temp.value != null) lines.push(say("The value shown is a Windows thermal zone, not the CPU sensor."));
      why.textContent = lines.join(" · ");
      why.hidden = !lines.length;
      action.hidden = fine || state === "CPU not supported";
      action.disabled = state === "installing";
      action.textContent = say(
        state === "installing" ? "Installing…"
          : state === "requires admin" && status.installed ? "Restart as administrator"
          : state === "needs PawnIO" || state === "requires admin" ? "Set up CPU temperature"
          : "Try again");
    };
    action.onclick = async () => {
      action.disabled = true;
      failed = "";
      try { await window.__TAURI__.core.invoke("cpu_temp_setup"); }
      catch (e) { failed = String(e); }
      asked = 0;
      show();
    };
    bindings.push(() => {
      if (Date.now() - asked < 2000) return;
      asked = Date.now();
      window.__TAURI__.core.invoke("cpu_temp_status").then((s) => { status = s; show(); }).catch(() => {});
    });
    const cores = el("div", "cores");
    s.cpu.per_core.forEach((_, i) => {
      const column = el("span");
      const fill = el("i");
      column.append(fill);
      cores.append(column);
      bindings.push((x) => {
        fill.style.height = `${x.cpu.per_core[i] ?? 0}%`;
        column.title = `#${i + 1}: ${Math.round(x.cpu.per_core[i] ?? 0)}%`;
      });
    });
    cpu.append(cores);
    facts(cpu, [["arch", () => info?.extras.arch], ["baseClock", () => (info?.extras.base_mhz ? `${info.extras.base_mhz} MHz` : null)]]);

    s.gpus.forEach((g, i) => {
      const gpu = card(`GPU ${i + 1}`, g.name);
      bar(gpu, (x) => x.gpus[i]?.usage.value);
      readings(gpu, [
        ["usage", (x) => x.gpus[i]?.usage], ["temp", (x) => x.gpus[i]?.temp], ["power", (x) => x.gpus[i]?.power, 1],
        ["clock", (x) => x.gpus[i]?.clock_mhz], ["memClock", (x) => x.gpus[i]?.mem_clock_mhz],
        ["vram", (x) => x.gpus[i]?.vram_used_mb], ["fan", (x) => x.gpus[i]?.fan_pct],
      ]);
      facts(gpu, [
        ["vendor", () => g.vendor],
        ["vramTotal", (x) => size(x.gpus[i]?.vram_total_mb)],
        ["shared", () => size(info?.extras.adapters[i]?.shared_mb)],
        ["driver", (x) => x.gpus[i]?.driver || null],
      ]);
    });

    const ram = card("RAM", `${size(s.ram_total_mb)} ${t("total")}`);
    bar(ram, (x) => ratio(x.ram_used_mb.value, x.ram_total_mb));
    readings(ram, [["used", (x) => x.ram_used_mb]]);
    const memory = () => info?.extras.memory;
    facts(ram, [
      ["available", () => size(memory()?.available_mb)],
      ["cached", () => size(memory()?.cached_mb)],
      ["commit", () => (memory()?.commit_mb == null ? null : `${size(memory().commit_mb)} / ${size(memory().commit_limit_mb)}`)],
      ["speed", () => (memory()?.speed_mts ? `${memory().speed_mts} MT/s` : null)],
      ["type", () => memory()?.kind || null],
    ]);

    const storage = card(t("storage"), "");
    s.disks.forEach((d, i) => {
      storage.append(el("h3", null, `${d.mount} ${d.label}`), el("p", "sub", [d.model, d.kind, d.fs].filter(Boolean).join(" · ")));
      bar(storage, (x) => x.disks[i] && ratio(x.disks[i].total_gb - x.disks[i].free_gb, x.disks[i].total_gb));
      facts(storage, [["free", (x) => (x.disks[i] ? `${x.disks[i].free_gb.toFixed(1)} / ${x.disks[i].total_gb.toFixed(1)} GB` : null)]]);
      const health = el("p", "sub");
      storage.append(health);
      bindings.push((x) => {
        const disk = x.disks[i];
        const say = window.i18n.t;
        health.textContent = [
          `${say("Temperature")}: ${disk?.temp_c == null ? say("Unavailable") : `${disk.temp_c.toFixed(0)} °C`}`,
          disk?.wear_pct == null ? null : `${say("Wear")}: ${disk.wear_pct}%`,
          disk?.link ? `${say("Link speed")}: ${disk.link}` : null,
        ].filter(Boolean).join(" · ");
      });
    });

    const network = card(t("network"), "");
    s.nets.forEach((n, i) => {
      network.append(el("h3", null, n.name), el("p", "sub", [n.kind, n.ipv4].filter(Boolean).join(" · ")));
      const total = () => info?.extras.net_totals.find((x) => x.name === n.name);
      facts(network, [
        ["link", (x) => (x.nets[i]?.link_mbps ? `${x.nets[i].link_mbps.toFixed(0)} Mbps` : null)],
        ["down", (x) => (x.nets[i] ? `${bytes(x.nets[i].down_bps)}/s` : null)],
        ["up", (x) => (x.nets[i] ? `${bytes(x.nets[i].up_bps)}/s` : null)],
        ["sessionDown", () => bytes(total()?.down_bytes)],
        ["sessionUp", () => bytes(total()?.up_bytes)],
      ]);
    });

    const battery = card(t("battery"), s.battery.present ? "" : t("noBattery"));
    if (s.battery.present) {
      bar(battery, (x) => x.battery.percent.value);
      readings(battery, [["charge", (x) => x.battery.percent]]);
      facts(battery, [
        ["state", (x) => (x.battery.state ? t(x.battery.state) : null)],
        ["timeLeft", (x) => (x.battery.minutes_left == null ? null : `${Math.floor(x.battery.minutes_left / 60)}h ${x.battery.minutes_left % 60}m`)],
        ["health", (x) => (x.battery.health_pct == null ? null : `${x.battery.health_pct.toFixed(0)}%`)],
      ]);
    }
  }

  function report() {
    const s = last;
    if (!s) return "";
    const line = (label, r) => `  ${label}: ${r.value == null ? "N/A" : `${r.value.toFixed(1)} ${r.unit} (min ${r.min.toFixed(1)}, max ${r.max.toFixed(1)})`}`;
    const out = ["weakia report", new Date().toISOString(), "", `CPU: ${s.cpu.name} (${s.cpu.cores}/${s.cpu.threads})`,
      line("Usage", s.cpu.usage), line("Temperature", s.cpu.temp), line("Power", s.cpu.power), line("Clock", s.cpu.clock_mhz)];
    s.gpus.forEach((g) => out.push("", `GPU: ${g.name} (driver ${g.driver || "N/A"})`, line("Usage", g.usage), line("Temperature", g.temp), line("Power", g.power), line("Clock", g.clock_mhz), line("VRAM", g.vram_used_mb)));
    out.push("", `RAM: ${size(s.ram_total_mb)}`, line("Used", s.ram_used_mb), "");
    s.disks.forEach((d) => out.push(`Disk ${d.mount} ${d.model} ${d.kind}: ${d.free_gb.toFixed(1)} / ${d.total_gb.toFixed(1)} GB free${d.temp_c == null ? "" : `, ${d.temp_c} °C`}${d.link ? `, ${d.link}` : ""}`));
    s.nets.forEach((n) => out.push(`Network ${n.name}: ${n.kind} ${n.ipv4}`));
    if (s.battery.present) out.push(`Battery: ${s.battery.percent.value ?? "N/A"}% health ${s.battery.health_pct?.toFixed(0) ?? "N/A"}%`);
    return out.join("\n");
  }

  function update(s) {
    last = s;
    // The first snapshot is empty until the sampler has run once.
    if (!s.ts_ms) return;
    const next = JSON.stringify([s.cpu.per_core.length, s.gpus.map((g) => g.name), s.disks.map((d) => d.mount + d.label), s.nets.map((n) => n.name + n.ipv4), s.battery.present, s.cpu.voltage.value != null]);
    if (next !== signature) {
      signature = next;
      build(s);
    }
    bindings.forEach((apply) => apply(s));
  }

  return {
    init(node, translate) { root = node; t = translate; },
    update,
    setInfo(value) { info = value; if (last) update(last); },
    relabel() { signature = ""; if (last) update(last); },
  };
})();