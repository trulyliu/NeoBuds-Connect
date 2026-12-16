//! Native Linux StatusNotifierItem (SNI / KDE Plasma & AppIndicator) system tray
//! integration using `ksni` over session D-Bus, supporting:
//! - Left-click show/hide window toggling
//! - Mouse-wheel scroll to adjust Ambient Sound level (`-3..=+3`)
//! - Live battery & mode tooltip
//! - Right-click quick controls: 6 ANC modes, Ambient gain submenu (`-3..=+3`),
//!   EQ preset submenu, Game Mode & Dual-Device toggles, Connect/Disconnect/Sync,
//!   Pairing/Shutdown actions, and Quit.

use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use crate::protocol::{AncMode, EqPreset};

/// Commands emitted by the system tray back to the UI thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleWindow,
    ShowWindow,
    HideToTray,
    SetAncMode(AncMode),
    SetAmbientLevel(i8),
    SetEqPreset(EqPreset),
    ToggleGameMode(bool),
    ToggleDualDevice(bool),
    ConnectPreferred,
    Disconnect,
    SyncAll,
    EnterPairing,
    ShutdownEarbuds,
    Quit,
}

/// Snapshot of UI/device state displayed in the tray icon, tooltip, and menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraySnapshot {
    pub device_title: String,
    pub connected: bool,
    pub left_pct: Option<u8>,
    pub right_pct: Option<u8>,
    pub anc_mode: AncMode,
    pub ambient_level: i8,
    pub eq_preset: EqPreset,
    pub game_mode: bool,
    pub dual_device: bool,
    pub active_codec: Option<String>,
    pub window_hidden: bool,
}

impl Default for TraySnapshot {
    fn default() -> Self {
        Self {
            device_title: "NeoBuds Evo".to_string(),
            connected: false,
            left_pct: None,
            right_pct: None,
            anc_mode: AncMode::Ambient,
            ambient_level: 3,
            eq_preset: EqPreset::Classic,
            game_mode: false,
            dual_device: false,
            active_codec: None,
            window_hidden: false,
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use super::*;
    use ksni::menu::{CheckmarkItem, MenuItem, RadioGroup, RadioItem, StandardItem, SubMenu};
    use ksni::{Category, Icon, Orientation, Status, ToolTip, Tray, TrayMethods};
    use std::sync::mpsc::Sender;
    use tokio::sync::mpsc as tokio_mpsc;

    const AMBIENT_LEVELS_DESC: [i8; 7] = [3, 2, 1, 0, -1, -2, -3];

    enum TrayMsg {
        Update(TraySnapshot),
        Shutdown,
    }

    struct EarbudTray {
        state: TraySnapshot,
        cmd_tx: Sender<TrayCommand>,
        repaint: Arc<dyn Fn() + Send + Sync>,
    }

    impl EarbudTray {
        fn send_cmd(&self, cmd: TrayCommand) {
            let _ = self.cmd_tx.send(cmd);
            (self.repaint)();
        }

        fn status_summary(&self) -> String {
            if !self.state.connected {
                return "未连接蓝牙耳机".to_string();
            }
            let l = self
                .state
                .left_pct
                .map(|v| format!("{v}%"))
                .unwrap_or_else(|| "离线".to_string());
            let r = self
                .state
                .right_pct
                .map(|v| format!("{v}%"))
                .unwrap_or_else(|| "离线".to_string());
            let mode_str = if self.state.anc_mode == AncMode::Ambient {
                let sign = if self.state.ambient_level > 0 { "+" } else { "" };
                format!("环境声 ({sign}{})", self.state.ambient_level)
            } else {
                self.state.anc_mode.label_zh().to_string()
            };
            if let Some(ref codec) = self.state.active_codec {
                format!("已连接 · 左耳 {l}  右耳 {r} · {mode_str} · {codec}")
            } else {
                format!("已连接 · 左耳 {l}  右耳 {r} · {mode_str}")
            }
        }
    }

    impl Tray for EarbudTray {
        fn id(&self) -> String {
            "neobuds-evo-pc".to_string()
        }

        fn category(&self) -> Category {
            Category::Hardware
        }

        fn status(&self) -> Status {
            Status::Active
        }

        fn title(&self) -> String {
            self.state.device_title.clone()
        }

        fn icon_pixmap(&self) -> Vec<Icon> {
            vec![render_earbud_tray_icon(self.state.connected)]
        }

        fn tool_tip(&self) -> ToolTip {
            ToolTip {
                icon_name: String::new(),
                icon_pixmap: vec![],
                title: self.state.device_title.clone(),
                description: self.status_summary(),
            }
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            self.send_cmd(TrayCommand::ToggleWindow);
        }

        fn secondary_activate(&mut self, _x: i32, _y: i32) {
            self.send_cmd(TrayCommand::ToggleWindow);
        }

        fn scroll(&mut self, delta: i32, _orientation: Orientation) {
            if !self.state.connected || delta == 0 {
                return;
            }
            // Scroll up/down over tray icon adjusts ambient sound gain (-3..=+3)
            let step: i8 = if delta > 0 { 1 } else { -1 };
            let next = (self.state.ambient_level + step).clamp(-3, 3);
            if next != self.state.ambient_level || self.state.anc_mode != AncMode::Ambient {
                self.state.anc_mode = AncMode::Ambient;
                self.state.ambient_level = next;
                self.send_cmd(TrayCommand::SetAmbientLevel(next));
            }
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            let toggle_label = if self.state.window_hidden {
                "显示主窗口".to_string()
            } else {
                "隐藏到托盘".to_string()
            };
            let is_hidden = self.state.window_hidden;
            let connected = self.state.connected;

            let selected_anc = AncMode::ALL
                .iter()
                .position(|&m| m == self.state.anc_mode)
                .unwrap_or(3);

            let selected_ambient = AMBIENT_LEVELS_DESC
                .iter()
                .position(|&lvl| lvl == self.state.ambient_level)
                .unwrap_or(0);

            let selected_eq = EqPreset::ALL
                .iter()
                .position(|&eq| eq == self.state.eq_preset)
                .unwrap_or(0);

            let ambient_sign = if self.state.ambient_level > 0 { "+" } else { "" };
            let ambient_submenu_label = format!("环境声等级 ({ambient_sign}{})", self.state.ambient_level);
            let eq_submenu_label = format!("音效模式 ({})", self.state.eq_preset.label_zh());

            let next_game = !self.state.game_mode;
            let next_dual = !self.state.dual_device;

            let mut items: Vec<MenuItem<Self>> = vec![
                StandardItem {
                    label: toggle_label,
                    activate: Box::new(move |this: &mut Self| {
                        if is_hidden {
                            this.send_cmd(TrayCommand::ShowWindow);
                        } else {
                            this.send_cmd(TrayCommand::HideToTray);
                        }
                    }),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: self.status_summary(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                RadioGroup {
                    selected: selected_anc,
                    select: Box::new(|this: &mut Self, idx: usize| {
                        if let Some(&mode) = AncMode::ALL.get(idx) {
                            this.state.anc_mode = mode;
                            this.send_cmd(TrayCommand::SetAncMode(mode));
                        }
                    }),
                    options: AncMode::ALL
                        .iter()
                        .map(|mode| RadioItem {
                            label: mode.label_zh().to_string(),
                            enabled: connected,
                            ..Default::default()
                        })
                        .collect(),
                }
                .into(),
                SubMenu {
                    label: ambient_submenu_label,
                    enabled: connected,
                    submenu: vec![RadioGroup {
                        selected: selected_ambient,
                        select: Box::new(|this: &mut Self, idx: usize| {
                            if let Some(&lvl) = AMBIENT_LEVELS_DESC.get(idx) {
                                this.state.anc_mode = AncMode::Ambient;
                                this.state.ambient_level = lvl;
                                this.send_cmd(TrayCommand::SetAmbientLevel(lvl));
                            }
                        }),
                        options: AMBIENT_LEVELS_DESC
                            .iter()
                            .map(|&lvl| {
                                let label = if lvl > 0 {
                                    format!("+{lvl}")
                                } else {
                                    format!("{lvl}")
                                };
                                RadioItem {
                                    label,
                                    enabled: connected,
                                    ..Default::default()
                                }
                            })
                            .collect(),
                    }
                    .into()],
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                SubMenu {
                    label: eq_submenu_label,
                    enabled: connected,
                    submenu: vec![RadioGroup {
                        selected: selected_eq,
                        select: Box::new(|this: &mut Self, idx: usize| {
                            if let Some(&preset) = EqPreset::ALL.get(idx) {
                                this.state.eq_preset = preset;
                                this.send_cmd(TrayCommand::SetEqPreset(preset));
                            }
                        }),
                        options: EqPreset::ALL
                            .iter()
                            .map(|preset| RadioItem {
                                label: preset.label_zh().to_string(),
                                enabled: connected,
                                ..Default::default()
                            })
                            .collect(),
                    }
                    .into()],
                    ..Default::default()
                }
                .into(),
                CheckmarkItem {
                    label: "游戏模式 (低延迟)".to_string(),
                    enabled: connected,
                    checked: self.state.game_mode,
                    activate: Box::new(move |this: &mut Self| {
                        this.state.game_mode = next_game;
                        this.send_cmd(TrayCommand::ToggleGameMode(next_game));
                    }),
                    ..Default::default()
                }
                .into(),
                CheckmarkItem {
                    label: "双设备连接".to_string(),
                    enabled: connected,
                    checked: self.state.dual_device,
                    activate: Box::new(move |this: &mut Self| {
                        this.state.dual_device = next_dual;
                        this.send_cmd(TrayCommand::ToggleDualDevice(next_dual));
                    }),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
            ];

            if connected {
                items.push(
                    StandardItem {
                        label: "同步耳机状态".to_string(),
                        activate: Box::new(|this: &mut Self| {
                            this.send_cmd(TrayCommand::SyncAll);
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
                items.push(
                    SubMenu {
                        label: "设备控制".to_string(),
                        submenu: vec![
                            StandardItem {
                                label: "断开蓝牙连接".to_string(),
                                activate: Box::new(|this: &mut Self| {
                                    this.send_cmd(TrayCommand::Disconnect);
                                }),
                                ..Default::default()
                            }
                            .into(),
                            StandardItem {
                                label: "进入蓝牙配对".to_string(),
                                activate: Box::new(|this: &mut Self| {
                                    this.send_cmd(TrayCommand::EnterPairing);
                                }),
                                ..Default::default()
                            }
                            .into(),
                            StandardItem {
                                label: "耳机端关机".to_string(),
                                activate: Box::new(|this: &mut Self| {
                                    this.send_cmd(TrayCommand::ShutdownEarbuds);
                                }),
                                ..Default::default()
                            }
                            .into(),
                        ],
                        ..Default::default()
                    }
                    .into(),
                );
            } else {
                items.push(
                    StandardItem {
                        label: "连接蓝牙耳机".to_string(),
                        activate: Box::new(|this: &mut Self| {
                            this.send_cmd(TrayCommand::ConnectPreferred);
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
            }

            items.push(MenuItem::Separator);
            items.push(
                StandardItem {
                    label: "退出应用".to_string(),
                    activate: Box::new(|this: &mut Self| {
                        this.send_cmd(TrayCommand::Quit);
                    }),
                    ..Default::default()
                }
                .into(),
            );

            items
        }
    }

    /// Generate a crisp 32x32 ARGB32 (network byte order) procedural earbud tray icon.
    fn render_earbud_tray_icon(connected: bool) -> Icon {
        const SIZE: usize = 32;
        let mut data = vec![0u8; SIZE * SIZE * 4];

        let put = |buf: &mut [u8], x: i32, y: i32, a: u8, r: u8, g: u8, b: u8| {
            if x < 0 || y < 0 || x >= SIZE as i32 || y >= SIZE as i32 {
                return;
            }
            let idx = ((y as usize) * SIZE + (x as usize)) * 4;
            let sa = a as f32 / 255.0;
            let da = buf[idx] as f32 / 255.0;
            let out_a = sa + da * (1.0 - sa);
            if out_a <= 0.001 {
                return;
            }
            let blend = |sc: u8, dc: u8| -> u8 {
                (((sc as f32 * sa) + (dc as f32 * da * (1.0 - sa))) / out_a)
                    .clamp(0.0, 255.0) as u8
            };
            buf[idx] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
            buf[idx + 1] = blend(r, buf[idx + 1]);
            buf[idx + 2] = blend(g, buf[idx + 2]);
            buf[idx + 3] = blend(b, buf[idx + 3]);
        };

        let cx = 15.5_f32;
        let cy = 15.5_f32;

        // 1. Dark circular matte badge with subtle silver rim
        for y in 0..SIZE as i32 {
            for x in 0..SIZE as i32 {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let d = (dx * dx + dy * dy).sqrt();
                if d <= 14.8 {
                    let edge_aa = (14.8 - d).clamp(0.0, 1.0);
                    let a = (edge_aa * 245.0) as u8;
                    if d >= 13.4 {
                        put(&mut data, x, y, a, 128, 132, 140);
                    } else {
                        put(&mut data, x, y, a, 32, 34, 38);
                    }
                }
            }
        }

        // 2. Stylized paired earbuds silhouette (crisp white)
        for &(bx, dir) in &[(11.2_f32, -1.0_f32), (20.2_f32, 1.0_f32)] {
            for y in 6..25 {
                for x in 5..27 {
                    let xf = x as f32;
                    let yf = y as f32;
                    let hdx = xf - (bx + dir * 0.6);
                    let hdy = yf - 11.2;
                    let hd = (hdx * hdx + hdy * hdy).sqrt();
                    let in_head = hd <= 3.3;

                    let stem_x = bx - dir * 0.8;
                    let in_stem = (xf - stem_x).abs() <= 1.35 && (11.5..=21.8).contains(&yf);

                    if in_head || in_stem {
                        put(&mut data, x, y, 255, 240, 242, 246);
                    }
                }
            }
        }

        // 3. Connection status indicator dot at bottom-right
        let (dr, dg, db) = if connected {
            (83, 196, 86) // Live connected green
        } else {
            (130, 132, 138) // Disconnected gray
        };
        let dot_x = 24.5_f32;
        let dot_y = 24.5_f32;
        for y in 19..31 {
            for x in 19..31 {
                let d = ((x as f32 - dot_x).powi(2) + (y as f32 - dot_y).powi(2)).sqrt();
                if d <= 4.7 && d > 3.5 {
                    let aa = (4.7 - d).clamp(0.0, 1.0);
                    put(&mut data, x, y, (aa * 255.0) as u8, 26, 26, 28);
                } else if d <= 3.5 {
                    let aa = (3.5 - d).clamp(0.0, 1.0);
                    put(&mut data, x, y, (aa * 255.0) as u8, dr, dg, db);
                }
            }
        }

        Icon {
            width: SIZE as i32,
            height: SIZE as i32,
            data,
        }
    }

    pub struct TrayBridge {
        pub rx: Receiver<TrayCommand>,
        msg_tx: tokio_mpsc::UnboundedSender<TrayMsg>,
        last_snapshot: TraySnapshot,
    }

    impl TrayBridge {
        pub fn spawn(repaint: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
            let (cmd_tx, cmd_rx) = mpsc::channel::<TrayCommand>();
            let (msg_tx, mut msg_rx) = tokio_mpsc::unbounded_channel::<TrayMsg>();
            let (ready_tx, ready_rx) = mpsc::channel::<bool>();

            std::thread::Builder::new()
                .name("tray-sni".to_string())
                .spawn(move || {
                    let rt = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => rt,
                        Err(_) => {
                            let _ = ready_tx.send(false);
                            return;
                        }
                    };

                    rt.block_on(async move {
                        let tray = EarbudTray {
                            state: TraySnapshot::default(),
                            cmd_tx,
                            repaint,
                        };

                        let handle = match tray.assume_sni_available(true).spawn().await {
                            Ok(h) => {
                                let _ = ready_tx.send(true);
                                h
                            }
                            Err(_) => {
                                let _ = ready_tx.send(false);
                                return;
                            }
                        };

                        while let Some(msg) = msg_rx.recv().await {
                            match msg {
                                TrayMsg::Update(snapshot) => {
                                    let _ = handle
                                        .update(|t| {
                                            t.state = snapshot;
                                        })
                                        .await;
                                }
                                TrayMsg::Shutdown => {
                                    handle.shutdown().await;
                                    break;
                                }
                            }
                        }
                    });
                })
                .ok()?;

            match ready_rx.recv_timeout(std::time::Duration::from_millis(1500)) {
                Ok(true) => Some(Self {
                    rx: cmd_rx,
                    msg_tx,
                    last_snapshot: TraySnapshot::default(),
                }),
                _ => None,
            }
        }

        pub fn update_state(&mut self, snapshot: TraySnapshot) {
            if snapshot != self.last_snapshot {
                self.last_snapshot = snapshot.clone();
                let _ = self.msg_tx.send(TrayMsg::Update(snapshot));
            }
        }

        pub fn shutdown(&self) {
            let _ = self.msg_tx.send(TrayMsg::Shutdown);
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod fallback_impl {
    use super::*;

    pub struct TrayBridge {
        pub rx: Receiver<TrayCommand>,
    }

    impl TrayBridge {
        pub fn spawn(_repaint: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
            None
        }

        pub fn update_state(&mut self, _snapshot: TraySnapshot) {}

        pub fn shutdown(&self) {}
    }
}

#[cfg(target_os = "linux")]
pub use linux_impl::TrayBridge;

#[cfg(not(target_os = "linux"))]
pub use fallback_impl::TrayBridge;
