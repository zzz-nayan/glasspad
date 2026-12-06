const invoke = window.__TAURI__?.core?.invoke;
const appWindow = window.__TAURI__?.window?.getCurrentWindow?.();
const urlParams = new URLSearchParams(window.location.search);
const isSettingsWindow = urlParams.get("window") === "settings";
if (isSettingsWindow) {
  document.body.classList.add("settings-window");
}

const navSettingsBtn = document.getElementById("nav-settings-btn");
const settingsModal = document.getElementById("settings-modal");
const closeSettingsBtn = document.getElementById("close-settings-btn");

const connDropdown = document.getElementById("menu-connections");
const helpDropdown = document.getElementById("menu-help");
const navConnectionsBtn = document.getElementById("nav-connections-btn");
const navHelpBtn = document.getElementById("nav-help-btn");
const connLanVal = document.getElementById("conn-lan-val");
const connPortVal = document.getElementById("conn-port-val");
const connAdbBtn = document.getElementById("conn-adb-btn");
const connAdbBadge = document.getElementById("conn-adb-badge");
const connRumbleBtn = document.getElementById("conn-rumble-btn");
const connSecurityBtn = document.getElementById("conn-security-btn");

const helpUpdatesBtn = document.getElementById("help-updates-btn");
const helpCliBtn = document.getElementById("help-cli-btn");
const helpLicensesBtn = document.getElementById("help-licenses-btn");

const debugDropdown = document.getElementById("menu-debug");
const navDebugBtn = document.getElementById("nav-debug-btn");
const dbgSimConn = document.getElementById("dbg-sim-conn");
const dbgAnon = document.getElementById("dbg-anon");
const dbgDemoInputs = document.getElementById("dbg-demo-inputs");
const dbgDeviceName = document.getElementById("dbg-device-name");
const dbgLayoutSelect = document.getElementById("dbg-layout-select");
const dbgResetBtn = document.getElementById("dbg-reset-btn");

const footerSecBtn = document.getElementById("footer-sec-btn");
const footerConnDot = document.getElementById("footer-conn-dot");

const settingsTabs = Array.from(document.querySelectorAll(".settings-tab"));
const tabPanes = {
  security: document.getElementById("tab-security"),
  devices: document.getElementById("tab-devices"),
  mapping: document.getElementById("tab-mapping"),
};

const modeFreeBtn = document.getElementById("mode-free-btn");
const modeEncryptedBtn = document.getElementById("mode-encrypted-btn");
const modeDescription = document.getElementById("mode-description");
const pairingPanel = document.getElementById("pairing-panel");
const qrContainer = document.getElementById("qr-container");
const pairingCodeDisplay = document.getElementById("pairing-code-display");
const codeExpiryText = document.getElementById("code-expiry-text");
const pairEndpointText = document.getElementById("pair-endpoint-text");
const rotateCodeBtn = document.getElementById("rotate-code-btn");
const copyUriBtn = document.getElementById("copy-uri-btn");

const devicesCountBadge = document.getElementById("devices-count-badge");
const devicesList = document.getElementById("devices-list");

const presetSelect = document.getElementById("preset-select");
const deadzoneRange = document.getElementById("deadzone-range");
const deadzoneVal = document.getElementById("deadzone-val");
const targetModeSelect = document.getElementById("target-mode-select");
const gyroModeSelect = document.getElementById("gyro-mode-select");
const gyroActivationSelect = document.getElementById("gyro-activation-select");
const gyroSensRange = document.getElementById("gyro-sens-range");
const gyroSensVal = document.getElementById("gyro-sens-val");
const gyroInvertX = document.getElementById("gyro-invert-x");
const gyroInvertY = document.getElementById("gyro-invert-y");
const paddleSelects = [
  document.getElementById("paddle-1-select"),
  document.getElementById("paddle-2-select"),
  document.getElementById("paddle-3-select"),
  document.getElementById("paddle-4-select"),
];
const errBanner = document.getElementById("err-banner");

const PADDLE_OPTIONS = [
  ["south", "South (A / Cross)"],
  ["east", "East (B / Circle)"],
  ["west", "West (X / Square)"],
  ["north", "North (Y / Triangle)"],
  ["l3", "Left Stick (L3)"],
  ["r3", "Right Stick (R3)"],
  ["l1", "Left Bumper (LB / L1)"],
  ["r1", "Right Bumper (RB / R1)"],
  ["dpad_up", "D-Pad Up"],
  ["dpad_down", "D-Pad Down"],
  ["dpad_left", "D-Pad Left"],
  ["dpad_right", "D-Pad Right"],
  ["start", "Menu / Options"],
  ["select", "View / Create"],
];

for (const sel of paddleSelects) {
  if (!sel) continue;
  sel.innerHTML = PADDLE_OPTIONS.map(
    ([val, label]) => `<option value="${val}">${label}</option>`
  ).join("");
}

const approvalModal = document.getElementById("approval-modal");
const approvalDeviceName = document.getElementById("approval-device-name");
const approvalDeviceMeta = document.getElementById("approval-device-meta");
const approvalCustomVal = document.getElementById("approval-custom-val");
const approvalCustomUnit = document.getElementById("approval-custom-unit");

let currentAdb = false;
let currentPairUri = "";
let lastQrSvg = "";
let lastDevicesSig = "";
let activePairId = null;

const BTN = {
  DPAD_UP: 1 << 0,
  DPAD_DOWN: 1 << 1,
  DPAD_LEFT: 1 << 2,
  DPAD_RIGHT: 1 << 3,
  START: 1 << 4,
  BACK: 1 << 5,
  L3: 1 << 6,
  R3: 1 << 7,
  L1: 1 << 8,
  R1: 1 << 9,
  GUIDE: 1 << 10,
  CAPTURE: 1 << 11,
  SOUTH: 1 << 12,
  EAST: 1 << 13,
  WEST: 1 << 14,
  NORTH: 1 << 15,
};

async function openSettingsModal(tabName = null) {
  if (invoke) {
    try {
      await invoke("open_settings_window", { tab: tabName });
      return;
    } catch (_) {}
  }
  if (tabName) switchSettingsTab(tabName);
  settingsModal.classList.remove("hidden");
  navSettingsBtn?.classList.add("active");
}

function closeSettingsModal() {
  if (isSettingsWindow) {
    appWindow?.hide?.();
    return;
  }
  settingsModal.classList.add("hidden");
  navSettingsBtn?.classList.remove("active");
}

function switchSettingsTab(tabName) {
  for (const btn of settingsTabs) {
    btn.classList.toggle("active", btn.dataset.tab === tabName);
  }
  for (const [key, pane] of Object.entries(tabPanes)) {
    pane.classList.toggle("hidden", key !== tabName);
  }
}
window.switchSettingsTab = switchSettingsTab;

if (isSettingsWindow) {
  settingsModal.classList.remove("hidden");
  const initialTab = urlParams.get("tab");
  if (initialTab && tabPanes[initialTab]) {
    switchSettingsTab(initialTab);
  }
}

navSettingsBtn.addEventListener("click", () => {
  openSettingsModal();
});
closeSettingsBtn.addEventListener("click", closeSettingsModal);
settingsModal.addEventListener("click", (e) => {
  if (e.target === settingsModal) closeSettingsModal();
});
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    closeSettingsModal();
    connDropdown.classList.remove("open");
    helpDropdown.classList.remove("open");
    debugDropdown?.classList.remove("open");
  }
});
document.addEventListener("click", (e) => {
  if (!connDropdown.contains(e.target)) connDropdown.classList.remove("open");
  if (!helpDropdown.contains(e.target)) helpDropdown.classList.remove("open");
  if (debugDropdown && !debugDropdown.contains(e.target)) debugDropdown.classList.remove("open");
});

navConnectionsBtn.addEventListener("click", () => {
  helpDropdown.classList.remove("open");
  debugDropdown?.classList.remove("open");
  connDropdown.classList.toggle("open");
});
navHelpBtn.addEventListener("click", () => {
  connDropdown.classList.remove("open");
  debugDropdown?.classList.remove("open");
  helpDropdown.classList.toggle("open");
});
navDebugBtn?.addEventListener("click", () => {
  connDropdown.classList.remove("open");
  helpDropdown.classList.remove("open");
  debugDropdown?.classList.toggle("open");
});
connSecurityBtn.addEventListener("click", () => {
  connDropdown.classList.remove("open");
  openSettingsModal("security");
});
footerSecBtn.addEventListener("click", () => openSettingsModal("security"));

for (const btn of settingsTabs) {
  btn.addEventListener("click", () => switchSettingsTab(btn.dataset.tab));
}

function showError(msg) {
  if (!msg) {
    errBanner.classList.add("hidden");
    errBanner.textContent = "";
  } else {
    errBanner.classList.remove("hidden");
    errBanner.textContent = msg;
  }
}

const modelPs5 = document.getElementById("model-ps5");
const modelXbox = document.getElementById("model-xbox");
let activeModelEl = modelPs5;

function setBtnPressed(btnKey, active) {
  if (!activeModelEl) return;
  activeModelEl.querySelectorAll(`[data-btn="${btnKey}"]`).forEach((el) => {
    el.classList.toggle("pressed", active);
  });
}

function updateStick(stickKey, x, y, clicked) {
  if (!activeModelEl) return;
  const stickGroup = activeModelEl.querySelector(`[data-stick="${stickKey}"]`);
  if (!stickGroup) return;
  const maxR = Number(stickGroup.dataset.maxr || 17);
  const knob = stickGroup.querySelector(".stick-knob");
  const ring = stickGroup.querySelector(".stick-well");
  if (knob) {
    const nx = Math.max(-1, Math.min(1, x / 32767));
    const ny = Math.max(-1, Math.min(1, y / 32767));
    knob.setAttribute("cx", String((nx * maxR).toFixed(1)));
    knob.setAttribute("cy", String((-ny * maxR).toFixed(1)));
    knob.classList.toggle("active", Math.hypot(nx, ny) > 0.05 || clicked);
  }
  if (ring) {
    ring.classList.toggle("clicked", clicked);
  }
}

function updateTrigger(trigKey, value, labelPrefix) {
  if (!activeModelEl) return;
  const group = activeModelEl.querySelector(`[data-trigger="${trigKey}"]`);
  if (!group) return;
  const maxW = Number(group.dataset.maxw || 84);
  const baseX = Number(group.dataset.x || 0);
  const isRtl = group.dataset.dir === "rtl";
  const w = (value / 255) * maxW;
  const fill = group.querySelector(".trigger-fill");
  const txt = group.querySelector(".trigger-txt");
  if (fill) {
    if (isRtl) {
      fill.setAttribute("x", (baseX - w).toFixed(1));
    }
    fill.setAttribute("width", w.toFixed(1));
  }
  if (txt) {
    txt.textContent = `${labelPrefix} ${value}`;
  }
  group.classList.toggle("pressed", value >= 245);
}

function applyControllerModel(isDs4) {
  modelPs5.classList.toggle("hidden", !isDs4);
  modelXbox.classList.toggle("hidden", isDs4);
  activeModelEl = isDs4 ? modelPs5 : modelXbox;

  const activePadImg = document.getElementById("active-pad-img");
  const activePadName = document.getElementById("active-pad-name");
  if (activePadImg) {
    activePadImg.src = isDs4 ? "assets/ps5img.png" : "assets/xboximg.png";
  }
  if (activePadName) {
    activePadName.textContent = isDs4 ? "DualSense / DS4" : "Xbox Series";
  }
}

function formatCode(code) {
  if (!code || code.length !== 6) return code || "------";
  return `${code.slice(0, 3)} ${code.slice(3)}`;
}

function formatCountdown(secs) {
  if (secs == null) return "";
  if (secs <= 0) return "Expired";
  if (secs >= 86400) {
    const d = Math.floor(secs / 86400);
    const h = Math.floor((secs % 86400) / 3600);
    return h > 0 ? `${d}d ${h}h left` : `${d}d left`;
  }
  if (secs >= 3600) {
    const h = Math.floor(secs / 3600);
    const m = Math.floor((secs % 3600) / 60);
    return m > 0 ? `${h}h ${m}m left` : `${h}h left`;
  }
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return m > 0 ? `${m}m ${s}s left` : `${s}s left`;
}

function escapeHtml(str) {
  return String(str)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function renderTrustedDevices(sec) {
  const devices = sec.trusted_devices || [];
  devicesCountBadge.textContent = String(devices.length);

  const sig = JSON.stringify(
    devices.map((d) => [d.device_id, d.enabled, d.active, d.expired, d.duration_label, d.last_ip])
  );
  if (sig === lastDevicesSig) {
    // Update live countdown labels in-place without destroying focus on inputs
    for (const d of devices) {
      const remEl = document.getElementById(`rem-${d.device_id}`);
      if (remEl) {
        remEl.textContent = d.remaining_secs != null ? formatCountdown(d.remaining_secs) : "Never expires";
      }
    }
    return;
  }
  lastDevicesSig = sig;

  if (devices.length === 0) {
    devicesList.innerHTML =
      '<div class="glass-card empty-state">No trusted devices saved yet. Switch to Encrypted mode and pair your phone.</div>';
    return;
  }

  devicesList.innerHTML = devices
    .map((d) => {
      const statusBadge = !d.enabled
        ? "Disabled"
        : d.expired
          ? "Expired"
          : d.active
            ? "Connected"
            : "Trusted";
      const remText =
        d.remaining_secs != null ? formatCountdown(d.remaining_secs) : "Never expires";

      return `
      <div class="device-card" data-device-id="${escapeHtml(d.device_id)}">
        <div class="device-top">
          <div class="device-name">
            <span class="dot ${d.active ? "on" : ""}"></span>
            <span>${escapeHtml(d.device_name)}</span>
          </div>
          <div class="device-meta">${escapeHtml(d.last_ip || "-")} • ${escapeHtml(statusBadge)}</div>
        </div>
        <div class="device-meta">
          ID: ${escapeHtml(d.device_id)} • Trust: ${escapeHtml(d.duration_label)} (<span id="rem-${escapeHtml(d.device_id)}">${escapeHtml(remText)}</span>)
        </div>
        <div class="device-actions">
          <button class="btn-secondary dev-toggle-btn ${d.enabled ? "on" : ""}" data-id="${escapeHtml(d.device_id)}" data-next="${!d.enabled}" type="button">
            ${d.enabled ? "Disable" : "Enable"}
          </button>
          <button class="btn-secondary dev-always-btn" data-id="${escapeHtml(d.device_id)}" type="button">Always</button>
          <input class="dark-input num-input dev-val-input" data-id="${escapeHtml(d.device_id)}" type="number" min="1" max="3650" value="3" />
          <select class="dark-input dev-unit-select" data-id="${escapeHtml(d.device_id)}">
            <option value="hours">Hours</option>
            <option value="days" selected>Days</option>
          </select>
          <button class="btn-secondary dev-apply-dur-btn" data-id="${escapeHtml(d.device_id)}" type="button">Set</button>
          <button class="btn-danger dev-revoke-btn" data-id="${escapeHtml(d.device_id)}" type="button">Revoke</button>
        </div>
      </div>`;
    })
    .join("");
}

devicesList.addEventListener("click", async (e) => {
  if (!invoke) return;
  const target = e.target;
  try {
    if (target.classList.contains("dev-toggle-btn")) {
      renderStatus(
        await invoke("set_device_enabled", {
          deviceId: target.dataset.id,
          enabled: target.dataset.next === "true",
        })
      );
    } else if (target.classList.contains("dev-always-btn")) {
      renderStatus(
        await invoke("set_device_duration", {
          deviceId: target.dataset.id,
          choice: "always",
          customValue: null,
          customUnit: null,
        })
      );
    } else if (target.classList.contains("dev-apply-dur-btn")) {
      const id = target.dataset.id;
      const card = target.closest(".device-card");
      const val = Number(card.querySelector(".dev-val-input")?.value || 1);
      const unit = card.querySelector(".dev-unit-select")?.value || "days";
      renderStatus(
        await invoke("set_device_duration", {
          deviceId: id,
          choice: "custom",
          customValue: Math.max(1, val),
          customUnit: unit,
        })
      );
    } else if (target.classList.contains("dev-revoke-btn")) {
      renderStatus(await invoke("revoke_device", { deviceId: target.dataset.id }));
    }
  } catch (err) {
    showError(String(err));
  }
});

function renderSecurity(status) {
  const sec = status.security;
  if (!sec) return;
  const isEncrypted = sec.mode === "encrypted";

  footerSecBtn.classList.toggle("encrypted", isEncrypted);
  footerSecBtn.title = isEncrypted
    ? "Security: Encrypted (AES-256-GCM)"
    : "Security: Free (Open)";

  modeFreeBtn.classList.toggle("active", !isEncrypted);
  modeEncryptedBtn.classList.toggle("active", isEncrypted);
  modeDescription.textContent = isEncrypted
    ? "Encrypted mode blocks untrusted clients with AES-256-GCM and requires code pairing + approval."
    : "Free mode accepts any controller client on your local network without pairing.";

  pairingPanel.classList.toggle("hidden", !isEncrypted);
  if (isEncrypted) {
    pairingCodeDisplay.textContent = formatCode(sec.pairing_code);
    codeExpiryText.textContent = `Expires in ${formatCountdown(sec.code_expires_in_secs)}`;
    pairEndpointText.textContent = `${status.lan_ip}:${status.port}`;
    currentPairUri = sec.pair_uri || "";
    if (sec.qr_svg && sec.qr_svg !== lastQrSvg) {
      lastQrSvg = sec.qr_svg;
      qrContainer.innerHTML = sec.qr_svg;
    }
  }

  renderTrustedDevices(sec);

  // Live Pending Approval Modal
  const pending = (sec.pending_approvals || [])[0];
  if (pending) {
    approvalModal.classList.remove("hidden");
    if (activePairId !== pending.pair_id) {
      activePairId = pending.pair_id;
      approvalDeviceName.textContent = pending.device_name || "Unknown Device";
      approvalDeviceMeta.textContent = `${pending.remote_ip} • ${pending.transport} • ${pending.device_id}`;
    }
  } else {
    activePairId = null;
    approvalModal.classList.add("hidden");
  }
}

function renderStatus(status) {
  if (debugDropdown) {
    debugDropdown.classList.toggle("hidden", !status.debug_build);
    if (status.debug_build && status.debug_overrides) {
      const ov = status.debug_overrides;
      if (document.activeElement !== dbgSimConn) dbgSimConn.checked = Boolean(ov.simulate_connected);
      if (document.activeElement !== dbgAnon) dbgAnon.checked = Boolean(ov.anonymize_names);
      if (document.activeElement !== dbgDemoInputs) dbgDemoInputs.checked = Boolean(ov.demo_inputs);
      if (document.activeElement !== dbgDeviceName) dbgDeviceName.value = ov.custom_device_name || "";
      if (document.activeElement !== dbgLayoutSelect) dbgLayoutSelect.value = ov.preview_layout || "";
    }
  }

  footerConnDot.classList.toggle("on", status.connected);
  const devName = status.security?.connected_device_name;
  footerConnDot.title = status.connected
    ? `Connected: ${devName ? `${devName} (${status.client_addr || ""})` : status.client_addr || ""}`
    : `Standby (${status.lan_ip}:${status.port})`;

  connLanVal.textContent = `${status.lan_ip}:${status.port}`;
  connPortVal.textContent = String(status.port);

  document.getElementById("info-endpoint").textContent = `${status.lan_ip}:${status.port}`;
  document.getElementById("info-pad").textContent = status.phone_layout
    ? `${status.active_target}`
    : `${status.active_target} (Auto)`;
  document.getElementById("info-vigem").textContent = status.vigem_ready
    ? "ViGEmBus: Ready"
    : status.dry_run
      ? "ViGEmBus: Dry-Run"
      : "ViGEmBus: Off";
  document.getElementById("info-rate").textContent = `${status.packet_rate_hz} Hz`;

  const imuEl = document.getElementById("info-imu");
  const imuSep = document.getElementById("info-imu-sep");
  const imu = status.state?.imu;
  if (imu) {
    imuEl.textContent = `Gyro ${imu.gyro_x},${imu.gyro_y},${imu.gyro_z}`;
    imuEl.classList.remove("hidden");
    imuSep.classList.remove("hidden");
  } else {
    imuEl.classList.add("hidden");
    imuSep.classList.add("hidden");
  }

  if (document.activeElement !== presetSelect) presetSelect.value = status.preset;
  if (document.activeElement !== deadzoneRange) deadzoneRange.value = String(status.deadzone);
  deadzoneVal.textContent = `${Math.round(status.deadzone * 100)}%`;
  if (document.activeElement !== targetModeSelect) {
    targetModeSelect.value = status.target_mode || (status.force_xbox ? "xbox" : "auto");
  }
  if (document.activeElement !== gyroModeSelect && status.gyro_mode) {
    gyroModeSelect.value = status.gyro_mode;
  }
  if (document.activeElement !== gyroActivationSelect && status.gyro_activation) {
    gyroActivationSelect.value = status.gyro_activation;
  }
  if (document.activeElement !== gyroSensRange && status.gyro_sensitivity != null) {
    gyroSensRange.value = String(status.gyro_sensitivity);
  }
  if (status.gyro_sensitivity != null) {
    gyroSensVal.textContent = `${Number(status.gyro_sensitivity).toFixed(1)}x`;
  }
  if (document.activeElement !== gyroInvertX) {
    gyroInvertX.checked = Boolean(status.gyro_invert_x);
  }
  if (document.activeElement !== gyroInvertY) {
    gyroInvertY.checked = Boolean(status.gyro_invert_y);
  }
  if (Array.isArray(status.paddle_bindings)) {
    paddleSelects.forEach((sel, idx) => {
      if (sel && document.activeElement !== sel && status.paddle_bindings[idx]) {
        sel.value = status.paddle_bindings[idx];
      }
    });
  }

  currentAdb = Boolean(status.adb_active);
  connAdbBadge.textContent = currentAdb ? "ON" : "OFF";
  connAdbBadge.classList.toggle("on", currentAdb);

  showError(status.last_error);
  renderSecurity(status);

  const tMode = status.target_mode || (status.force_xbox ? "xbox" : "auto");
  const modelName = tMode === "auto"
    ? (status.phone_layout || status.active_target)
    : status.active_target;
  const isDs4 =
    tMode === "ds4" ||
    (tMode !== "xbox" &&
      (modelName.includes("DualShock") || modelName.includes("DualSense")));
  applyControllerModel(isDs4);

  const gp = status.state;
  const b = gp.buttons >>> 0;

  const lt = gp.lt ?? 0;
  const rt = gp.rt ?? 0;
  updateTrigger("lt", lt, isDs4 ? "L2" : "LT");
  updateTrigger("rt", rt, isDs4 ? "R2" : "RT");

  updateStick("ls", gp.lx, gp.ly, (b & BTN.L3) !== 0);
  updateStick("rs", gp.rx, gp.ry, (b & BTN.R3) !== 0);

  setBtnPressed("l1", (b & BTN.L1) !== 0);
  setBtnPressed("r1", (b & BTN.R1) !== 0);
  setBtnPressed("up", (b & BTN.DPAD_UP) !== 0);
  setBtnPressed("down", (b & BTN.DPAD_DOWN) !== 0);
  setBtnPressed("left", (b & BTN.DPAD_LEFT) !== 0);
  setBtnPressed("right", (b & BTN.DPAD_RIGHT) !== 0);
  setBtnPressed("back", (b & BTN.BACK) !== 0);
  setBtnPressed("guide", (b & BTN.GUIDE) !== 0);
  setBtnPressed("start", (b & BTN.START) !== 0);
  setBtnPressed("capture", (b & BTN.CAPTURE) !== 0);
  setBtnPressed("north", (b & BTN.NORTH) !== 0);
  setBtnPressed("west", (b & BTN.WEST) !== 0);
  setBtnPressed("east", (b & BTN.EAST) !== 0);
  setBtnPressed("south", (b & BTN.SOUTH) !== 0);

  if (isDs4) {
    const tp = gp.touchpad;
    const lightbars = modelPs5.querySelectorAll(".ds-lightbar");
    const lightbarCss =
      Array.isArray(status.lightbar) && status.lightbar.length === 3
        ? `rgb(${status.lightbar[0]}, ${status.lightbar[1]}, ${status.lightbar[2]})`
        : "";
    lightbars.forEach((bar) => {
      bar.style.stroke = lightbarCss;
    });

    const touchGroup = modelPs5.querySelector("[data-touch-group]");
    const touchDot = modelPs5.querySelector("[data-touch-dot]");
    if (touchGroup) {
      touchGroup.classList.toggle("pressed", Boolean(tp?.clicked) || (b & BTN.CAPTURE) !== 0);
    }
    if (touchDot) {
      if (tp && tp.active) {
        touchDot.classList.remove("hidden");
        touchDot.setAttribute("cx", String((246 + (tp.x / 1919) * 188).toFixed(1)));
        touchDot.setAttribute("cy", String((76 + (tp.y / 942) * 92).toFixed(1)));
      } else {
        touchDot.classList.add("hidden");
      }
    }
  }
}

async function refreshStatus() {
  if (!invoke) return;
  try {
    renderStatus(await invoke("get_status"));
  } catch (err) {
    showError(String(err));
  }
}

// Security Mode & Pairing Actions
modeFreeBtn.addEventListener("click", async () => {
  if (!invoke) return;
  try {
    renderStatus(await invoke("set_security_mode", { mode: "free" }));
  } catch (err) {
    showError(String(err));
  }
});

modeEncryptedBtn.addEventListener("click", async () => {
  if (!invoke) return;
  try {
    renderStatus(await invoke("set_security_mode", { mode: "encrypted" }));
  } catch (err) {
    showError(String(err));
  }
});

rotateCodeBtn.addEventListener("click", async () => {
  if (!invoke) return;
  try {
    renderStatus(await invoke("rotate_pairing_code"));
  } catch (err) {
    showError(String(err));
  }
});

copyUriBtn.addEventListener("click", async () => {
  if (!currentPairUri) return;
  try {
    await navigator.clipboard.writeText(currentPairUri);
    copyUriBtn.textContent = "Copied";
    setTimeout(() => {
      copyUriBtn.textContent = "Copy Pair Link";
    }, 1200);
  } catch (_) {}
});

// Approval Modal Actions
document.getElementById("btn-approve-once").addEventListener("click", async () => {
  if (!invoke || !activePairId) return;
  try {
    renderStatus(
      await invoke("approve_device", {
        pairId: activePairId,
        choice: "once",
        customValue: null,
        customUnit: null,
      })
    );
  } catch (err) {
    showError(String(err));
  }
});

document.getElementById("btn-approve-always").addEventListener("click", async () => {
  if (!invoke || !activePairId) return;
  try {
    renderStatus(
      await invoke("approve_device", {
        pairId: activePairId,
        choice: "always",
        customValue: null,
        customUnit: null,
      })
    );
  } catch (err) {
    showError(String(err));
  }
});

document.getElementById("btn-approve-custom").addEventListener("click", async () => {
  if (!invoke || !activePairId) return;
  try {
    const val = Math.max(1, Number(approvalCustomVal.value || 1));
    const unit = approvalCustomUnit.value || "days";
    renderStatus(
      await invoke("approve_device", {
        pairId: activePairId,
        choice: "custom",
        customValue: val,
        customUnit: unit,
      })
    );
  } catch (err) {
    showError(String(err));
  }
});

document.getElementById("btn-approve-deny").addEventListener("click", async () => {
  if (!invoke || !activePairId) return;
  try {
    renderStatus(await invoke("deny_device", { pairId: activePairId }));
  } catch (err) {
    showError(String(err));
  }
});

// Connections & Help Dropdown Actions
connAdbBtn.addEventListener("click", async () => {
  connDropdown.classList.remove("open");
  if (!invoke) return;
  try {
    renderStatus(await invoke("toggle_adb", { enable: !currentAdb }));
  } catch (err) {
    showError(String(err));
  }
});

connRumbleBtn.addEventListener("click", async () => {
  connDropdown.classList.remove("open");
  if (!invoke) return;
  try {
    await invoke("test_rumble");
  } catch (err) {
    showError(String(err));
  }
});

for (const btn of [helpUpdatesBtn, helpCliBtn, helpLicensesBtn]) {
  btn?.addEventListener("click", () => {
    helpDropdown.classList.remove("open");
  });
}

async function pushDebugOverrides() {
  if (!invoke) return;
  try {
    renderStatus(
      await invoke("set_debug_overrides", {
        overrides: {
          simulate_connected: Boolean(dbgSimConn?.checked),
          anonymize_names: Boolean(dbgAnon?.checked),
          custom_device_name: dbgDeviceName?.value || "",
          demo_inputs: Boolean(dbgDemoInputs?.checked),
          preview_layout: dbgLayoutSelect?.value || "",
        },
      })
    );
  } catch (err) {
    showError(String(err));
  }
}

dbgSimConn?.addEventListener("change", pushDebugOverrides);
dbgAnon?.addEventListener("change", pushDebugOverrides);
dbgDemoInputs?.addEventListener("change", pushDebugOverrides);
dbgDeviceName?.addEventListener("input", pushDebugOverrides);
dbgLayoutSelect?.addEventListener("change", pushDebugOverrides);

for (const chip of document.querySelectorAll(".dbg-chip")) {
  chip.addEventListener("click", () => {
    if (dbgDeviceName) dbgDeviceName.value = chip.dataset.name || "";
    pushDebugOverrides();
  });
}

dbgResetBtn?.addEventListener("click", () => {
  if (dbgSimConn) dbgSimConn.checked = false;
  if (dbgAnon) dbgAnon.checked = false;
  if (dbgDemoInputs) dbgDemoInputs.checked = false;
  if (dbgDeviceName) dbgDeviceName.value = "";
  if (dbgLayoutSelect) dbgLayoutSelect.value = "";
  pushDebugOverrides();
});

presetSelect.addEventListener("change", async () => {
  if (!invoke) return;
  try {
    renderStatus(await invoke("set_preset", { preset: presetSelect.value }));
  } catch (err) {
    showError(String(err));
  }
});

deadzoneRange.addEventListener("input", async () => {
  const val = Number(deadzoneRange.value);
  deadzoneVal.textContent = `${Math.round(val * 100)}%`;
  if (!invoke) return;
  try {
    renderStatus(await invoke("set_deadzone", { deadzone: val }));
  } catch (err) {
    showError(String(err));
  }
});

targetModeSelect.addEventListener("change", async () => {
  if (!invoke) return;
  try {
    renderStatus(await invoke("set_target_mode", { mode: targetModeSelect.value }));
  } catch (err) {
    showError(String(err));
  }
});

async function pushGyroConfig() {
  const sens = Number(gyroSensRange.value || 1.0);
  gyroSensVal.textContent = `${sens.toFixed(1)}x`;
  if (!invoke) return;
  try {
    renderStatus(
      await invoke("set_gyro_config", {
        mode: gyroModeSelect.value,
        activation: gyroActivationSelect.value,
        sensitivity: sens,
        invertX: gyroInvertX.checked,
        invertY: gyroInvertY.checked,
      })
    );
  } catch (err) {
    showError(String(err));
  }
}

gyroModeSelect.addEventListener("change", pushGyroConfig);
gyroActivationSelect.addEventListener("change", pushGyroConfig);
gyroSensRange.addEventListener("input", pushGyroConfig);
gyroInvertX.addEventListener("change", pushGyroConfig);
gyroInvertY.addEventListener("change", pushGyroConfig);

for (const sel of paddleSelects) {
  sel?.addEventListener("change", async () => {
    if (!invoke) return;
    try {
      const bindings = paddleSelects.map((s) => s.value);
      renderStatus(await invoke("set_paddle_bindings", { bindings }));
    } catch (err) {
      showError(String(err));
    }
  });
}

document.getElementById("win-min").addEventListener("click", () => {
  appWindow?.minimize?.();
});
document.getElementById("win-max").addEventListener("click", () => {
  appWindow?.toggleMaximize?.();
});
document.getElementById("win-hide").addEventListener("click", () => {
  appWindow?.hide?.();
});
document.querySelector(".top-header").addEventListener("dblclick", (e) => {
  if (!e.target.closest("button")) {
    appWindow?.toggleMaximize?.();
  }
});

setInterval(refreshStatus, isSettingsWindow ? 250 : 33);
refreshStatus();

const startupSplash = document.getElementById("startup-splash");
if (startupSplash) {
  if (isSettingsWindow) {
    startupSplash.remove();
  } else {
    setTimeout(() => {
      startupSplash.classList.add("fade-out");
      setTimeout(() => startupSplash.remove(), 300);
    }, 750);
  }
}
