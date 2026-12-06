const invoke = window.__TAURI__?.core?.invoke;
const listen = window.__TAURI__?.event?.listen;
const appWindow = window.__TAURI__?.window?.getCurrentWindow?.();

const shellEl = document.querySelector(".shell");
const headerEl = document.querySelector(".top-header");
const installView = document.getElementById("install-view");
const installingView = document.getElementById("installing-view");
const doneView = document.getElementById("done-view");
const uninstallView = document.getElementById("uninstall-view");

const versionBadge = document.getElementById("version-badge");
const modeCards = Array.from(document.querySelectorAll(".mode-card"));
const installDirInput = document.getElementById("install-dir-input");
const browseBtn = document.getElementById("browse-btn");

const optPath = document.getElementById("opt-path");
const optDesktopShortcut = document.getElementById("opt-desktop-shortcut");
const optFirewall = document.getElementById("opt-firewall");
const optVigem = document.getElementById("opt-vigem");
const optPathRow = document.getElementById("opt-path-row");
const optDesktopShortcutRow = document.getElementById("opt-desktop-shortcut-row");
const optVigemRow = document.getElementById("opt-vigem-row");
const vigemPill = document.getElementById("vigem-pill");

const errBox = document.getElementById("err-box");
const installBtn = document.getElementById("install-btn");
const uninstallSwitchBtn = document.getElementById("uninstall-switch-btn");

const progressStage = document.getElementById("progress-stage");
const progressPct = document.getElementById("progress-pct");
const progressFill = document.getElementById("progress-fill");
const progressDetail = document.getElementById("progress-detail");

const doneTitle = document.getElementById("done-title");
const donePath = document.getElementById("done-path");
const doneSummary = document.getElementById("done-summary");
const doneWarnings = document.getElementById("done-warnings");
const launchBtn = document.getElementById("launch-btn");
const closeDoneBtn = document.getElementById("close-done-btn");

const uninstallDirText = document.getElementById("uninstall-dir-text");
const uninstallErr = document.getElementById("uninstall-err");
const uninstallCancelBtn = document.getElementById("uninstall-cancel-btn");
const uninstallConfirmBtn = document.getElementById("uninstall-confirm-btn");

const WINDOW_WIDTH = 440;
let selectedMode = "full";
let lastInstallDir = "";
let activeView = installView;

function syncWindowHeight() {
  if (!invoke || !activeView) return;
  requestAnimationFrame(() => {
    const height = Math.ceil(headerEl.offsetHeight + activeView.offsetHeight + 2);
    if (height >= 140) {
      invoke("set_window_size", { width: WINDOW_WIDTH, height }).catch(() => {});
    }
  });
}

function selectMode(mode) {
  selectedMode = mode;
  for (const card of modeCards) {
    card.classList.toggle("active", card.dataset.mode === mode);
  }
  const hasCli = mode === "full" || mode === "cli_only";
  const hasDesktop = mode === "full" || mode === "desktop_only";
  optPathRow.classList.toggle("disabled", !hasCli);
  optDesktopShortcutRow.classList.toggle("disabled", !hasDesktop);
}

for (const card of modeCards) {
  card.addEventListener("click", () => selectMode(card.dataset.mode));
}

function showView(viewEl) {
  activeView = viewEl;
  installView.classList.toggle("hidden", viewEl !== installView);
  installingView.classList.toggle("hidden", viewEl !== installingView);
  doneView.classList.toggle("hidden", viewEl !== doneView);
  uninstallView.classList.toggle("hidden", viewEl !== uninstallView);
  syncWindowHeight();
}

function setProgress(percent, stage, detail) {
  const pct = Math.max(2, Math.min(100, Number(percent) || 0));
  progressFill.style.width = `${pct}%`;
  progressPct.textContent = `${pct}%`;
  if (stage) progressStage.textContent = stage;
  if (detail) progressDetail.textContent = detail;
}

async function normalizeInputPath() {
  const raw = installDirInput.value.trim();
  if (!raw || !invoke) return raw;
  try {
    const normalized = await invoke("normalize_install_path", { path: raw });
    if (normalized) {
      installDirInput.value = normalized;
      return normalized;
    }
  } catch (_) {}
  return raw;
}

installDirInput.addEventListener("blur", () => {
  normalizeInputPath();
});

installDirInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    installDirInput.blur();
  }
});

browseBtn.addEventListener("click", async () => {
  if (!invoke) return;
  browseBtn.disabled = true;
  errBox.classList.add("hidden");
  syncWindowHeight();
  try {
    const picked = await invoke("browse_install_dir", {
      currentDir: installDirInput.value.trim() || null,
    });
    if (picked) {
      installDirInput.value = picked;
    }
  } catch (err) {
    errBox.textContent = String(err);
    errBox.classList.remove("hidden");
    syncWindowHeight();
  } finally {
    browseBtn.disabled = false;
  }
});

async function init() {
  if (listen) {
    listen("install-progress", (event) => {
      const p = event.payload || {};
      setProgress(p.percent, p.stage, p.detail);
    }).catch(() => {});
  }

  if (!invoke) {
    syncWindowHeight();
    return;
  }

  try {
    const probe = await invoke("get_probe");
    versionBadge.textContent = `v${probe.version}`;
    installDirInput.value = probe.default_dir;

    if (probe.vigem_ready) {
      vigemPill.textContent = "Ready";
      vigemPill.classList.add("ok");
      optVigem.checked = false;
      optVigem.disabled = true;
      optVigemRow.classList.add("disabled");
    } else {
      vigemPill.textContent = "Missing";
      vigemPill.classList.add("missing");
      optVigem.checked = true;
      optVigem.disabled = false;
    }

    if (!probe.desktop_available && probe.cli_available) {
      selectMode("cli_only");
    }

    if (probe.existing_dir) {
      uninstallSwitchBtn.classList.remove("hidden");
      uninstallDirText.textContent = probe.existing_dir;
    } else {
      uninstallDirText.textContent = probe.default_dir;
    }

    showView(probe.uninstall_mode ? uninstallView : installView);
  } catch (err) {
    errBox.textContent = String(err);
    errBox.classList.remove("hidden");
    syncWindowHeight();
  }
}

installBtn.addEventListener("click", async () => {
  if (!invoke) return;
  errBox.classList.add("hidden");
  const normalizedDir = await normalizeInputPath();
  if (!normalizedDir) {
    errBox.textContent = "Destination folder cannot be empty.";
    errBox.classList.remove("hidden");
    syncWindowHeight();
    return;
  }

  installBtn.disabled = true;
  setProgress(4, "Preparing installation", "Starting setup…");
  showView(installingView);

  try {
    const res = await invoke("run_install", {
      options: {
        mode: selectedMode,
        install_dir: normalizedDir,
        add_to_path: optPath.checked,
        create_shortcuts: true,
        create_desktop_shortcut: optDesktopShortcut.checked,
        add_firewall_rule: optFirewall.checked,
        install_vigem_if_missing: optVigem.checked,
      },
    });

    lastInstallDir = res.install_dir;
    doneTitle.textContent = res.has_desktop ? "Glasspad Installed" : "Glasspad CLI Installed";
    donePath.textContent = res.install_dir;

    const chips = [];
    if (res.has_desktop) chips.push("Desktop App");
    if (res.has_cli) chips.push(res.path_updated ? "CLI + PATH" : "CLI");
    if (res.start_menu_shortcut) chips.push("Start Menu");
    if (res.desktop_shortcut) chips.push("Desktop Shortcut");
    if (res.firewall_status === "Allowed" || res.firewall_status === "Active") {
      chips.push(`Firewall ${res.firewall_status}`);
    }
    doneSummary.innerHTML = chips.map((c) => `<span class="summary-chip">${c}</span>`).join("");
    doneSummary.classList.toggle("hidden", chips.length === 0);

    if (res.warnings && res.warnings.length > 0) {
      doneWarnings.textContent = res.warnings[0];
      doneWarnings.title = res.warnings.join(" | ");
      doneWarnings.classList.remove("hidden");
    } else {
      doneWarnings.classList.add("hidden");
    }

    launchBtn.classList.toggle("hidden", !res.has_desktop);
    showView(doneView);
  } catch (err) {
    errBox.textContent = String(err);
    errBox.classList.remove("hidden");
    showView(installView);
  } finally {
    installBtn.disabled = false;
  }
});

launchBtn.addEventListener("click", async () => {
  if (!invoke || !lastInstallDir) return;
  try {
    await invoke("launch_app", { installDir: lastInstallDir });
    appWindow?.close?.();
  } catch (err) {
    doneWarnings.textContent = String(err);
    doneWarnings.classList.remove("hidden");
    syncWindowHeight();
  }
});

closeDoneBtn.addEventListener("click", () => appWindow?.close?.());
uninstallSwitchBtn.addEventListener("click", () => {
  uninstallErr.classList.add("hidden");
  showView(uninstallView);
});
uninstallCancelBtn.addEventListener("click", () => showView(installView));

uninstallConfirmBtn.addEventListener("click", async () => {
  if (!invoke) return;
  uninstallConfirmBtn.disabled = true;
  uninstallConfirmBtn.textContent = "Removing…";
  try {
    const dir = await invoke("run_uninstall", {
      installDir: uninstallDirText.textContent || null,
    });
    doneTitle.textContent = "Glasspad Removed";
    donePath.textContent = dir;
    doneSummary.innerHTML = `<span class="summary-chip">Removed cleanly</span>`;
    doneSummary.classList.remove("hidden");
    doneWarnings.classList.add("hidden");
    launchBtn.classList.add("hidden");
    showView(doneView);
  } catch (err) {
    uninstallErr.textContent = String(err);
    uninstallErr.classList.remove("hidden");
    syncWindowHeight();
  } finally {
    uninstallConfirmBtn.disabled = false;
    uninstallConfirmBtn.textContent = "Remove Glasspad";
  }
});

document.getElementById("win-min").addEventListener("click", () => appWindow?.minimize?.());
document.getElementById("win-close").addEventListener("click", () => appWindow?.close?.());

init();
