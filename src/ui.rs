//! Main application state and egui UI faithfully recreating the dark-mode
//! NeoBuds Evo companion experience (Home, Touch Controls, HD Audio Codec, and Linux Bluetooth Manager).

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, CornerRadius, Sense, Stroke, Vec2,
};

use crate::artwork;
use crate::bluetooth::{
    ActiveAudioCodec, BluetoothBridge, BtDevice, BtEvent, BtRequest, ConnectionState,
};
use crate::protocol::{
    self, AncMode, ControlAction, D8Capabilities, EarSide, EqPreset, GestureSlot, LdacMode,
    LhdcMode, TwsBattery, DEFAULT_ANC_ARRAY_INDEX, DEFAULT_HD_CODEC_GROUP_INDEX,
};
use crate::single_instance::SingleInstanceGuard;
use crate::tray::{TrayBridge, TrayCommand, TraySnapshot};

// Palette matching the dark matte reference UI
const BG_CANVAS: Color32 = Color32::from_rgb(26, 26, 26);
const BG_HEADER: Color32 = Color32::from_rgb(35, 35, 35);
const BG_CARD: Color32 = Color32::from_rgb(39, 39, 41);
const BG_NAV: Color32 = Color32::from_rgb(24, 24, 25);
const BG_CIRCLE_IDLE: Color32 = Color32::from_rgb(47, 48, 50);
const DIVIDER: Color32 = Color32::from_rgb(48, 49, 52);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(240, 240, 242);
const TEXT_MUTED: Color32 = Color32::from_rgb(142, 144, 150);
const TEXT_DIM: Color32 = Color32::from_rgb(112, 114, 120);
const GREEN_DOT: Color32 = Color32::from_rgb(83, 174, 69);
const GRAY_DOT: Color32 = Color32::from_rgb(138, 138, 142);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Controls,
    Codec,
    Device,
}

#[derive(Debug, Clone)]
pub struct PacketLogEntry {
    pub direction: &'static str,
    pub label: String,
    pub hex: String,
}

pub struct ScreenshotConfig {
    pub output_path: PathBuf,
    pub target_frames: u32,
    pub frame_count: u32,
    pub requested: bool,
    pub saved: bool,
}

pub struct EarbudApp {
    bt: BluetoothBridge,
    pub page: Page,

    // Connection & device info
    devices: Vec<BtDevice>,
    conn_state: ConnectionState,
    manual_mac: String,
    device_title: String,
    firmware_version: Option<String>,
    capabilities: D8Capabilities,

    // Home state (Picture 1)
    battery: TwsBattery,
    anc_array_index: u8,
    anc_mode: AncMode,
    ambient_level: i8, // -3..=+3 (wire 3..=9)
    home_carousel_page: usize, // 0..4 (4 dots)

    // EQ / Game / Dual device
    eq_preset: EqPreset,
    game_mode: bool,
    dual_device: bool,

    // Touch / Squeeze Controls state (Picture 2)
    selected_ear: EarSide,
    gestures: HashMap<u8, ControlAction>,
    anc_cycle_masks: HashMap<u8, u8>,
    expanded_gesture: Option<GestureSlot>,

    // HD Audio Codec state (Picture 3) + live negotiated Linux BlueZ A2DP codec
    hd_codec_group: u8,
    ldac_mode: LdacMode,
    lhdc_mode: LhdcMode,
    codec_dirty: bool,
    active_audio_codec: Option<ActiveAudioCodec>,

    // Feedback & packet log
    toast_message: Option<(String, f64)>,
    logs: VecDeque<PacketLogEntry>,

    // System tray, single-instance IPC, and minimize-to-tray state
    tray: Option<TrayBridge>,
    single_instance: Option<SingleInstanceGuard>,
    hidden_to_tray: bool,
    allow_quit: bool,
    minimize_to_tray_on_close: bool,
    restore_guard_frames: u8,
    raise_reset_frames: u8,

    // Optional automated screenshot capture
    screenshot: Option<ScreenshotConfig>,
}

impl EarbudApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        initial_page: Page,
        screenshot_path: Option<PathBuf>,
        single_instance: Option<SingleInstanceGuard>,
    ) -> Self {
        let ctx_clone = cc.egui_ctx.clone();
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            ctx_clone.request_repaint();
        });
        if let Some(ref guard) = single_instance {
            guard.set_repaint_callback(Arc::clone(&repaint));
        }
        let bt = BluetoothBridge::spawn(Arc::clone(&repaint));
        let tray = if screenshot_path.is_none() {
            TrayBridge::spawn(Arc::clone(&repaint))
        } else {
            None
        };

        let mut gestures = HashMap::new();
        // Default values matching live NeoBuds Evo (P0x2D) & Picture 2
        gestures.insert(GestureSlot::LeftDouble as u8, ControlAction::NextTrack);
        gestures.insert(GestureSlot::LeftTriple as u8, ControlAction::PrevTrack);
        gestures.insert(GestureSlot::LeftLong as u8, ControlAction::AncMode);
        gestures.insert(GestureSlot::RightDouble as u8, ControlAction::NextTrack);
        gestures.insert(GestureSlot::RightTriple as u8, ControlAction::PrevTrack);
        gestures.insert(GestureSlot::RightLong as u8, ControlAction::AncMode);

        let mut anc_cycle_masks = HashMap::new();
        anc_cycle_masks.insert(GestureSlot::LeftLong as u8, 0x29); // Deep + Ambient + Off
        anc_cycle_masks.insert(GestureSlot::RightLong as u8, 0x29);

        let screenshot = screenshot_path.map(|output_path| ScreenshotConfig {
            output_path,
            target_frames: 120,
            frame_count: 0,
            requested: false,
            saved: false,
        });

        Self {
            bt,
            page: initial_page,
            devices: Vec::new(),
            conn_state: ConnectionState::Disconnected,
            manual_mac: String::new(),
            device_title: "NeoBuds Evo".to_string(),
            firmware_version: None,
            capabilities: D8Capabilities {
                is_tws: true,
                support_game_mode: true,
                support_in_ear: true,
                support_box_battery: true,
                support_pressure: true,
                support_hires: true,
                support_dual_device: true,
                support_hd_codec: true,
                ..Default::default()
            },
            battery: TwsBattery::default(),
            anc_array_index: DEFAULT_ANC_ARRAY_INDEX,
            anc_mode: AncMode::Ambient,
            ambient_level: 3,
            home_carousel_page: 0,
            eq_preset: EqPreset::Classic,
            game_mode: false,
            dual_device: false,
            selected_ear: EarSide::Left,
            gestures,
            anc_cycle_masks,
            expanded_gesture: None,
            hd_codec_group: DEFAULT_HD_CODEC_GROUP_INDEX,
            ldac_mode: LdacMode::Rate96k,
            lhdc_mode: LhdcMode::Rate192k,
            codec_dirty: false,
            active_audio_codec: None,
            toast_message: None,
            logs: VecDeque::with_capacity(80),
            tray,
            single_instance,
            hidden_to_tray: false,
            allow_quit: false,
            minimize_to_tray_on_close: true,
            restore_guard_frames: 0,
            raise_reset_frames: 0,
            screenshot,
        }
    }

    fn push_log(&mut self, direction: &'static str, label: String, hex: String) {
        if self.logs.len() >= 100 {
            self.logs.pop_back();
        }
        self.logs.push_front(PacketLogEntry {
            direction,
            label,
            hex,
        });
    }

    fn set_toast(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.toast_message = Some((msg.into(), ctx.input(|i| i.time) + 3.0));
    }

    fn send_cmd(&mut self, label: &str, bytes: Vec<u8>) {
        let _ = self.bt.tx.send(BtRequest::SendPacket {
            label: label.to_string(),
            bytes,
        });
    }

    fn drain_bt_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.bt.rx.try_recv() {
            match ev {
                BtEvent::Devices(devs) => {
                    if self.manual_mac.is_empty() {
                        if let Some(first) = devs.first() {
                            self.manual_mac = first.mac.clone();
                        }
                    }
                    self.devices = devs;
                }
                BtEvent::State(st) => {
                    if let ConnectionState::Connected { ref name, .. } = st {
                        if !name.is_empty() {
                            self.device_title = name
                                .trim_start_matches("EDIFIER ")
                                .trim_start_matches("Edifier ")
                                .to_string();
                            if self.device_title.is_empty() {
                                self.device_title = name.clone();
                            }
                        }
                        self.set_toast(ctx, "已连接蓝牙耳机并同步状态");
                    } else if let ConnectionState::Error(ref msg) = st {
                        self.set_toast(ctx, msg.clone());
                    }
                    self.conn_state = st;
                }
                BtEvent::ActiveCodec(codec) => {
                    self.active_audio_codec = codec;
                }
                BtEvent::PacketTx { label, raw } => {
                    self.push_log("TX", label, protocol::to_hex(&raw));
                }
                BtEvent::PacketRx { packet, raw } => {
                    let name = protocol::command_name(packet.command).to_string();
                    self.push_log("RX", name, protocol::to_hex(&raw));
                    self.handle_incoming_packet(&packet);
                }
                BtEvent::Log(msg) => {
                    self.push_log("SYS", msg, String::new());
                }
            }
        }
    }

    fn handle_incoming_packet(&mut self, pkt: &protocol::Packet) {
        let p = &pkt.payload;
        match pkt.command {
            protocol::cmd::DEVICE_FUNCTION_QUERY => {
                self.capabilities = protocol::parse_d8(p);
            }
            protocol::cmd::DEVICE_STATE_QUERY => {
                if let Some(bat) = protocol::parse_tws_battery(p) {
                    self.battery = bat;
                }
            }
            protocol::cmd::BATTERY_QUERY => {
                if let Some(&pct) = p.first() {
                    if pct <= 100 {
                        self.battery.left_pct = Some(pct);
                        self.battery.right_pct = Some(pct);
                    }
                }
            }
            protocol::cmd::ANC_QUERY | protocol::cmd::ANC_SET => {
                if p.len() >= 2 {
                    if p[0] > 0 {
                        self.anc_array_index = p[0];
                    }
                    if let Some(mode) = AncMode::from_byte(p[1]) {
                        self.anc_mode = mode;
                    }
                    if p.len() >= 3 && p[2] >= protocol::AMBIENT_GAIN_WIRE_MIN {
                        self.ambient_level = protocol::ambient_wire_to_display(p[2]);
                    }
                }
            }
            protocol::cmd::CONTROL_QUERY | protocol::cmd::CONTROL_SET => {
                if p.len() >= 2 {
                    let slot = p[0];
                    let action = ControlAction::from_byte(p[1]);
                    self.gestures.insert(slot, action);
                    if p.len() >= 3 {
                        self.anc_cycle_masks.insert(slot, p[2]);
                    }
                }
            }
            protocol::cmd::QUERY_HD_AUDIO_CODEC | protocol::cmd::SET_HD_AUDIO_CODEC => {
                if p.len() >= 3 {
                    if p[0] > 0 {
                        self.hd_codec_group = p[0];
                    }
                    self.ldac_mode = LdacMode::from_byte(p[1]);
                    self.lhdc_mode = LhdcMode::from_byte(p[2]);
                    self.codec_dirty = false;
                }
            }
            protocol::cmd::EQ_QUERY | protocol::cmd::EQ_SET => {
                if let Some(&eq_byte) = p.first() {
                    self.eq_preset = EqPreset::from_byte(eq_byte);
                }
            }
            protocol::cmd::GAME_STATE_QUERY | protocol::cmd::GAME_STATE_SET => {
                if let Some(&v) = p.first() {
                    self.game_mode = v == 1;
                }
            }
            protocol::cmd::ONE_TO_TWO_QUERY | protocol::cmd::ONE_TO_TWO_SET => {
                if let Some(&v) = p.first() {
                    self.dual_device = v == 1;
                }
            }
            protocol::cmd::VERSION_QUERY => {
                if p.len() >= 3 {
                    self.firmware_version = Some(format!("{}.{}.{}", p[0], p[1], p[2]));
                } else if !p.is_empty() {
                    let s = String::from_utf8_lossy(p).trim().to_string();
                    if !s.is_empty() {
                        self.firmware_version = Some(s);
                    }
                }
            }
            _ => {}
        }
    }

    fn connect_preferred_device(&mut self) {
        if let Some(dev) = self.devices.first().cloned() {
            let _ = self.bt.tx.send(BtRequest::Connect {
                mac: dev.mac,
                name: dev.name,
                object_path: Some(dev.object_path),
            });
        } else if !self.manual_mac.trim().is_empty() {
            let mac = self.manual_mac.trim().to_uppercase();
            let _ = self.bt.tx.send(BtRequest::Connect {
                mac: mac.clone(),
                name: format!("NeoBuds Evo ({mac})"),
                object_path: None,
            });
        } else {
            self.page = Page::Device;
            let _ = self.bt.tx.send(BtRequest::ScanDevices);
        }
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        if self.tray.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            return;
        }
        self.hidden_to_tray = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        self.sync_tray_state();
    }

    fn show_from_tray(&mut self, ctx: &egui::Context) {
        self.hidden_to_tray = false;
        self.restore_guard_frames = 12;
        self.raise_reset_frames = 3;
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
            egui::WindowLevel::AlwaysOnTop,
        ));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
        self.sync_tray_state();
    }

    fn quit_app(&mut self, ctx: &egui::Context) {
        self.allow_quit = true;
        if let Some(ref tray) = self.tray {
            tray.shutdown();
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn sync_tray_state(&mut self) {
        let Some(ref mut tray) = self.tray else {
            return;
        };
        let connected = matches!(self.conn_state, ConnectionState::Connected { .. });
        tray.update_state(TraySnapshot {
            device_title: self.device_title.clone(),
            connected,
            left_pct: if connected { self.battery.left_pct } else { None },
            right_pct: if connected { self.battery.right_pct } else { None },
            anc_mode: self.anc_mode,
            ambient_level: self.ambient_level,
            eq_preset: self.eq_preset,
            game_mode: self.game_mode,
            dual_device: self.dual_device,
            active_codec: self.active_audio_codec.as_ref().map(|c| c.summary()),
            window_hidden: self.hidden_to_tray,
        });
    }

    fn handle_tray_and_window_lifecycle(&mut self, ctx: &egui::Context) {
        // Release temporary AlwaysOnTop pulse used to raise window above others
        if self.raise_reset_frames > 0 {
            self.raise_reset_frames -= 1;
            if self.raise_reset_frames == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                    egui::WindowLevel::Normal,
                ));
            } else {
                ctx.request_repaint();
            }
        }

        // Drain any foreground-activation requests from a second app launch
        let mut activations = Vec::new();
        if let Some(ref guard) = self.single_instance {
            while let Some(sig) = guard.try_recv() {
                activations.push(sig);
            }
        }
        for sig in activations {
            if let Some(tab) = sig.requested_tab {
                self.page = match tab.to_ascii_lowercase().as_str() {
                    "controls" | "touch" => Page::Controls,
                    "codec" | "hd" => Page::Codec,
                    "device" | "bt" | "bluetooth" => Page::Device,
                    _ => Page::Home,
                };
            }
            self.show_from_tray(ctx);
        }

        // Drain any commands coming from the system tray icon/menu
        let mut pending = Vec::new();
        if let Some(ref tray) = self.tray {
            while let Ok(cmd) = tray.rx.try_recv() {
                pending.push(cmd);
            }
        }
        for cmd in pending {
            match cmd {
                TrayCommand::ToggleWindow => {
                    if self.hidden_to_tray {
                        self.show_from_tray(ctx);
                    } else {
                        self.hide_to_tray(ctx);
                    }
                }
                TrayCommand::ShowWindow => self.show_from_tray(ctx),
                TrayCommand::HideToTray => self.hide_to_tray(ctx),
                TrayCommand::SetAncMode(mode) => {
                    self.anc_mode = mode;
                    let pkt = protocol::build_set_anc_mode(self.anc_array_index, mode);
                    self.send_cmd(&format!("托盘切换{}", mode.label_zh()), pkt);
                }
                TrayCommand::SetAmbientLevel(new_level) => {
                    let clamped = new_level.clamp(-3, 3);
                    let switched_mode = self.anc_mode != AncMode::Ambient;
                    self.anc_mode = AncMode::Ambient;
                    self.ambient_level = clamped;
                    if switched_mode {
                        let mode_pkt =
                            protocol::build_set_anc_mode(self.anc_array_index, AncMode::Ambient);
                        let gain_pkt =
                            protocol::build_set_ambient_gain(self.anc_array_index, clamped);
                        let _ = self.bt.tx.send(BtRequest::SendPacketSequence(vec![
                            ("托盘切换环境声".to_string(), mode_pkt, 400),
                            (format!("托盘环境声等级 {clamped}"), gain_pkt, 0),
                        ]));
                    } else {
                        let pkt = protocol::build_set_ambient_gain(self.anc_array_index, clamped);
                        self.send_cmd(&format!("托盘环境声等级 {clamped}"), pkt);
                    }
                }
                TrayCommand::SetEqPreset(preset) => {
                    self.eq_preset = preset;
                    self.send_cmd(
                        &format!("托盘设置音效 {}", preset.label_zh()),
                        protocol::build_set_eq(preset),
                    );
                }
                TrayCommand::ToggleGameMode(enabled) => {
                    self.game_mode = enabled;
                    self.send_cmd(
                        if enabled { "托盘开启游戏模式" } else { "托盘关闭游戏模式" },
                        protocol::build_set_game_mode(enabled),
                    );
                }
                TrayCommand::ToggleDualDevice(enabled) => {
                    self.dual_device = enabled;
                    self.send_cmd(
                        if enabled { "托盘开启双设备连接" } else { "托盘关闭双设备连接" },
                        protocol::build_set_dual_device(enabled),
                    );
                }
                TrayCommand::ConnectPreferred => {
                    self.connect_preferred_device();
                }
                TrayCommand::Disconnect => {
                    let _ = self.bt.tx.send(BtRequest::Disconnect);
                }
                TrayCommand::SyncAll => {
                    let _ = self.bt.tx.send(BtRequest::SyncAll);
                }
                TrayCommand::EnterPairing => {
                    self.send_cmd("托盘进入蓝牙配对(0xCF)", protocol::build_repair());
                }
                TrayCommand::ShutdownEarbuds => {
                    self.send_cmd("托盘耳机关机(0xCE)", protocol::build_shutdown());
                }
                TrayCommand::Quit => {
                    self.quit_app(ctx);
                    return;
                }
            }
        }

        // Handle close-to-tray and minimize-to-tray (disabled in automated --screenshot mode)
        if self.screenshot.is_none() && self.tray.is_some() {
            if ctx.input(|i| i.viewport().close_requested()) && !self.allow_quit {
                if self.minimize_to_tray_on_close {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.hide_to_tray(ctx);
                } else if let Some(ref tray) = self.tray {
                    tray.shutdown();
                }
            }

            if self.restore_guard_frames > 0 {
                self.restore_guard_frames -= 1;
            } else if !self.hidden_to_tray
                && ctx.input(|i| i.viewport().minimized) == Some(true)
            {
                self.hide_to_tray(ctx);
            }
        }

        self.sync_tray_state();
    }

    fn handle_screenshot_lifecycle(&mut self, ctx: &egui::Context) {
        let Some(ref mut sc) = self.screenshot else {
            return;
        };

        // Check if screenshot event arrived
        let captured = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(Arc::clone(image)),
                _ => None,
            })
        });

        if let Some(img) = captured {
            if let Some(parent) = sc.output_path.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            let w = img.size[0] as u32;
            let h = img.size[1] as u32;
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for px in &img.pixels {
                rgba.extend_from_slice(&px.to_array());
            }
            if let Some(buf) = image::RgbaImage::from_raw(w, h, rgba) {
                let _ = buf.save(&sc.output_path);
            }
            sc.saved = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        sc.frame_count = sc.frame_count.saturating_add(1);
        ctx.request_repaint();

        if sc.frame_count >= sc.target_frames && !sc.requested {
            sc.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
    }

    // --- UI Rendering ---

    fn render_home(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_rect_before_wrap();
        let width = avail.width();

        // 1. Top Header Bar (height 54, matching Picture 1)
        let (header_rect, _) = ui.allocate_exact_size(Vec2::new(width, 54.0), Sense::hover());
        ui.painter().rect_filled(header_rect, CornerRadius::ZERO, BG_HEADER);

        // Centered device title
        ui.painter().text(
            header_rect.center(),
            Align2::CENTER_CENTER,
            &self.device_title,
            FontId::proportional(20.0),
            TEXT_PRIMARY,
        );

        // Top-left minimize-to-tray button (subtle, balanced with top-right settings icon)
        let tray_rect = Rect::from_center_size(
            Pos2::new(header_rect.left() + 28.0, header_rect.center().y),
            Vec2::new(38.0, 38.0),
        );
        let tray_resp = ui
            .interact(tray_rect, ui.id().with("home_tray_btn"), Sense::click())
            .on_hover_text("最小化到系统托盘");
        let tray_color = if tray_resp.hovered() {
            Color32::WHITE
        } else {
            Color32::from_rgb(168, 170, 176)
        };
        artwork::draw_minimize_to_tray_icon(ui.painter(), tray_rect.center(), 9.2, tray_color);
        if tray_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if tray_resp.clicked() {
            self.hide_to_tray(ui.ctx());
        }

        // Top-right hexagon settings button
        let settings_rect = Rect::from_center_size(
            Pos2::new(header_rect.right() - 28.0, header_rect.center().y),
            Vec2::new(38.0, 38.0),
        );
        let settings_resp = ui.interact(settings_rect, ui.id().with("home_settings_btn"), Sense::click());
        let gear_color = if settings_resp.hovered() {
            Color32::WHITE
        } else {
            Color32::from_rgb(168, 170, 176)
        };
        artwork::draw_hexagon_settings_icon(ui.painter(), settings_rect.center(), 10.5, gear_color);
        if settings_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if settings_resp.clicked() {
            self.page = Page::Device;
        }

        // 2. Hero Canvas (Badges + Floating Earbuds/Case + Right Vertical Ambient Slider)
        // Reserve exact heights for battery (34), spacing (18), carousel (104), dots (28), spacing (10), lower bar (64)
        let hero_height = (avail.height() - 54.0 - 34.0 - 18.0 - 104.0 - 28.0 - 10.0 - 64.0).max(260.0);
        let (hero_rect, _) = ui.allocate_exact_size(Vec2::new(width, hero_height), Sense::hover());

        // Top-left audio badges: reflect the ACTUAL active Linux BlueZ A2DP codec & sample rate
        // (e.g. 48K LDAC / 96K LDAC / 48K SBC), not just earbud firmware capabilities.
        if let Some(ref active) = self.active_audio_codec {
            artwork::draw_audio_badges(
                ui.painter(),
                Pos2::new(hero_rect.left() + 22.0, hero_rect.top() + 18.0),
                active.is_hi_res,
                &active.sample_rate,
                &active.codec_name,
            );
        }

        // Center hero earbuds + case illustration
        let art_rect = Rect::from_center_size(
            Pos2::new(hero_rect.center().x - 8.0, hero_rect.center().y + 16.0),
            Vec2::new((width - 120.0).max(200.0), hero_height - 32.0),
        );
        artwork::draw_hero_earbuds_and_case(
            ui.painter(),
            art_rect,
            self.battery.left_online,
            self.battery.right_online,
            self.battery.case_pct.is_some(),
        );

        // Right-side vertical ambient sound slider capsule (matching Picture 1!)
        let slider_w = 56.0;
        let slider_h = 196.0;
        let slider_rect = Rect::from_center_size(
            Pos2::new(hero_rect.right() - 42.0, hero_rect.center().y + 6.0),
            Vec2::new(slider_w, slider_h),
        );
        self.render_ambient_vertical_slider(ui, slider_rect);

        // 3. Battery Status Row (matching Picture 1: green dot L: 51%, green dot R: 45%, gray dot 充电盒: 离线)
        let (bat_rect, _) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::hover());
        self.render_battery_row(ui.painter(), bat_rect);

        // Subtle spacing before feature strip
        ui.add_space(18.0);

        // 4. Carousel Content Area (4 dots — Dot 0 is the 6 ANC modes matching Picture 1!)
        let carousel_h = 104.0;
        match self.home_carousel_page {
            0 => self.render_anc_mode_row(ui, width, carousel_h),
            1 => self.render_eq_row(ui, width, carousel_h),
            2 => self.render_modes_row(ui, width, carousel_h),
            _ => self.render_tools_row(ui, width, carousel_h),
        }

        // 5. Four Carousel Indicator Dots (matching Picture 1!)
        let (dots_rect, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
        let dot_spacing = 22.0;
        let start_x = dots_rect.center().x - dot_spacing * 1.5;
        for idx in 0..4 {
            let dc = Pos2::new(start_x + (idx as f32) * dot_spacing, dots_rect.center().y);
            let hit = Rect::from_center_size(dc, Vec2::new(18.0, 22.0));
            let resp = ui.interact(hit, ui.id().with(("dot", idx)), Sense::click());
            let active = self.home_carousel_page == idx;
            let col = if active {
                Color32::WHITE
            } else {
                Color32::from_rgb(92, 94, 98)
            };
            ui.painter().circle_filled(dc, 3.6, col);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.home_carousel_page = idx;
            }
        }

        ui.add_space(10.0);

        // 6. Lower Status / Bluetooth Action Strip (flush right above bottom nav, matching Picture 1)
        let bar_h = ui.available_height().max(64.0);
        let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(width, bar_h), Sense::hover());
        ui.painter().rect_filled(bar_rect, CornerRadius::ZERO, BG_CARD);
        ui.painter().line_segment(
            [bar_rect.left_top(), bar_rect.right_top()],
            Stroke::new(1.0, DIVIDER),
        );

        let (status_title, status_sub, dot_col) = match &self.conn_state {
            ConnectionState::Connected { mac, .. } => (
                "已连接蓝牙 SPP".to_string(),
                format!("MAC: {mac}"),
                GREEN_DOT,
            ),
            ConnectionState::Connecting(name) => (
                format!("正在连接 {name}..."),
                "通过 BlueZ SPP 通道".to_string(),
                Color32::from_rgb(230, 180, 70),
            ),
            ConnectionState::Error(err) => (
                "连接未成功（预览模式）".to_string(),
                err.chars().take(28).collect(),
                Color32::from_rgb(220, 95, 90),
            ),
            ConnectionState::Disconnected => {
                if let Some(d) = self.devices.first() {
                    (
                        format!("已配对 · {}", d.name),
                        format!("点击右侧连接 ({})", d.mac),
                        GRAY_DOT,
                    )
                } else {
                    (
                        "预览模式 · 未连接耳机".to_string(),
                        "点击右侧扫描已配对蓝牙耳机".to_string(),
                        GRAY_DOT,
                    )
                }
            }
        };

        // Status dot + text on left
        ui.painter().circle_filled(
            Pos2::new(bar_rect.left() + 24.0, bar_rect.center().y - 7.0),
            4.5,
            dot_col,
        );
        ui.painter().text(
            Pos2::new(bar_rect.left() + 36.0, bar_rect.center().y - 7.0),
            Align2::LEFT_CENTER,
            status_title,
            FontId::proportional(14.5),
            TEXT_PRIMARY,
        );
        ui.painter().text(
            Pos2::new(bar_rect.left() + 22.0, bar_rect.center().y + 12.0),
            Align2::LEFT_CENTER,
            status_sub,
            FontId::proportional(11.5),
            TEXT_MUTED,
        );

        // Right circular Connect / Refresh button (mirrors Picture 1's circular button on the bar!)
        let action_center = Pos2::new(bar_rect.right() - 62.0, bar_rect.center().y);
        let action_rect = Rect::from_center_size(action_center, Vec2::new(40.0, 40.0));
        let action_resp = ui.interact(action_rect, ui.id().with("bar_connect_btn"), Sense::click());
        let is_connected = matches!(self.conn_state, ConnectionState::Connected { .. });
        ui.painter().circle_filled(
            action_center,
            19.0,
            if action_resp.hovered() {
                Color32::from_rgb(66, 68, 72)
            } else {
                Color32::from_rgb(52, 54, 58)
            },
        );
        ui.painter().circle_stroke(
            action_center,
            19.0,
            Stroke::new(1.2, Color32::from_rgb(138, 140, 146)),
        );
        ui.painter().text(
            action_center,
            Align2::CENTER_CENTER,
            if is_connected { "同步" } else { "连接" },
            FontId::proportional(11.5),
            TEXT_PRIMARY,
        );
        if action_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if action_resp.clicked() {
            if is_connected {
                let _ = self.bt.tx.send(BtRequest::SyncAll);
                self.set_toast(ui.ctx(), "正在重新同步耳机设置...");
            } else {
                self.connect_preferred_device();
            }
        }

        // Far-right list button (opens Device Manager / Protocol Log)
        let list_center = Pos2::new(bar_rect.right() - 22.0, bar_rect.center().y);
        let list_rect = Rect::from_center_size(list_center, Vec2::new(30.0, 36.0));
        let list_resp = ui.interact(list_rect, ui.id().with("bar_list_btn"), Sense::click());
        let lc = if list_resp.hovered() {
            Color32::WHITE
        } else {
            TEXT_MUTED
        };
        for dy in [-5.5, 0.0, 5.5] {
            ui.painter().line_segment(
                [
                    Pos2::new(list_center.x - 7.5, list_center.y + dy),
                    Pos2::new(list_center.x + 7.5, list_center.y + dy),
                ],
                Stroke::new(1.6, lc),
            );
        }
        if list_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if list_resp.clicked() {
            self.page = Page::Device;
        }
    }

    fn render_ambient_vertical_slider(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let is_ambient = self.anc_mode == AncMode::Ambient;
        let alpha = if is_ambient { 1.0 } else { 0.35 };
        let dim = |c: Color32| {
            Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * alpha) as u8)
        };

        // Capsule outline
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(28),
            Color32::from_rgba_unmultiplied(32, 33, 36, (180.0 * alpha) as u8),
        );
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(28),
            Stroke::new(1.2, dim(Color32::from_rgb(86, 88, 94))),
            egui::StrokeKind::Inside,
        );

        // Numeric value at top (-3 .. 3)
        ui.painter().text(
            Pos2::new(rect.center().x, rect.top() + 22.0),
            Align2::CENTER_CENTER,
            format!("{}", self.ambient_level),
            FontId::proportional(16.0),
            dim(Color32::WHITE),
        );

        // Track geometry
        let track_top = rect.top() + 44.0;
        let track_bottom = rect.bottom() - 56.0;
        let track_x = rect.center().x;

        // Track interaction area
        let track_hit = Rect::from_min_max(
            Pos2::new(rect.left() + 4.0, track_top - 10.0),
            Pos2::new(rect.right() - 4.0, track_bottom + 10.0),
        );
        let resp = ui.interact(
            track_hit,
            ui.id().with("ambient_vertical_slider"),
            Sense::click_and_drag(),
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if (resp.clicked() || resp.dragged()) && resp.interact_pointer_pos().is_some() {
            let py = resp.interact_pointer_pos().unwrap().y;
            let norm = (1.0 - (py - track_top) / (track_bottom - track_top)).clamp(0.0, 1.0);
            let new_level = ((norm * 6.0).round() as i8) - 3; // -3..=+3
            let switched_mode = self.anc_mode != AncMode::Ambient;
            if new_level != self.ambient_level || switched_mode {
                self.anc_mode = AncMode::Ambient;
                self.ambient_level = new_level;
                if switched_mode {
                    let mode_pkt =
                        protocol::build_set_anc_mode(self.anc_array_index, AncMode::Ambient);
                    let gain_pkt =
                        protocol::build_set_ambient_gain(self.anc_array_index, new_level);
                    let _ = self.bt.tx.send(BtRequest::SendPacketSequence(vec![
                        ("切换环境声".to_string(), mode_pkt, 400),
                        (format!("环境声等级 {new_level}"), gain_pkt, 0),
                    ]));
                } else {
                    let pkt = protocol::build_set_ambient_gain(self.anc_array_index, new_level);
                    self.send_cmd(&format!("环境声等级 {new_level}"), pkt);
                }
            }
        }

        // Background track
        ui.painter().line_segment(
            [Pos2::new(track_x, track_top), Pos2::new(track_x, track_bottom)],
            Stroke::new(3.0, dim(Color32::from_rgb(76, 78, 84))),
        );

        // Active filled track from bottom up to thumb
        let t = (self.ambient_level + 3) as f32 / 6.0; // 0.0..=1.0
        let thumb_y = track_bottom - t * (track_bottom - track_top);
        ui.painter().line_segment(
            [Pos2::new(track_x, track_bottom), Pos2::new(track_x, thumb_y)],
            Stroke::new(3.2, dim(Color32::WHITE)),
        );

        // Circular white thumb with dark center dot (matching Picture 1!)
        let thumb_c = Pos2::new(track_x, thumb_y);
        ui.painter().circle_filled(thumb_c, 8.5, dim(Color32::WHITE));
        ui.painter().circle_filled(thumb_c, 2.8, dim(BG_CANVAS));

        // Bottom circular ambient icon inside capsule (also clickable to activate Ambient Sound)
        let icon_c = Pos2::new(rect.center().x, rect.bottom() - 27.0);
        let icon_hit = Rect::from_center_size(icon_c, Vec2::new(34.0, 34.0));
        let icon_resp = ui.interact(icon_hit, ui.id().with("ambient_slider_icon_btn"), Sense::click());
        if icon_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            ui.painter().circle_filled(
                icon_c,
                13.5,
                Color32::from_rgba_unmultiplied(255, 255, 255, 28),
            );
        }
        ui.painter().circle_stroke(
            icon_c,
            13.0,
            Stroke::new(1.2, dim(Color32::from_rgb(205, 208, 214))),
        );
        artwork::draw_ear_waves_icon(ui.painter(), icon_c, 7.2, dim(Color32::WHITE));
        if icon_resp.clicked() && self.anc_mode != AncMode::Ambient {
            self.anc_mode = AncMode::Ambient;
            let pkt = protocol::build_set_anc_mode(self.anc_array_index, AncMode::Ambient);
            self.send_cmd("切换环境声", pkt);
        }
    }

    fn render_battery_row(&self, painter: &egui::Painter, rect: Rect) {
        let l_txt = match self.battery.left_pct {
            Some(v) => format!("L: {v}%"),
            None => "L: 离线".to_string(),
        };
        let r_txt = match self.battery.right_pct {
            Some(v) => format!("R: {v}%"),
            None => "R: 离线".to_string(),
        };
        let box_txt = match self.battery.case_pct {
            Some(v) => format!("充电盒: {v}%"),
            None => "充电盒: 离线".to_string(),
        };

        let items = [
            (self.battery.left_pct.is_some(), l_txt),
            (self.battery.right_pct.is_some(), r_txt),
            (self.battery.case_pct.is_some(), box_txt),
        ];

        let cy = rect.center().y;
        let cx = rect.center().x;
        let positions = [cx - 122.0, cx - 32.0, cx + 62.0];

        for ((online, text), x) in items.iter().zip(positions.iter()) {
            let dot_col = if *online { GREEN_DOT } else { GRAY_DOT };
            painter.circle_filled(Pos2::new(*x, cy), 5.0, dot_col);
            painter.text(
                Pos2::new(*x + 11.0, cy),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(15.5),
                TEXT_PRIMARY,
            );
        }
    }

    fn render_anc_mode_row(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        let (row_rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let pad_x = 12.0;
        let col_w = (width - pad_x * 2.0) / 6.0;

        for (i, mode) in AncMode::ALL.iter().copied().enumerate() {
            let cx = row_rect.left() + pad_x + col_w * (i as f32 + 0.5);
            let circle_c = Pos2::new(cx, row_rect.top() + 34.0);
            let active = self.anc_mode == mode;

            let hit = Rect::from_center_size(Pos2::new(cx, row_rect.center().y), Vec2::new(col_w - 2.0, height));
            let resp = ui.interact(hit, ui.id().with(("anc_mode", i)), Sense::click());

            let fill = if active {
                Color32::WHITE
            } else if resp.hovered() {
                Color32::from_rgb(62, 64, 68)
            } else {
                BG_CIRCLE_IDLE
            };
            ui.painter().circle_filled(circle_c, 22.5, fill);
            artwork::draw_anc_mode_icon(ui.painter(), circle_c, 22.5, mode, active);

            ui.painter().text(
                Pos2::new(cx, row_rect.top() + 76.0),
                Align2::CENTER_CENTER,
                mode.label_zh(),
                FontId::proportional(12.2),
                if active { Color32::WHITE } else { TEXT_MUTED },
            );

            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.anc_mode = mode;
                let pkt = protocol::build_set_anc_mode(self.anc_array_index, mode);
                self.send_cmd(&format!("切换{}", mode.label_zh()), pkt);
            }
        }
    }

    fn render_eq_row(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        let (row_rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        ui.painter().text(
            Pos2::new(row_rect.center().x, row_rect.top() + 10.0),
            Align2::CENTER_CENTER,
            "音效模式 (EQ · 0xC4)",
            FontId::proportional(12.5),
            TEXT_MUTED,
        );
        let pad_x = 18.0;
        let col_w = (width - pad_x * 2.0) / EqPreset::ALL.len() as f32;
        for (i, preset) in EqPreset::ALL.iter().copied().enumerate() {
            let cx = row_rect.left() + pad_x + col_w * (i as f32 + 0.5);
            let pill = Rect::from_center_size(Pos2::new(cx, row_rect.top() + 58.0), Vec2::new(col_w - 8.0, 42.0));
            let resp = ui.interact(pill, ui.id().with(("eq_preset", i)), Sense::click());
            let active = self.eq_preset == preset;
            ui.painter().rect_filled(
                pill,
                CornerRadius::same(21),
                if active {
                    Color32::WHITE
                } else if resp.hovered() {
                    Color32::from_rgb(60, 62, 66)
                } else {
                    BG_CIRCLE_IDLE
                },
            );
            ui.painter().text(
                pill.center(),
                Align2::CENTER_CENTER,
                preset.label_zh(),
                FontId::proportional(12.5),
                if active { BG_CANVAS } else { TEXT_PRIMARY },
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.eq_preset = preset;
                self.send_cmd(&format!("设置音效 {}", preset.label_zh()), protocol::build_set_eq(preset));
            }
        }
    }

    fn render_modes_row(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        let (row_rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        ui.painter().text(
            Pos2::new(row_rect.center().x, row_rect.top() + 10.0),
            Align2::CENTER_CENTER,
            "低延迟与连接设置",
            FontId::proportional(12.5),
            TEXT_MUTED,
        );
        let btn_w = (width - 60.0) / 2.0;
        let left_r = Rect::from_center_size(Pos2::new(row_rect.center().x - btn_w * 0.5 - 8.0, row_rect.top() + 58.0), Vec2::new(btn_w, 46.0));
        let right_r = Rect::from_center_size(Pos2::new(row_rect.center().x + btn_w * 0.5 + 8.0, row_rect.top() + 58.0), Vec2::new(btn_w, 46.0));

        // Game mode toggle
        let g_resp = ui.interact(left_r, ui.id().with("game_toggle"), Sense::click());
        ui.painter().rect_filled(
            left_r,
            CornerRadius::same(12),
            if self.game_mode { Color32::WHITE } else { BG_CIRCLE_IDLE },
        );
        ui.painter().text(
            left_r.center(),
            Align2::CENTER_CENTER,
            if self.game_mode { "游戏模式: 开" } else { "游戏模式: 关" },
            FontId::proportional(13.5),
            if self.game_mode { BG_CANVAS } else { TEXT_PRIMARY },
        );
        if g_resp.clicked() {
            self.game_mode = !self.game_mode;
            self.send_cmd(
                if self.game_mode { "开启游戏模式" } else { "关闭游戏模式" },
                protocol::build_set_game_mode(self.game_mode),
            );
        }

        // Dual-device toggle
        let d_resp = ui.interact(right_r, ui.id().with("dual_toggle"), Sense::click());
        ui.painter().rect_filled(
            right_r,
            CornerRadius::same(12),
            if self.dual_device { Color32::WHITE } else { BG_CIRCLE_IDLE },
        );
        ui.painter().text(
            right_r.center(),
            Align2::CENTER_CENTER,
            if self.dual_device { "双设备连接: 开" } else { "双设备连接: 关" },
            FontId::proportional(13.5),
            if self.dual_device { BG_CANVAS } else { TEXT_PRIMARY },
        );
        if d_resp.clicked() {
            self.dual_device = !self.dual_device;
            self.send_cmd(
                if self.dual_device { "开启双设备连接" } else { "关闭双设备连接" },
                protocol::build_set_dual_device(self.dual_device),
            );
        }
    }

    fn render_tools_row(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        let (row_rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        ui.painter().text(
            Pos2::new(row_rect.center().x, row_rect.top() + 10.0),
            Align2::CENTER_CENTER,
            "耳机快捷控制",
            FontId::proportional(12.5),
            TEXT_MUTED,
        );
        let labels = ["操控设置", "高清编解码", "重新配对", "耳机端关机"];
        let pad = 16.0;
        let col_w = (width - pad * 2.0) / 4.0;
        for (i, label) in labels.iter().enumerate() {
            let cx = row_rect.left() + pad + col_w * (i as f32 + 0.5);
            let r = Rect::from_center_size(Pos2::new(cx, row_rect.top() + 58.0), Vec2::new(col_w - 8.0, 42.0));
            let resp = ui.interact(r, ui.id().with(("quick_tool", i)), Sense::click());
            ui.painter().rect_filled(
                r,
                CornerRadius::same(10),
                if resp.hovered() { Color32::from_rgb(62, 64, 68) } else { BG_CIRCLE_IDLE },
            );
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(12.2),
                TEXT_PRIMARY,
            );
            if resp.clicked() {
                match i {
                    0 => self.page = Page::Controls,
                    1 => self.page = Page::Codec,
                    2 => {
                        self.send_cmd("进入蓝牙配对(0xCF)", protocol::build_repair());
                        self.set_toast(ui.ctx(), "已发送进入配对指令 (0xCF)");
                    }
                    _ => {
                        self.send_cmd("耳机关机(0xCE)", protocol::build_shutdown());
                        self.set_toast(ui.ctx(), "已发送关机指令 (0xCE)");
                    }
                }
            }
        }
    }

    /// Picture 2: 操控设置 (Touch / Squeeze Control Settings)
    fn render_controls(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();

        // Top Header Bar with `<` back button + centered "操控设置"
        let (header_rect, _) = ui.allocate_exact_size(Vec2::new(width, 54.0), Sense::hover());
        ui.painter().rect_filled(header_rect, CornerRadius::ZERO, BG_HEADER);
        self.render_back_button(ui, header_rect, Page::Home);
        ui.painter().text(
            header_rect.center(),
            Align2::CENTER_CENTER,
            "操控设置",
            FontId::proportional(18.5),
            TEXT_PRIMARY,
        );

        egui::ScrollArea::vertical().show(ui, |ui| {
            // Single earbud diagram with glowing concentric blue touch circle (matching Picture 2!)
            let (art_rect, _) = ui.allocate_exact_size(Vec2::new(width, 208.0), Sense::hover());
            artwork::draw_single_earbud_touch_diagram(ui.painter(), art_rect, self.selected_ear);

            // Segmented Left / Right Ear Toggle Pill (white outline, active white fill, dark text!)
            let (seg_row, _) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::hover());
            let pill_w = 196.0;
            let pill_h = 40.0;
            let pill_rect = Rect::from_center_size(seg_row.center(), Vec2::new(pill_w, pill_h));
            ui.painter().rect_filled(pill_rect, CornerRadius::same(9), BG_CANVAS);
            ui.painter().rect_stroke(
                pill_rect,
                CornerRadius::same(9),
                Stroke::new(1.3, Color32::from_rgb(228, 230, 234)),
                egui::StrokeKind::Inside,
            );

            let left_tab = Rect::from_min_max(
                pill_rect.min + Vec2::new(3.0, 3.0),
                Pos2::new(pill_rect.center().x, pill_rect.max.y - 3.0),
            );
            let right_tab = Rect::from_min_max(
                Pos2::new(pill_rect.center().x, pill_rect.min.y + 3.0),
                pill_rect.max - Vec2::new(3.0, 3.0),
            );

            let l_resp = ui.interact(left_tab, ui.id().with("ear_left"), Sense::click());
            let r_resp = ui.interact(right_tab, ui.id().with("ear_right"), Sense::click());

            let l_active = self.selected_ear == EarSide::Left;
            if l_active {
                ui.painter().rect_filled(left_tab, CornerRadius::same(6), Color32::WHITE);
            } else {
                ui.painter().rect_filled(right_tab, CornerRadius::same(6), Color32::WHITE);
            }

            ui.painter().text(
                left_tab.center(),
                Align2::CENTER_CENTER,
                "左耳",
                FontId::proportional(15.5),
                if l_active { BG_CANVAS } else { TEXT_PRIMARY },
            );
            ui.painter().text(
                right_tab.center(),
                Align2::CENTER_CENTER,
                "右耳",
                FontId::proportional(15.5),
                if !l_active { BG_CANVAS } else { TEXT_PRIMARY },
            );

            if l_resp.hovered() || r_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if l_resp.clicked() {
                self.selected_ear = EarSide::Left;
                self.expanded_gesture = None;
            }
            if r_resp.clicked() {
                self.selected_ear = EarSide::Right;
                self.expanded_gesture = None;
            }

            ui.add_space(28.0);

            // 3 Gesture Rows: 按压2下, 按压3下, 长按 (matching Picture 2!)
            let slots = GestureSlot::for_side(self.selected_ear);
            for slot in slots {
                let current_action = self
                    .gestures
                    .get(&(slot as u8))
                    .copied()
                    .unwrap_or(ControlAction::None);
                let is_expanded = self.expanded_gesture == Some(slot);

                let (row_rect, _) = ui.allocate_exact_size(Vec2::new(width, 64.0), Sense::hover());
                let resp = ui.interact(row_rect, ui.id().with(("gesture_row", slot as u8)), Sense::click());

                if resp.hovered() {
                    ui.painter().rect_filled(row_rect, CornerRadius::ZERO, Color32::from_rgb(33, 34, 36));
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }

                // Left label (e.g., "按压2下")
                ui.painter().text(
                    Pos2::new(row_rect.left() + 26.0, row_rect.center().y),
                    Align2::LEFT_CENTER,
                    slot.label_zh(),
                    FontId::proportional(16.0),
                    TEXT_PRIMARY,
                );

                // Right current value + downward chevron (e.g., "下一曲 ⌄")
                let chev_c = Pos2::new(row_rect.right() - 28.0, row_rect.center().y);
                ui.painter().text(
                    Pos2::new(chev_c.x - 16.0, row_rect.center().y),
                    Align2::RIGHT_CENTER,
                    current_action.label_zh(),
                    FontId::proportional(15.5),
                    Color32::from_rgb(172, 174, 180),
                );
                // Crisp minimal chevron
                let dy = if is_expanded { -3.0 } else { 3.0 };
                ui.painter().line_segment(
                    [Pos2::new(chev_c.x - 5.5, chev_c.y - dy), Pos2::new(chev_c.x, chev_c.y + dy)],
                    Stroke::new(1.5, TEXT_MUTED),
                );
                ui.painter().line_segment(
                    [Pos2::new(chev_c.x, chev_c.y + dy), Pos2::new(chev_c.x + 5.5, chev_c.y - dy)],
                    Stroke::new(1.5, TEXT_MUTED),
                );

                // Bottom hairline divider
                ui.painter().line_segment(
                    [
                        Pos2::new(row_rect.left() + 24.0, row_rect.bottom()),
                        Pos2::new(row_rect.right() - 24.0, row_rect.bottom()),
                    ],
                    Stroke::new(1.0, DIVIDER),
                );

                if resp.clicked() {
                    self.expanded_gesture = if is_expanded { None } else { Some(slot) };
                }

                // Expanded inline picker for all protocol actions (and ANC cycle checkboxes when 降噪模式)
                if is_expanded {
                    let picker_margin = 20.0;
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(33, 34, 37))
                        .inner_margin(egui::Margin::symmetric(picker_margin as i8, 12))
                        .show(ui, |ui| {
                            ui.set_width(width - picker_margin * 2.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                                for action in ControlAction::ALL {
                                    let sel = current_action == action;
                                    let btn = egui::Button::new(
                                        egui::RichText::new(action.label_zh())
                                            .size(13.0)
                                            .color(if sel { BG_CANVAS } else { TEXT_PRIMARY }),
                                    )
                                    .fill(if sel { Color32::WHITE } else { BG_CIRCLE_IDLE })
                                    .corner_radius(CornerRadius::same(16))
                                    .min_size(Vec2::new(72.0, 32.0));
                                    if ui.add(btn).clicked() {
                                        self.gestures.insert(slot as u8, action);
                                        let mask = self.anc_cycle_masks.get(&(slot as u8)).copied();
                                        let pkt = protocol::build_set_control(slot, action, mask);
                                        self.send_cmd(
                                            &format!(
                                                "{} {} -> {}",
                                                if self.selected_ear == EarSide::Left { "左耳" } else { "右耳" },
                                                slot.label_zh(),
                                                action.label_zh()
                                            ),
                                            pkt,
                                        );
                                        if action != ControlAction::AncMode {
                                            self.expanded_gesture = None;
                                        }
                                    }
                                }
                            });

                            // If action == AncMode, show ANC cycle selection mask (min 2 modes)
                            if self.gestures.get(&(slot as u8)) == Some(&ControlAction::AncMode) {
                                ui.add_space(10.0);
                                ui.label(
                                    egui::RichText::new("降噪切换循环项 (0xF1 第3字节位掩码，至少选2项):")
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                                ui.add_space(6.0);
                                let mut mask = self.anc_cycle_masks.get(&(slot as u8)).copied().unwrap_or(0x29);
                                let mut changed = false;
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                    for mode in AncMode::ALL {
                                        let bit = 1u8 << mode.bit_index();
                                        let checked = (mask & bit) != 0;
                                        let chip = egui::Button::new(
                                            egui::RichText::new(mode.label_zh())
                                                .size(12.0)
                                                .color(if checked { BG_CANVAS } else { TEXT_MUTED }),
                                        )
                                        .fill(if checked {
                                            Color32::from_rgb(215, 225, 240)
                                        } else {
                                            BG_CARD
                                        })
                                        .corner_radius(CornerRadius::same(12));
                                        if ui.add(chip).clicked() {
                                            let candidate = mask ^ bit;
                                            if candidate.count_ones() >= 2 {
                                                mask = candidate;
                                                changed = true;
                                            }
                                        }
                                    }
                                });
                                if changed {
                                    self.anc_cycle_masks.insert(slot as u8, mask);
                                    let pkt = protocol::build_set_control(
                                        slot,
                                        ControlAction::AncMode,
                                        Some(mask),
                                    );
                                    self.send_cmd(
                                        &format!("更新降噪循环掩码 0x{mask:02X}"),
                                        pkt,
                                    );
                                }
                            }
                        });
                }
            }
        });
    }

    /// Picture 3: 高清音频编解码 (LDAC & LHDC settings)
    fn render_codec(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();

        // Top Header Bar: `<` back + centered "高清音频编解码" + right "保存" (matching Picture 3!)
        let (header_rect, _) = ui.allocate_exact_size(Vec2::new(width, 54.0), Sense::hover());
        ui.painter().rect_filled(header_rect, CornerRadius::ZERO, BG_HEADER);
        self.render_back_button(ui, header_rect, Page::Home);
        ui.painter().text(
            header_rect.center(),
            Align2::CENTER_CENTER,
            "高清音频编解码",
            FontId::proportional(18.5),
            TEXT_PRIMARY,
        );

        let save_rect = Rect::from_center_size(
            Pos2::new(header_rect.right() - 34.0, header_rect.center().y),
            Vec2::new(56.0, 36.0),
        );
        let save_resp = ui.interact(save_rect, ui.id().with("codec_save_btn"), Sense::click());
        ui.painter().text(
            save_rect.center(),
            Align2::CENTER_CENTER,
            "保存",
            FontId::proportional(16.0),
            if self.codec_dirty {
                Color32::from_rgb(130, 198, 255)
            } else if save_resp.hovered() {
                Color32::WHITE
            } else {
                TEXT_PRIMARY
            },
        );
        if save_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if save_resp.clicked() {
            let pkt = protocol::build_set_hd_codec(self.hd_codec_group, self.ldac_mode, self.lhdc_mode);
            self.send_cmd(
                &format!(
                    "保存编解码 LDAC={:?} LHDC={:?}",
                    self.ldac_mode, self.lhdc_mode
                ),
                pkt,
            );
            self.codec_dirty = false;
            self.set_toast(ui.ctx(), "已下发高清音频编解码设置 (0x92)");
        }

        egui::ScrollArea::vertical().show(ui, |ui| {
            // Notice lines at top (matching Picture 3)
            let (notice_rect, _) = ui.allocate_exact_size(Vec2::new(width, 46.0), Sense::hover());
            ui.painter().text(
                Pos2::new(notice_rect.left() + 22.0, notice_rect.top() + 14.0),
                Align2::LEFT_CENTER,
                "1. 开启高清音频编解码将自动关闭双设备连接",
                FontId::proportional(12.5),
                TEXT_DIM,
            );
            ui.painter().text(
                Pos2::new(notice_rect.left() + 22.0, notice_rect.top() + 33.0),
                Align2::LEFT_CENTER,
                "2. 执行以下操作产品会重新进入蓝牙配对",
                FontId::proportional(12.5),
                TEXT_DIM,
            );

            // Section: LDAC
            let (ldac_hdr, _) = ui.allocate_exact_size(Vec2::new(width, 38.0), Sense::hover());
            ui.painter().text(
                Pos2::new(ldac_hdr.left() + 22.0, ldac_hdr.center().y),
                Align2::LEFT_CENTER,
                "LDAC",
                FontId::proportional(17.5),
                TEXT_DIM,
            );

            for mode in [LdacMode::Rate96k, LdacMode::Rate44Or48k, LdacMode::Off] {
                let selected = self.ldac_mode == mode;
                if self.render_codec_option_row(
                    ui,
                    width,
                    ("ldac_opt", mode as u8),
                    mode.title_zh(),
                    mode.subtitle_zh(),
                    selected,
                ) {
                    self.ldac_mode = mode;
                    self.codec_dirty = true;
                }
            }

            // Section: LHDC
            let (lhdc_hdr, _) = ui.allocate_exact_size(Vec2::new(width, 46.0), Sense::hover());
            ui.painter().text(
                Pos2::new(lhdc_hdr.left() + 22.0, lhdc_hdr.center().y + 4.0),
                Align2::LEFT_CENTER,
                "LHDC",
                FontId::proportional(17.5),
                TEXT_DIM,
            );

            for mode in [
                LhdcMode::Rate192k,
                LhdcMode::Rate96k,
                LhdcMode::Rate48k,
                LhdcMode::Off,
            ] {
                let selected = self.lhdc_mode == mode;
                if self.render_codec_option_row(
                    ui,
                    width,
                    ("lhdc_opt", mode as u8),
                    mode.title_zh(),
                    mode.subtitle_zh(),
                    selected,
                ) {
                    self.lhdc_mode = mode;
                    self.codec_dirty = true;
                }
            }
            ui.add_space(16.0);
        });
    }

    fn render_codec_option_row(
        &self,
        ui: &mut egui::Ui,
        width: f32,
        id: (&str, u8),
        title: &str,
        subtitle: &str,
        selected: bool,
    ) -> bool {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 76.0), Sense::hover());
        let resp = ui.interact(rect, ui.id().with(id), Sense::click());

        let bg = if resp.hovered() {
            Color32::from_rgb(46, 47, 50)
        } else {
            BG_CARD
        };
        ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);

        ui.painter().text(
            Pos2::new(rect.left() + 22.0, rect.top() + 26.0),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(17.0),
            TEXT_PRIMARY,
        );
        ui.painter().text(
            Pos2::new(rect.left() + 22.0, rect.top() + 52.0),
            Align2::LEFT_CENTER,
            subtitle,
            FontId::proportional(13.5),
            Color32::from_rgb(176, 178, 184),
        );

        artwork::draw_radio_indicator(
            ui.painter(),
            Pos2::new(rect.right() - 32.0, rect.center().y),
            selected,
        );

        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        resp.clicked()
    }

    /// Device & Linux BlueZ Bluetooth Manager + Protocol Inspector
    fn render_device_page(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();

        let (header_rect, _) = ui.allocate_exact_size(Vec2::new(width, 54.0), Sense::hover());
        ui.painter().rect_filled(header_rect, CornerRadius::ZERO, BG_HEADER);
        self.render_back_button(ui, header_rect, Page::Home);
        ui.painter().text(
            header_rect.center(),
            Align2::CENTER_CENTER,
            "蓝牙连接与设备管理",
            FontId::proportional(17.5),
            TEXT_PRIMARY,
        );

        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width(width - 36.0);

                    // Bluetooth paired devices card
                    egui::Frame::NONE
                        .fill(BG_CARD)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Linux BlueZ 已配对设备")
                                        .size(15.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("扫描刷新").size(12.5).color(TEXT_PRIMARY),
                                            )
                                            .fill(BG_CIRCLE_IDLE)
                                            .corner_radius(CornerRadius::same(8)),
                                        )
                                        .clicked()
                                    {
                                        let _ = self.bt.tx.send(BtRequest::ScanDevices);
                                    }
                                });
                            });
                            ui.add_space(8.0);

                            if self.devices.is_empty() {
                                ui.label(
                                    egui::RichText::new("未发现已配对设备，请确认 Linux 蓝牙已开启并先在系统设置中配对耳机。")
                                        .size(12.5)
                                        .color(TEXT_MUTED),
                                );
                            } else {
                                let devs = self.devices.clone();
                                for dev in devs {
                                    let is_this_connected = matches!(
                                        &self.conn_state,
                                        ConnectionState::Connected { mac, .. } if mac.eq_ignore_ascii_case(&dev.mac)
                                    );
                                    egui::Frame::NONE
                                        .fill(Color32::from_rgb(31, 32, 34))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.vertical(|ui| {
                                                    let tag = if dev.has_edifier_spp { " [Edifier SPP]" } else { "" };
                                                    ui.label(
                                                        egui::RichText::new(format!("{}{}", dev.name, tag))
                                                            .size(13.5)
                                                            .color(if dev.has_edifier_spp { Color32::WHITE } else { TEXT_PRIMARY }),
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "{} · 系统蓝牙: {}",
                                                            dev.mac,
                                                            if dev.connected { "已连" } else { "未连" }
                                                        ))
                                                        .size(11.5)
                                                        .color(TEXT_MUTED),
                                                    );
                                                });
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    if is_this_connected {
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    egui::RichText::new("断开").size(12.5).color(Color32::WHITE),
                                                                )
                                                                .fill(Color32::from_rgb(165, 65, 60))
                                                                .corner_radius(CornerRadius::same(8)),
                                                            )
                                                            .clicked()
                                                        {
                                                            let _ = self.bt.tx.send(BtRequest::Disconnect);
                                                        }
                                                    } else if ui
                                                        .add(
                                                            egui::Button::new(
                                                                egui::RichText::new("连接 SPP").size(12.5).color(BG_CANVAS),
                                                            )
                                                            .fill(Color32::WHITE)
                                                            .corner_radius(CornerRadius::same(8)),
                                                        )
                                                        .clicked()
                                                    {
                                                        let _ = self.bt.tx.send(BtRequest::Connect {
                                                            mac: dev.mac.clone(),
                                                            name: dev.name.clone(),
                                                            object_path: Some(dev.object_path.clone()),
                                                        });
                                                    }
                                                });
                                            });
                                        });
                                    ui.add_space(6.0);
                                }
                            }

                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("手动 MAC:").size(12.5).color(TEXT_MUTED));
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.manual_mac)
                                        .desired_width(160.0)
                                        .hint_text("AA:BB:CC:DD:EE:FF"),
                                );
                                if ui
                                    .add(
                                        egui::Button::new(egui::RichText::new("直连").size(12.5))
                                            .corner_radius(CornerRadius::same(6)),
                                    )
                                    .clicked()
                                    && !self.manual_mac.trim().is_empty()
                                {
                                    let mac = self.manual_mac.trim().to_uppercase();
                                    let _ = self.bt.tx.send(BtRequest::Connect {
                                        mac: mac.clone(),
                                        name: format!("NeoBuds Evo ({mac})"),
                                        object_path: None,
                                    });
                                }
                            });
                        });

                    ui.add_space(12.0);

                    // Protocol Info & Quick Commands
                    let card_inner_w = width - 36.0 - 28.0;
                    egui::Frame::NONE
                        .fill(BG_CARD)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(card_inner_w);
                            ui.label(
                                egui::RichText::new("协议参数与设备控制")
                                    .size(15.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.add_space(6.0);
                            let fw = self.firmware_version.as_deref().unwrap_or("未同步");
                            let active_codec_txt = self
                                .active_audio_codec
                                .as_ref()
                                .map(|c| c.summary())
                                .unwrap_or_else(|| "未检测到 A2DP 音频通道".to_string());
                            ui.label(
                                egui::RichText::new(format!(
                                    "当前音频编码: {active_codec_txt} · 固件: {fw}\n协议: V2 · 加密: Encryption10 (XOR 0xA5)\nANC 组: 0x{:02X} · 编解码组: 0x{:02X} · SPP UUID: {}",
                                    self.anc_array_index,
                                    self.hd_codec_group,
                                    protocol::SPP_UUID
                                ))
                                .size(11.5)
                                .color(TEXT_MUTED),
                            );
                            ui.add_space(10.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                                if ui.button("同步全部状态").clicked() {
                                    let _ = self.bt.tx.send(BtRequest::SyncAll);
                                }
                                if ui.button("进入配对 (0xCF)").clicked() {
                                    self.send_cmd("重新配对(0xCF)", protocol::build_repair());
                                }
                                if ui.button("耳机关机 (0xCE)").clicked() {
                                    self.send_cmd("关机(0xCE)", protocol::build_shutdown());
                                }
                                if ui.button("恢复出厂 (0x07)").clicked() {
                                    self.send_cmd("恢复出厂(0x07)", protocol::build_factory_reset());
                                }
                            });
                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.checkbox(
                                    &mut self.minimize_to_tray_on_close,
                                    egui::RichText::new("关闭窗口时最小化到托盘")
                                        .size(12.5)
                                        .color(TEXT_PRIMARY),
                                );
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if ui.button("最小化到托盘").clicked() {
                                    self.hide_to_tray(ui.ctx());
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("退出应用")
                                                .size(12.5)
                                                .color(Color32::WHITE),
                                        )
                                        .fill(Color32::from_rgb(150, 56, 54))
                                        .corner_radius(CornerRadius::same(6)),
                                    )
                                    .clicked()
                                {
                                    self.quit_app(ui.ctx());
                                }
                            });
                        });

                    ui.add_space(12.0);

                    // Live Protocol Packet Log
                    egui::Frame::NONE
                        .fill(BG_CARD)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(card_inner_w);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("蓝牙协议报文日志")
                                        .size(15.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("清空").clicked() {
                                        self.logs.clear();
                                    }
                                });
                            });
                            ui.add_space(6.0);
                            if self.logs.is_empty() {
                                ui.label(
                                    egui::RichText::new("操作任意开关或连接耳机后，此处实时显示发送/接收的十六进制帧。")
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                            } else {
                                for entry in self.logs.iter().take(24) {
                                    let tag_col = match entry.direction {
                                        "TX" => Color32::from_rgb(120, 190, 255),
                                        "RX" => GREEN_DOT,
                                        _ => TEXT_MUTED,
                                    };
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("[{}]", entry.direction))
                                                .size(11.5)
                                                .monospace()
                                                .color(tag_col),
                                        );
                                        ui.label(
                                            egui::RichText::new(&entry.label)
                                                .size(12.0)
                                                .color(TEXT_PRIMARY),
                                        );
                                    });
                                    if !entry.hex.is_empty() {
                                        ui.label(
                                            egui::RichText::new(&entry.hex)
                                                .size(11.0)
                                                .monospace()
                                                .color(TEXT_DIM),
                                        );
                                    }
                                    ui.add_space(3.0);
                                }
                            }
                        });
                });
        });
    }

    fn render_back_button(&mut self, ui: &mut egui::Ui, header_rect: Rect, dest: Page) {
        let back_rect = Rect::from_center_size(
            Pos2::new(header_rect.left() + 26.0, header_rect.center().y),
            Vec2::new(40.0, 40.0),
        );
        let resp = ui.interact(back_rect, ui.id().with("header_back_btn"), Sense::click());
        let c = back_rect.center();
        let col = if resp.hovered() { Color32::WHITE } else { TEXT_PRIMARY };
        ui.painter().line_segment(
            [Pos2::new(c.x + 4.0, c.y - 8.0), Pos2::new(c.x - 4.0, c.y)],
            Stroke::new(2.0, col),
        );
        ui.painter().line_segment(
            [Pos2::new(c.x - 4.0, c.y), Pos2::new(c.x + 4.0, c.y + 8.0)],
            Stroke::new(2.0, col),
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.page = dest;
        }
    }

    fn render_bottom_nav(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let (nav_rect, _) = ui.allocate_exact_size(Vec2::new(width, 60.0), Sense::hover());
        ui.painter().rect_filled(nav_rect, CornerRadius::ZERO, BG_NAV);
        ui.painter().line_segment(
            [nav_rect.left_top(), nav_rect.right_top()],
            Stroke::new(1.0, DIVIDER),
        );

        let tabs = [
            (Page::Home, "耳机"),
            (Page::Controls, "操控"),
            (Page::Codec, "编解码"),
            (Page::Device, "设备"),
        ];
        let col_w = width / tabs.len() as f32;

        for (i, (page, label)) in tabs.iter().enumerate() {
            let cx = nav_rect.left() + col_w * (i as f32 + 0.5);
            let item_rect = Rect::from_center_size(Pos2::new(cx, nav_rect.center().y), Vec2::new(col_w, 60.0));
            let resp = ui.interact(item_rect, ui.id().with(("bottom_tab", i)), Sense::click());
            let active = self.page == *page;

            artwork::draw_nav_icon(ui.painter(), Pos2::new(cx, nav_rect.top() + 21.0), i, active);
            ui.painter().text(
                Pos2::new(cx, nav_rect.top() + 45.0),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(11.5),
                if active { Color32::WHITE } else { TEXT_MUTED },
            );

            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.page = *page;
            }
        }
    }

    fn render_toast(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let msg_opt = self
            .toast_message
            .as_ref()
            .and_then(|(m, until)| if now < *until { Some(m.clone()) } else { None });
        if msg_opt.is_none() {
            self.toast_message = None;
            return;
        }
        let msg = msg_opt.unwrap();
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("toast_layer"),
        ));
        let toast_rect = Rect::from_center_size(
            Pos2::new(screen.center().x, screen.top() + 128.0),
            Vec2::new((screen.width() - 64.0).min(280.0), 32.0),
        );
        painter.rect_filled(
            toast_rect,
            CornerRadius::same(17),
            Color32::from_rgba_unmultiplied(45, 48, 54, 240),
        );
        painter.rect_stroke(
            toast_rect,
            CornerRadius::same(17),
            Stroke::new(1.0, Color32::from_rgb(95, 98, 108)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            toast_rect.center(),
            Align2::CENTER_CENTER,
            msg,
            FontId::proportional(12.5),
            Color32::WHITE,
        );
    }
}

impl eframe::App for EarbudApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_bt_events(ctx);
        self.handle_tray_and_window_lifecycle(ctx);

        // Bottom navigation bar
        egui::TopBottomPanel::bottom("bottom_nav_panel")
            .frame(egui::Frame::NONE.fill(BG_NAV))
            .show_separator_line(false)
            .show(ctx, |ui| {
                self.render_bottom_nav(ui);
            });

        // Main content canvas
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG_CANVAS))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                match self.page {
                    Page::Home => self.render_home(ui),
                    Page::Controls => self.render_controls(ui),
                    Page::Codec => self.render_codec(ui),
                    Page::Device => self.render_device_page(ui),
                }
            });

        self.render_toast(ctx);
        self.handle_screenshot_lifecycle(ctx);
    }
}
