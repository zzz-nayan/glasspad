use std::fmt::Write as _;
use std::io::{self, Write};
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use glasspad_core::backend::mock::MockBackend;
use glasspad_core::{
    detect_lan_ipv4, CanonicalButton, CanonicalState, CoreEngine, EngineSnapshot, MappingProfile,
    NetConfig, NetHandle, SecurityMode, SecuritySnapshot, TargetKind, TargetPolicy, TouchSample,
    TrustStore,
};

use crate::cli::{MonitorArgs, MonitorLayout, PresetKind};
use crate::commands::{install_ctrlc_flag, profile::load_profile_or_preset};

// ANSI helpers matching Glasspad's charcoal + warm beige leather + Signal Orange palette
const RESET: &str = "\x1b[0m";
const DIM: &str = "\x1b[38;2;130;134;142m";
const SHELL: &str = "\x1b[38;2;175;172;165m";
const LABEL: &str = "\x1b[38;2;235;230;219m";
const ACTIVE_BTN: &str = "\x1b[1;38;2;26;25;23;48;2;235;230;219m"; // warm beige pill + dark ink
const ORANGE: &str = "\x1b[1;38;2;255;84;31m";
const ORANGE_BG: &str = "\x1b[1;38;2;255;255;255;48;2;255;84;31m";
const CYAN_SOFT: &str = "\x1b[38;2;138;180;248m";

pub fn execute(args: MonitorArgs) -> Result<(), String> {
    let mut mapping = if args.raw {
        MappingProfile::with_deadzone(0.0)
    } else {
        load_profile_or_preset(args.profile.as_deref(), PresetKind::Default)?
    };
    if let Some(mode) = args.gyro_aim {
        mapping.gyro.mode = mode.into();
    }
    if let Some(sens) = args.gyro_sens {
        mapping.gyro.sensitivity = sens.clamp(0.2, 4.0);
    }
    if let Some(act) = args.gyro_activation {
        mapping.gyro.activation = act.into();
    }
    let profile_name = if args.raw {
        "raw (0% dz)".to_string()
    } else {
        mapping.name.clone()
    };

    let initial_target = match args.layout {
        MonitorLayout::Xbox => TargetKind::XboxSeries,
        MonitorLayout::Auto | MonitorLayout::Ps => TargetKind::DualShock4,
    };

    let (net, event_rx) = NetHandle::start(NetConfig::on_port(args.port))
        .map_err(|e| format!("failed to bind port {}: {e}", args.port))?;
    let mut engine = CoreEngine::start_with_factory_and_trust(
        net,
        event_rx,
        Box::new(MockBackend::new(initial_target)),
        None,
        TargetPolicy::FollowClient,
        mapping,
        TrustStore::default_path(),
    );

    if args.encrypted {
        engine
            .set_security_mode(SecurityMode::Encrypted)
            .map_err(|e| e.to_string())?;
    } else if let Some(sec) = args.security {
        engine
            .set_security_mode(sec.into())
            .map_err(|e| e.to_string())?;
    }

    let running = install_ctrlc_flag();
    let lan_ip = detect_lan_ipv4()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());

    let _screen = ScreenGuard::enter();

    while running.load(Ordering::Relaxed) {
        let snap = engine.snapshot();
        let sec = engine.security_snapshot();
        let frame = render_monitor_frame(
            &snap,
            &sec,
            &lan_ip,
            args.port,
            args.raw,
            args.layout,
            &profile_name,
        );

        let mut stdout = io::stdout().lock();
        let _ = stdout.write_all(frame.as_bytes());
        let _ = stdout.flush();

        thread::sleep(Duration::from_millis(33));
    }

    drop(_screen);
    println!("Monitor stopped.");
    engine.shutdown();
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualLayout {
    PlayStation,
    Xbox,
}

pub fn resolve_visual_layout(pref: MonitorLayout, snap: &EngineSnapshot) -> VisualLayout {
    match pref {
        MonitorLayout::Ps => VisualLayout::PlayStation,
        MonitorLayout::Xbox => VisualLayout::Xbox,
        MonitorLayout::Auto => match snap.client_target_hint.unwrap_or(snap.target) {
            TargetKind::DualShock4 | TargetKind::DualSense => VisualLayout::PlayStation,
            TargetKind::Xbox360 | TargetKind::XboxSeries | TargetKind::SwitchPro => {
                VisualLayout::Xbox
            }
        },
    }
}

pub fn render_monitor_frame(
    snap: &EngineSnapshot,
    sec: &SecuritySnapshot,
    lan_ip: &str,
    port: u16,
    raw: bool,
    layout_pref: MonitorLayout,
    profile_name: &str,
) -> String {
    let layout = resolve_visual_layout(layout_pref, snap);
    let st = snap.latest_state;
    let is_ps = layout == VisualLayout::PlayStation;

    let mut out = String::with_capacity(4096);
    out.push_str("\x1b[H");

    // Header Bar
    let conn_badge = if snap.connected {
        let dev = sec
            .connected_device_name
            .as_deref()
            .or_else(|| snap.client.as_ref().map(|_| "Phone"))
            .unwrap_or("Phone");
        let addr = snap
            .client
            .map(|c| c.addr.ip().to_string())
            .unwrap_or_else(|| "-".to_string());
        format!("{ORANGE}● CONNECTED{RESET} {LABEL}{dev}{RESET} {DIM}({addr}){RESET}")
    } else {
        format!("{DIM}○ STANDBY{RESET}   {LABEL}{lan_ip}:{port}{RESET}")
    };

    let layout_tag = match layout_pref {
        MonitorLayout::Auto => {
            if is_ps {
                "PS4/PS5 (AUTO)"
            } else {
                "XBOX (AUTO)"
            }
        }
        MonitorLayout::Ps => "PS4/PS5",
        MonitorLayout::Xbox => "XBOX",
    };

    let sec_tag = match sec.mode {
        SecurityMode::Free => format!("{DIM}FREE{RESET}"),
        SecurityMode::Encrypted => format!("{ORANGE}ENC ({}){RESET}", sec.pairing_code),
    };

    let lightbar_tag = match (is_ps, snap.lightbar) {
        (true, Some([r, g, b])) => {
            format!("  │  \x1b[38;2;{r};{g};{b}m●{RESET} {DIM}LED({r},{g},{b}){RESET}")
        }
        _ => String::new(),
    };

    let _ = writeln!(
        out,
        "  {ORANGE}GLASSPAD{RESET} {LABEL}MONITOR{RESET}  │  {conn_badge}  │  {sec_tag}{lightbar_tag}\x1b[K"
    );
    let _ = writeln!(
        out,
        "  {DIM}RATE:{RESET} {LABEL}{:>4} Hz{RESET}  {DIM}DROP:{RESET} {LABEL}{:>3}{RESET}  {DIM}LAYOUT:{RESET} {CYAN_SOFT}{:<14}{RESET}  {DIM}PROFILE:{RESET} {LABEL}{}{RESET}\x1b[K",
        snap.packet_rate_hz,
        snap.dropped_packets,
        layout_tag,
        profile_name,
    );
    let _ = writeln!(
        out,
        "{DIM}  ──────────────────────────────────────────────────────────────────{RESET}\x1b[K"
    );

    // Analog Triggers & Shoulder Bumpers (aligned with 60-col controller body starting at col 4)
    let (lt_lbl, rt_lbl, lb_lbl, rb_lbl) = if is_ps {
        ("L2", "R2", " L1 ", " R1 ")
    } else {
        ("LT", "RT", " LB ", " RB ")
    };

    let l2_bar = render_trigger_bar(st.lt, false);
    let r2_bar = render_trigger_bar(st.rt, true);
    let l1_btn = style_box(lb_lbl, st.is_pressed(CanonicalButton::L1));
    let r1_btn = style_box(rb_lbl, st.is_pressed(CanonicalButton::R1));

    let _ = writeln!(
        out,
        "     {LABEL}{lt_lbl}{RESET} {l2_bar} {LABEL}{:>3}{RESET}                {LABEL}{:>3}{RESET} {r2_bar} {LABEL}{rt_lbl}{RESET}\x1b[K",
        st.lt, st.rt
    );
    let _ = writeln!(
        out,
        "         {l1_btn}                                        {r1_btn}\x1b[K"
    );

    if is_ps {
        render_playstation_body(&mut out, &st);
    } else {
        render_xbox_body(&mut out, &st);
    }

    // Active Button Chords & Telemetry Footer
    let pressed: Vec<&'static str> = CanonicalButton::ALL
        .iter()
        .copied()
        .filter(|b| st.is_pressed(*b))
        .map(|b| button_label(b, is_ps))
        .collect();
    let active_str = if pressed.is_empty() {
        format!("{DIM}none{RESET}")
    } else {
        format!("{ORANGE}{}{RESET}", pressed.join(" + "))
    };

    let tp_line = if is_ps {
        match st.touchpad {
            Some(tp) if tp.active => format!(
                "{ORANGE}TOUCH ({:>4}, {:>3}) id:{}{}",
                tp.x,
                tp.y,
                tp.tracking_id,
                if tp.clicked { " [CLICK]" } else { "" }
            ),
            Some(tp) if tp.clicked => format!("{ORANGE}TOUCH [CLICK]{RESET}"),
            _ => format!("{DIM}TOUCH idle{RESET}"),
        }
    } else {
        format!(
            "{DIM}L3:{RESET}{}  {DIM}R3:{RESET}{}",
            if st.is_pressed(CanonicalButton::L3) {
                format!("{ORANGE}●{RESET}")
            } else {
                format!("{DIM}○{RESET}")
            },
            if st.is_pressed(CanonicalButton::R3) {
                format!("{ORANGE}●{RESET}")
            } else {
                format!("{DIM}○{RESET}")
            },
        )
    };

    let imu_line = match st.imu {
        Some(imu) => format!(
            "{CYAN_SOFT}GYRO ({:>6},{:>6},{:>6}){RESET}",
            imu.gyro_x, imu.gyro_y, imu.gyro_z
        ),
        None => format!("{DIM}GYRO off{RESET}"),
    };

    let _ = writeln!(
        out,
        "{DIM}  ──────────────────────────────────────────────────────────────────{RESET}\x1b[K"
    );
    let _ = writeln!(
        out,
        "  {DIM}LS:{RESET} {LABEL}({:>6},{:>6}){RESET}  {DIM}RS:{RESET} {LABEL}({:>6},{:>6}){RESET}  │  {tp_line}{RESET}\x1b[K",
        st.lx, st.ly, st.rx, st.ry
    );
    let _ = writeln!(
        out,
        "  {DIM}BUTTONS:{RESET} {active_str}  {DIM}│  {imu_line}  {DIM}│  MODE: {}  │  Ctrl+C{RESET}\x1b[K",
        if raw { "RAW" } else { "MAPPED" }
    );
    out.push_str("\x1b[J");
    out
}

fn render_playstation_body(out: &mut String, st: &CanonicalState) {
    let tp_rows = render_touchpad_rows(st.touchpad, st.is_pressed(CanonicalButton::Capture));
    let ls_rows = render_stick_well(st.lx, st.ly, st.is_pressed(CanonicalButton::L3), "LS");
    let rs_rows = render_stick_well(st.rx, st.ry, st.is_pressed(CanonicalButton::R3), "RS");
    let dpad_rows = render_dpad_rows(st);
    let face_rows = render_face_rows(st, true);

    let cr = style_pill("CR", st.is_pressed(CanonicalButton::Select));
    let op = style_pill("OP", st.is_pressed(CanonicalButton::Start));
    let ps = style_guide("PS", st.is_pressed(CanonicalButton::Guide));

    // Exact 60-col controller silhouette: outer walls at col 2 and col 61 (58 inner cols)
    let _ = writeln!(
        out,
        "    {SHELL}╭────────────────────────────────────────────────────────╮{RESET}\x1b[K"
    );
    let _ = writeln!(
        out,
        "   {SHELL}╱{RESET}    {}       {}       {}    {SHELL}╲{RESET}\x1b[K",
        dpad_rows[0], tp_rows[0], face_rows[0]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}     {} {cr}  {}  {op} {}     {SHELL}│{RESET}\x1b[K",
        dpad_rows[1], tp_rows[1], face_rows[1]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}     {}       {}       {}     {SHELL}│{RESET}\x1b[K",
        dpad_rows[2], tp_rows[2], face_rows[2]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}                       {}                       {SHELL}│{RESET}\x1b[K",
        tp_rows[3]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}          {}        {ps}        {}          {SHELL}│{RESET}\x1b[K",
        ls_rows[0], rs_rows[0]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}          {}                    {}          {SHELL}│{RESET}\x1b[K",
        ls_rows[1], rs_rows[1]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}          {}                    {}          {SHELL}│{RESET}\x1b[K",
        ls_rows[2], rs_rows[2]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}          {}                    {}          {SHELL}│{RESET}\x1b[K",
        ls_rows[3], rs_rows[3]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}          {}                    {}          {SHELL}│{RESET}\x1b[K",
        ls_rows[4], rs_rows[4]
    );
    let _ = writeln!(
        out,
        "   {SHELL}╲               ╭────────────────────────╮               ╱{RESET}\x1b[K"
    );
    let _ = writeln!(
        out,
        "    {SHELL}╰─────────────╯{RESET}                          {SHELL}╰─────────────╯{RESET}\x1b[K"
    );
}

fn render_xbox_body(out: &mut String, st: &CanonicalState) {
    let ls_rows = render_stick_well(st.lx, st.ly, st.is_pressed(CanonicalButton::L3), "LS");
    let rs_rows = render_stick_well(st.rx, st.ry, st.is_pressed(CanonicalButton::R3), "RS");
    let dpad_rows = render_dpad_rows(st);
    let face_rows = render_face_rows(st, false);

    let view = style_pill("VW", st.is_pressed(CanonicalButton::Select));
    let menu = style_pill("MN", st.is_pressed(CanonicalButton::Start));
    let xb = style_guide("XB", st.is_pressed(CanonicalButton::Guide));
    let share = style_pill("SH", st.is_pressed(CanonicalButton::Capture));

    // Exact 60-col Xbox asymmetric controller silhouette (58 inner cols)
    let _ = writeln!(
        out,
        "    {SHELL}╭────────────────────────────────────────────────────────╮{RESET}\x1b[K"
    );
    let _ = writeln!(
        out,
        "   {SHELL}╱{RESET}   {}            {xb}            {}     {SHELL}╲{RESET}\x1b[K",
        ls_rows[0], face_rows[0]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}    {}        {view}  {menu}          {}      {SHELL}│{RESET}\x1b[K",
        ls_rows[1], face_rows[1]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}    {}            {share}            {}      {SHELL}│{RESET}\x1b[K",
        ls_rows[2], face_rows[2]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}    {}                                             {SHELL}│{RESET}\x1b[K",
        ls_rows[3]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}    {}        {}           {}      {SHELL}│{RESET}\x1b[K",
        ls_rows[4], dpad_rows[0], rs_rows[0]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}                     {}           {}      {SHELL}│{RESET}\x1b[K",
        dpad_rows[1], rs_rows[1]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}                     {}           {}      {SHELL}│{RESET}\x1b[K",
        dpad_rows[2], rs_rows[2]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}                                           {}      {SHELL}│{RESET}\x1b[K",
        rs_rows[3]
    );
    let _ = writeln!(
        out,
        "  {SHELL}│{RESET}                                           {}      {SHELL}│{RESET}\x1b[K",
        rs_rows[4]
    );
    let _ = writeln!(
        out,
        "   {SHELL}╲               ╭────────────────────────╮               ╱{RESET}\x1b[K"
    );
    let _ = writeln!(
        out,
        "    {SHELL}╰─────────────╯{RESET}                          {SHELL}╰─────────────╯{RESET}\x1b[K"
    );
}

/// 12-col wide x 4-row tall Touchpad widget (10 inner cols x 2 inner rows).
fn render_touchpad_rows(touch: Option<TouchSample>, capture_pressed: bool) -> [String; 4] {
    let clicked = capture_pressed || touch.map(|t| t.clicked).unwrap_or(false);
    let active = touch.map(|t| t.active).unwrap_or(false);
    let border = if clicked { ORANGE } else { SHELL };

    let dot_col = touch.map(|t| ((t.x as usize * 9) / 1919).min(9));
    let dot_row = touch.map(|t| ((t.y as usize) / 471).min(1));

    let top = if clicked {
        format!("{border}╭─CLICKED──╮{RESET}")
    } else {
        format!("{border}╭─TOUCHPAD─╮{RESET}")
    };

    let build_row = |r: usize| -> String {
        let mut s = format!("{border}│{RESET}");
        for c in 0..10 {
            if active && dot_row == Some(r) && dot_col == Some(c) {
                s.push_str(ORANGE);
                s.push('◎');
                s.push_str(RESET);
            } else {
                s.push_str(DIM);
                s.push('·');
                s.push_str(RESET);
            }
        }
        s.push_str(border);
        s.push('│');
        s.push_str(RESET);
        s
    };

    let bottom = format!("{border}╰──────────╯{RESET}");
    [top, build_row(0), build_row(1), bottom]
}

/// 9-col wide x 5-row tall 2D Analog Stick well.
fn render_stick_well(x: i16, y: i16, clicked: bool, name: &str) -> [String; 5] {
    let norm_x = (x as f32 / 32767.0).clamp(-1.0, 1.0);
    let norm_y = (y as f32 / 32767.0).clamp(-1.0, 1.0);
    let col = ((norm_x + 1.0) * 3.0).round().clamp(0.0, 6.0) as usize;
    let row = ((1.0 - norm_y) * 1.0).round().clamp(0.0, 2.0) as usize;
    let moved = x.unsigned_abs() > 1500 || y.unsigned_abs() > 1500 || clicked;

    let border = if clicked { ORANGE } else { SHELL };
    let top = if clicked {
        format!("{border}╭─{name}[C]─╮{RESET}")
    } else {
        format!("{border}╭──{name}───╮{RESET}")
    };

    let make_row = |r: usize| -> String {
        let mut s = format!("{border}│{RESET}");
        for c in 0..7 {
            if r == row && c == col {
                if clicked {
                    s.push_str(ORANGE);
                    s.push('◉');
                } else if moved {
                    s.push_str(LABEL);
                    s.push('●');
                } else {
                    s.push_str(LABEL);
                    s.push('○');
                }
                s.push_str(RESET);
            } else if r == 1 && c == 3 {
                s.push_str(DIM);
                s.push('+');
                s.push_str(RESET);
            } else {
                s.push(' ');
            }
        }
        s.push_str(border);
        s.push('│');
        s.push_str(RESET);
        s
    };

    let bot = format!("{border}╰───────╯{RESET}");
    [top, make_row(0), make_row(1), make_row(2), bot]
}

/// Fixed 11-col wide x 3-row tall D-Pad cross.
fn render_dpad_rows(st: &CanonicalState) -> [String; 3] {
    let up = style_pill("▲", st.is_pressed(CanonicalButton::DpadUp));
    let dn = style_pill("▼", st.is_pressed(CanonicalButton::DpadDown));
    let lt = style_pill("◄", st.is_pressed(CanonicalButton::DpadLeft));
    let rt = style_pill("►", st.is_pressed(CanonicalButton::DpadRight));
    [
        format!("    {up}    "),
        format!(" {lt} {DIM}┼{RESET} {rt} "),
        format!("    {dn}    "),
    ]
}

/// Fixed 11-col wide x 3-row tall face diamond.
fn render_face_rows(st: &CanonicalState, is_ps: bool) -> [String; 3] {
    let (n, w, e, s) = if is_ps {
        ("△", "□", "○", "✕")
    } else {
        ("Y", "X", "B", "A")
    };
    let n_btn = style_pill(n, st.is_pressed(CanonicalButton::North));
    let w_btn = style_pill(w, st.is_pressed(CanonicalButton::West));
    let e_btn = style_pill(e, st.is_pressed(CanonicalButton::East));
    let s_btn = style_pill(s, st.is_pressed(CanonicalButton::South));
    [
        format!("    {n_btn}    "),
        format!(" {w_btn}   {e_btn} "),
        format!("    {s_btn}    "),
    ]
}

fn render_trigger_bar(value: u8, right_to_left: bool) -> String {
    let filled = (((value as usize) * 10 + 127) / 255).min(10);
    let empty = 10 - filled;
    let color = if value >= 240 { ORANGE } else { LABEL };
    if right_to_left {
        format!(
            "{SHELL}[{DIM}{}{color}{}{SHELL}]{RESET}",
            "░".repeat(empty),
            "█".repeat(filled)
        )
    } else {
        format!(
            "{SHELL}[{color}{}{DIM}{}{SHELL}]{RESET}",
            "█".repeat(filled),
            "░".repeat(empty)
        )
    }
}

fn style_box(label: &str, pressed: bool) -> String {
    if pressed {
        format!("{ACTIVE_BTN}[{label}]{RESET}")
    } else {
        format!("{SHELL}[{LABEL}{label}{SHELL}]{RESET}")
    }
}

fn style_pill(glyph: &str, pressed: bool) -> String {
    if pressed {
        format!("{ACTIVE_BTN}[{glyph}]{RESET}")
    } else {
        format!("{DIM}[{LABEL}{glyph}{DIM}]{RESET}")
    }
}

fn style_guide(label: &str, pressed: bool) -> String {
    if pressed {
        format!("{ORANGE_BG}({label}){RESET}")
    } else {
        format!("{SHELL}({LABEL}{label}{SHELL}){RESET}")
    }
}

fn button_label(btn: CanonicalButton, is_ps: bool) -> &'static str {
    match btn {
        CanonicalButton::DpadUp => "UP",
        CanonicalButton::DpadDown => "DOWN",
        CanonicalButton::DpadLeft => "LEFT",
        CanonicalButton::DpadRight => "RIGHT",
        CanonicalButton::Start => if is_ps { "OPTIONS" } else { "MENU" },
        CanonicalButton::Select => if is_ps { "CREATE" } else { "VIEW" },
        CanonicalButton::L3 => "L3",
        CanonicalButton::R3 => "R3",
        CanonicalButton::L1 => if is_ps { "L1" } else { "LB" },
        CanonicalButton::R1 => if is_ps { "R1" } else { "RB" },
        CanonicalButton::Guide => if is_ps { "PS" } else { "XBOX" },
        CanonicalButton::Capture => if is_ps { "TOUCH" } else { "SHARE" },
        CanonicalButton::South => if is_ps { "CROSS" } else { "A" },
        CanonicalButton::East => if is_ps { "CIRCLE" } else { "B" },
        CanonicalButton::West => if is_ps { "SQUARE" } else { "X" },
        CanonicalButton::North => if is_ps { "TRIANGLE" } else { "Y" },
        CanonicalButton::Paddle1 => "P1",
        CanonicalButton::Paddle2 => "P2",
        CanonicalButton::Paddle3 => "P3",
        CanonicalButton::Paddle4 => "P4",
    }
}

struct ScreenGuard;

impl ScreenGuard {
    fn enter() -> Self {
        enable_windows_console_vt_and_utf8();
        let mut stdout = io::stdout();
        let _ = stdout.write_all(b"\x1b[?1049h\x1b[?25l\x1b[2J\x1b[H");
        let _ = stdout.flush();
        Self
    }
}

impl Drop for ScreenGuard {
    fn drop(&mut self) {
        let mut stdout = io::stdout();
        let _ = stdout.write_all(b"\x1b[0m\x1b[?25h\x1b[?1049l");
        let _ = stdout.flush();
    }
}

#[cfg(windows)]
fn enable_windows_console_vt_and_utf8() {
    const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> isize;
        fn GetConsoleMode(h_console_handle: isize, lp_mode: *mut u32) -> i32;
        fn SetConsoleMode(h_console_handle: isize, dw_mode: u32) -> i32;
        fn SetConsoleOutputCP(w_code_page_id: u32) -> i32;
    }
    unsafe {
        let _ = SetConsoleOutputCP(65001);
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle != 0 && handle != -1 {
            let mut mode = 0u32;
            if GetConsoleMode(handle, &mut mode) != 0 {
                let _ = SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
        }
    }
}

#[cfg(not(windows))]
fn enable_windows_console_vt_and_utf8() {}

#[cfg(test)]
mod tests {
    use super::*;
    use glasspad_core::{CanonicalButton, TouchSample};

    fn sample_snapshot(target: TargetKind, hint: Option<TargetKind>) -> EngineSnapshot {
        let mut latest_state = CanonicalState::default();
        latest_state.set_button(CanonicalButton::South, true);
        latest_state.lx = 32767;
        latest_state.lt = 200;
        latest_state.touchpad = Some(TouchSample {
            active: true,
            clicked: true,
            tracking_id: 1,
            x: 960,
            y: 470,
        });
        EngineSnapshot {
            target,
            client_target_hint: hint,
            policy: TargetPolicy::FollowClient,
            connected: true,
            client: None,
            packet_rate_hz: 240,
            dropped_packets: 0,
            lightbar: None,
            latest_state,
        }
    }

    fn sample_security() -> SecuritySnapshot {
        SecuritySnapshot {
            mode: SecurityMode::Free,
            pairing_code: String::new(),
            code_expires_in_secs: 0,
            pair_uri: String::new(),
            qr_svg: String::new(),
            pending_approvals: Vec::new(),
            trusted_devices: Vec::new(),
            connected_device_id: None,
            connected_device_name: Some("Pixel 9".to_string()),
        }
    }

    fn strip_ansi(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                for next in chars.by_ref() {
                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn renders_playstation_and_xbox_ascii_layouts_with_aligned_edges() {
        let ps_snap = sample_snapshot(TargetKind::DualShock4, Some(TargetKind::DualShock4));
        let ps_frame = render_monitor_frame(
            &ps_snap,
            &sample_security(),
            "192.168.1.39",
            5555,
            false,
            MonitorLayout::Auto,
            "default",
        );
        let ps_plain = strip_ansi(&ps_frame);
        eprintln!("--- PLAYSTATION ---\n{ps_plain}");
        assert!(ps_plain.contains("CLICKED"));
        assert!(ps_plain.contains("CROSS"));
        assert!(ps_plain.contains("240 Hz"));

        // Verify middle controller body rows align cleanly on the right edge (column 61)
        for line in ps_plain.lines().filter(|l| l.trim_start().starts_with('│') && l.trim_end().ends_with('│')) {
            let right_idx = line.char_indices().rfind(|&(_, ch)| ch == '│').unwrap().0;
            let visible_col = line[..right_idx].chars().count();
            assert_eq!(visible_col, 61, "misaligned PS row: `{line}`");
        }

        let xb_snap = sample_snapshot(TargetKind::XboxSeries, Some(TargetKind::XboxSeries));
        let xb_frame = render_monitor_frame(
            &xb_snap,
            &sample_security(),
            "192.168.1.39",
            5555,
            false,
            MonitorLayout::Auto,
            "default",
        );
        let xb_plain = strip_ansi(&xb_frame);
        eprintln!("--- XBOX ---\n{xb_plain}");
        assert!(xb_plain.contains("(XB)"));
        assert!(xb_plain.contains("[A]"));
        assert!(!xb_plain.contains("CLICKED"));

        for line in xb_plain.lines().filter(|l| l.trim_start().starts_with('│') && l.trim_end().ends_with('│')) {
            let right_idx = line.char_indices().rfind(|&(_, ch)| ch == '│').unwrap().0;
            let visible_col = line[..right_idx].chars().count();
            assert_eq!(visible_col, 61, "misaligned Xbox row: `{line}`");
        }
    }
}
