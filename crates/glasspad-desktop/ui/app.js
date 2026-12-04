const invoke = window.__TAURI__?.core?.invoke;

function updateStick(dotId, x, y) {
  const dot = document.getElementById(dotId);
  if (!dot) return;
  const nx = Math.max(-1, Math.min(1, x / 32767));
  const ny = Math.max(-1, Math.min(1, y / 32767));
  const px = 50 + nx * 40;
  const py = 50 - ny * 40;
  dot.style.left = `${px}%`;
  dot.style.top = `${py}%`;
}

async function refreshStatus() {
  if (!invoke) return;
  try {
    const status = await invoke("get_status");
    document.getElementById("lan-ip").textContent = status.lan_ip;
    document.getElementById("port").textContent = String(status.port);
    document.getElementById("mode").textContent = status.mode === "ds4" ? "DualShock 4" : "Xbox 360";
    document.getElementById("vigem").textContent = status.vigem_ready ? "Ready" : "Not detected";
    document.getElementById("client").textContent = status.client_addr || "—";

    const badge = document.getElementById("status-badge");
    if (status.connected) {
      badge.textContent = "Connected";
      badge.className = "badge connected";
    } else {
      badge.textContent = "Waiting";
      badge.className = "badge disconnected";
    }

    const gp = status.state;
    updateStick("ls-dot", gp.lx, gp.ly);
    updateStick("rs-dot", gp.rx, gp.ry);
    document.getElementById("l2-val").textContent = String(gp.l2);
    document.getElementById("r2-val").textContent = String(gp.r2);
    document.getElementById("btn-mask").textContent = `0x${gp.buttons.toString(16).padStart(4, "0")}`;
  } catch (_) {
    // Ignore transient IPC errors
  }
}

setInterval(refreshStatus, 50);
refreshStatus();
