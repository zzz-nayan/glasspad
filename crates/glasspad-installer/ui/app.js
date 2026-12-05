const invoke = window.__TAURI__?.core?.invoke;
const appWindow = window.__TAURI__?.window?.getCurrentWindow?.();

const installView = document.getElementById("install-view");
const doneView = document.getElementById("done-view");
const uninstallView = document.getElementById("uninstall-view");

const versionBadge = document.getElementById("version-badge");
const modeCards = Array.from(document.querySelectorAll(".mode-card"));
const installDirInput = document.getElementById("install-dir-input");

const optPath = document.getElementById("opt-path");
const optShortcuts = document.getElementById("opt-shortcuts");
const optFirewall = document.getElementById("opt-firewall");
const optVigem = document.getElementById("opt-vigem");
const optPathRow = document.getElementById("opt-path-row");
const optShortcutsRow = document.getElementById("opt-shortcuts-row");
const vigemPill = document.getElementById("vigem-pill");

const errBox = document.getElementById("err-box");
const installBtn = document.getElementById("install-btn");
const uninstallSwitchBtn = document.getElementById("uninstall-switch-btn");

const doneTitle = document.getElementById("done-title");
const donePath = document.getElementById("done-path");
const doneFiles = document.getElementById("done-files");
const doneWarnings = document.getElementById("done-warnings");
const launchBtn = document.getElementById("launch-btn");
const closeDoneBtn = document.getElementById("close-done-btn");

const uninstallDirText = document.getElementById("uninstall-dir-text");
const uninstallErr = document.getElementById("uninstall-err");
const uninstallCancelBtn = document.getElementById("uninstall-cancel-btn");
const uninstallConfirmBtn = document.getElementById("uninstall-confirm-btn");

let selectedMode = "full";
let lastInstallDir = "";

function selectMode(mode) {
  selectedMode = mode;
  for (const card of modeCards) {
    card.classList.toggle("active", card.dataset.mode === mode);
  }
  const hasCli = mode === "full" || mode === "cli_only";
  const hasDesktop = mode === "full" || mode === "desktop_only";
  optPathRow.classList.toggle("disabled", !hasCli);
  optShortcutsRow.classList.toggle("disabled", !hasDesktop);
}

for (const card of modeCards) {
  card.addEventListener("click", () => selectMode(card.dataset.mode));
}

function showView(viewEl) {
  installView.classList.toggle("hidden", viewEl !== installView);
  doneView.classList.toggle("hidden", viewEl !== doneView);
  uninstallView.classList.toggle("hidden", viewEl !== uninstallView);
}

async function init() {
  if (!invoke) return;
  try {
    const probe = await invoke("get_probe");
    versionBadge.textContent = `v${probe.version}`;
    installDirInput.value = probe.default_dir;

    if (probe.vigem_ready) {
      vigemPill.textContent = "Installed";
      vigemPill.classList.add("ok");
      optVigem.checked = false;
    } else {
      vigemPill.textContent = "Missing";
      vigemPill.classList.add("missing");
      optVigem.checked = true;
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

    if (probe.uninstall_mode) {
      showView(uninstallView);
    }
  } catch (err) {
    errBox.textContent = String(err);
    errBox.classList.remove("hidden");
  }
}

installBtn.addEventListener("click", async () => {
  if (!invoke) return;
  errBox.classList.add("hidden");
  installBtn.disabled = true;
  installBtn.textContent = "Installing…";

  try {
    const res = await invoke("run_install", {
      options: {
        mode: selectedMode,
        install_dir: installDirInput.value.trim(),
        add_to_path: optPath.checked,
        create_shortcuts: optShortcuts.checked,
        add_firewall_rule: optFirewall.checked,
        install_vigem_if_missing: optVigem.checked,
      },
    });

    lastInstallDir = res.install_dir;
    doneTitle.textContent = res.has_desktop ? "Glasspad Installed" : "Glasspad CLI Installed";
    donePath.textContent = res.install_dir;
    doneFiles.innerHTML = (res.installed_files || [])
      .map((f) => `<li>+ ${f}</li>`)
      .join("");

    if (res.warnings && res.warnings.length > 0) {
      doneWarnings.textContent = res.warnings.join("\n");
      doneWarnings.classList.remove("hidden");
    } else {
      doneWarnings.classList.add("hidden");
    }

    launchBtn.classList.toggle("hidden", !res.has_desktop);
    showView(doneView);
  } catch (err) {
    errBox.textContent = String(err);
    errBox.classList.remove("hidden");
  } finally {
    installBtn.disabled = false;
    installBtn.textContent = "Install Glasspad";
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
  }
});

closeDoneBtn.addEventListener("click", () => appWindow?.close?.());
uninstallSwitchBtn.addEventListener("click", () => showView(uninstallView));
uninstallCancelBtn.addEventListener("click", () => showView(installView));

uninstallConfirmBtn.addEventListener("click", async () => {
  if (!invoke) return;
  uninstallConfirmBtn.disabled = true;
  uninstallConfirmBtn.textContent = "Removing…";
  try {
    const msg = await invoke("run_uninstall", {
      installDir: uninstallDirText.textContent || null,
    });
    doneTitle.textContent = "Glasspad Removed";
    donePath.textContent = msg;
    doneFiles.innerHTML = "";
    doneWarnings.classList.add("hidden");
    launchBtn.classList.add("hidden");
    showView(doneView);
  } catch (err) {
    uninstallErr.textContent = String(err);
    uninstallErr.classList.remove("hidden");
  } finally {
    uninstallConfirmBtn.disabled = false;
    uninstallConfirmBtn.textContent = "Remove Glasspad";
  }
});

document.getElementById("win-min").addEventListener("click", () => appWindow?.minimize?.());
document.getElementById("win-close").addEventListener("click", () => appWindow?.close?.());

init();
