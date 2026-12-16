//! Linux BlueZ Classic Bluetooth SPP (RFCOMM) transport for Edifier NeoBuds Evo.
//!
//! Uses BlueZ D-Bus (`org.bluez.ObjectManager` for paired device discovery,
//! `org.bluez.ProfileManager1` + `Device1.ConnectProfile` for zero-root SDP + RFCOMM),
//! with an automatic fallback to `sdptool` + direct Linux `AF_BLUETOOTH` RFCOMM sockets.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::mpsc as tokio_mpsc;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use crate::protocol::{
    self, FrameDecoder, GestureSlot, Packet, SPP_UUID,
};

/// Negotiated Bluetooth A2DP audio codec read live from Linux BlueZ `MediaTransport1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveAudioCodec {
    pub codec_name: String,
    pub sample_rate: String,
    pub is_hi_res: bool,
}

impl ActiveAudioCodec {
    pub fn summary(&self) -> String {
        if self.sample_rate.is_empty() {
            self.codec_name.clone()
        } else {
            format!("{} {}", self.sample_rate, self.codec_name)
        }
    }
}

/// Decode Bluetooth A2DP codec & sample rate from BlueZ `org.bluez.MediaTransport1`
/// `Codec` (`u8`) and `Configuration` (`Vec<u8>`) properties.
pub fn parse_a2dp_transport_codec(codec_id: u8, config: &[u8]) -> Option<ActiveAudioCodec> {
    match codec_id {
        // Standard A2DP SBC (0x00)
        0x00 => {
            let sr = match config.first().copied().unwrap_or(0) & 0xF0 {
                0x80 => "16K",
                0x40 => "32K",
                0x20 => "44.1K",
                0x10 => "48K",
                _ => "48K",
            };
            Some(ActiveAudioCodec {
                codec_name: "SBC".to_string(),
                sample_rate: sr.to_string(),
                is_hi_res: false,
            })
        }
        // Standard A2DP MPEG-2,4 AAC (0x02)
        0x02 => {
            let b1 = config.get(1).copied().unwrap_or(0);
            let b2 = config.get(2).copied().unwrap_or(0);
            let sr = if (b2 & 0x10) != 0 {
                "96K"
            } else if (b2 & 0x20) != 0 {
                "88.2K"
            } else if (b2 & 0x80) != 0 {
                "48K"
            } else if (b1 & 0x01) != 0 {
                "44.1K"
            } else {
                "48K"
            };
            Some(ActiveAudioCodec {
                codec_name: "AAC".to_string(),
                sample_rate: sr.to_string(),
                is_hi_res: false,
            })
        }
        // Vendor-specific A2DP codec (0xFF)
        0xFF if config.len() >= 6 => {
            let vendor = u32::from_le_bytes([config[0], config[1], config[2], config[3]]);
            let vendor_codec = u16::from_le_bytes([config[4], config[5]]);
            let b6 = config.get(6).copied().unwrap_or(0);

            match (vendor, vendor_codec) {
                // Sony LDAC (Vendor 0x0000012D, Codec 0x00AA)
                (0x0000_012D, 0x00AA) => {
                    let sr = if (b6 & 0x01) != 0 {
                        "192K"
                    } else if (b6 & 0x02) != 0 {
                        "176.4K"
                    } else if (b6 & 0x04) != 0 {
                        "96K"
                    } else if (b6 & 0x08) != 0 {
                        "88.2K"
                    } else if (b6 & 0x10) != 0 {
                        "48K"
                    } else if (b6 & 0x20) != 0 {
                        "44.1K"
                    } else {
                        "48K"
                    };
                    Some(ActiveAudioCodec {
                        codec_name: "LDAC".to_string(),
                        sample_rate: sr.to_string(),
                        is_hi_res: true,
                    })
                }
                // Savitech LHDC (Vendor 0x0000053A)
                (0x0000_053A, 0x4C30..=0x4C35) => {
                    let sr = if (b6 & 0x01) != 0 {
                        "192K"
                    } else if (b6 & 0x02) != 0 {
                        "96K"
                    } else if (b6 & 0x04) != 0 {
                        "48K"
                    } else if (b6 & 0x08) != 0 {
                        "44.1K"
                    } else {
                        "48K"
                    };
                    Some(ActiveAudioCodec {
                        codec_name: "LHDC".to_string(),
                        sample_rate: sr.to_string(),
                        is_hi_res: true,
                    })
                }
                // Qualcomm aptX HD (Vendor 0x000000D7, Codec 0x0024)
                (0x0000_00D7, 0x0024) => {
                    let sr = match b6 & 0xF0 {
                        0x20 => "44.1K",
                        _ => "48K",
                    };
                    Some(ActiveAudioCodec {
                        codec_name: "aptX HD".to_string(),
                        sample_rate: sr.to_string(),
                        is_hi_res: true,
                    })
                }
                // Qualcomm aptX Adaptive (Vendor 0x000000D7, Codec 0x00AD)
                (0x0000_00D7, 0x00AD) => Some(ActiveAudioCodec {
                    codec_name: "aptX".to_string(),
                    sample_rate: "48K".to_string(),
                    is_hi_res: true,
                }),
                // CSR/Qualcomm aptX (Vendor 0x0000004F, Codec 0x0001)
                (0x0000_004F, 0x0001) => {
                    let sr = match b6 & 0xF0 {
                        0x20 => "44.1K",
                        _ => "48K",
                    };
                    Some(ActiveAudioCodec {
                        codec_name: "aptX".to_string(),
                        sample_rate: sr.to_string(),
                        is_hi_res: false,
                    })
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Discovered paired Bluetooth device from BlueZ.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct BtDevice {
    pub mac: String,
    pub name: String,
    pub object_path: String,
    pub paired: bool,
    pub connected: bool,
    pub has_edifier_spp: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting(String),
    Connected { mac: String, name: String },
    Error(String),
}

/// Requests sent from the UI to the background Bluetooth worker.
#[derive(Debug, Clone)]
pub enum BtRequest {
    ScanDevices,
    Connect { mac: String, name: String, object_path: Option<String> },
    Disconnect,
    SendPacket { label: String, bytes: Vec<u8> },
    SendPacketSequence(Vec<(String, Vec<u8>, u64)>),
    SyncAll,
}

/// Events sent from the background Bluetooth worker back to the UI.
#[derive(Debug, Clone)]
pub enum BtEvent {
    Devices(Vec<BtDevice>),
    State(ConnectionState),
    ActiveCodec(Option<ActiveAudioCodec>),
    PacketRx { packet: Packet, raw: Vec<u8> },
    PacketTx { label: String, raw: Vec<u8> },
    Log(String),
}

pub struct BluetoothBridge {
    pub tx: Sender<BtRequest>,
    pub rx: Receiver<BtEvent>,
}

impl BluetoothBridge {
    pub fn spawn(repaint: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (req_tx, req_rx) = mpsc::channel::<BtRequest>();
        let (ev_tx, ev_rx) = mpsc::channel::<BtEvent>();

        std::thread::Builder::new()
            .name("bt-worker".to_string())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ev_tx.send(BtEvent::Log(format!("Tokio 启动失败: {e}")));
                        repaint();
                        return;
                    }
                };
                rt.block_on(worker_loop(req_rx, ev_tx, repaint));
            })
            .expect("failed to spawn bluetooth worker thread");

        Self {
            tx: req_tx,
            rx: ev_rx,
        }
    }
}

fn emit(ev_tx: &Sender<BtEvent>, repaint: &Arc<dyn Fn() + Send + Sync>, ev: BtEvent) {
    let _ = ev_tx.send(ev);
    repaint();
}

struct ActiveConnection {
    fd: OwnedFd,
    stop: Arc<AtomicBool>,
}

impl ActiveConnection {
    fn write_all(&self, data: &[u8]) -> std::io::Result<()> {
        let mut offset = 0;
        let raw_fd = self.fd.as_raw_fd();
        while offset < data.len() {
            let n = unsafe {
                libc::write(
                    raw_fd,
                    data[offset..].as_ptr() as *const libc::c_void,
                    data.len() - offset,
                )
            };
            if n < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            }
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "RFCOMM socket closed",
                ));
            }
            offset += n as usize;
        }
        Ok(())
    }

    fn close(self) {
        self.stop.store(true, Ordering::SeqCst);
        unsafe {
            libc::shutdown(self.fd.as_raw_fd(), libc::SHUT_RDWR);
        }
        drop(self.fd);
    }
}

async fn worker_loop(
    req_rx: Receiver<BtRequest>,
    ev_tx: Sender<BtEvent>,
    repaint: Arc<dyn Fn() + Send + Sync>,
) {
    let active: Arc<Mutex<Option<ActiveConnection>>> = Arc::new(Mutex::new(None));
    let mut tracked_mac: Option<String> = None;

    // Initial scan on startup + auto-connect if an Edifier headset is already connected to Linux
    let mut auto_connect_dev: Option<BtDevice> = None;
    match scan_bluez_devices(None).await {
        Ok((devs, active_codec)) => {
            auto_connect_dev = devs
                .iter()
                .find(|d| d.has_edifier_spp && d.connected)
                .cloned();
            if let Some(ref d) = auto_connect_dev {
                tracked_mac = Some(d.mac.clone());
            } else if let Some(d) = devs.first() {
                tracked_mac = Some(d.mac.clone());
            }
            emit(&ev_tx, &repaint, BtEvent::Devices(devs));
            emit(&ev_tx, &repaint, BtEvent::ActiveCodec(active_codec));
        }
        Err(e) => {
            emit(
                &ev_tx,
                &repaint,
                BtEvent::Log(format!("BlueZ 扫描提示: {e}")),
            );
        }
    }

    // Bridge blocking std::sync::mpsc::Receiver into tokio via a tiny task
    let (async_tx, mut async_rx) = tokio_mpsc::unbounded_channel::<BtRequest>();
    if let Some(dev) = auto_connect_dev {
        let _ = async_tx.send(BtRequest::Connect {
            mac: dev.mac,
            name: dev.name,
            object_path: Some(dev.object_path),
        });
    }
    std::thread::spawn(move || {
        while let Ok(req) = req_rx.recv() {
            if async_tx.send(req).is_err() {
                break;
            }
        }
    });

    let mut poll_interval = tokio::time::interval(Duration::from_secs(5));
    poll_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut tick_count: u64 = 0;

    loop {
        tokio::select! {
            Some(req) = async_rx.recv() => {
                match req {
                    BtRequest::ScanDevices => {
                        match scan_bluez_devices(tracked_mac.as_deref()).await {
                            Ok((devs, active_codec)) => {
                                emit(&ev_tx, &repaint, BtEvent::Log(format!("发现 {} 个已配对蓝牙设备", devs.len())));
                                emit(&ev_tx, &repaint, BtEvent::Devices(devs));
                                emit(&ev_tx, &repaint, BtEvent::ActiveCodec(active_codec));
                            }
                            Err(e) => {
                                emit(&ev_tx, &repaint, BtEvent::Log(format!("扫描蓝牙设备失败: {e}")));
                            }
                        }
                    }
                    BtRequest::Disconnect => {
                        if let Some(conn) = active.lock().unwrap().take() {
                            conn.close();
                        }
                        emit(&ev_tx, &repaint, BtEvent::State(ConnectionState::Disconnected));
                        emit(&ev_tx, &repaint, BtEvent::Log("已断开蓝牙 SPP 连接".to_string()));
                    }
                    BtRequest::Connect { mac, name, object_path } => {
                        tracked_mac = Some(mac.clone());
                        if let Some(conn) = active.lock().unwrap().take() {
                            conn.close();
                        }
                        emit(&ev_tx, &repaint, BtEvent::State(ConnectionState::Connecting(name.clone())));
                        emit(&ev_tx, &repaint, BtEvent::Log(format!("正在连接 {} ({}) SPP UUID {}...", name, mac, SPP_UUID)));
                        if let Ok((_, codec)) = scan_bluez_devices(Some(&mac)).await {
                            emit(&ev_tx, &repaint, BtEvent::ActiveCodec(codec));
                        }

                        match connect_spp(&mac, object_path.as_deref()).await {
                            Ok(fd) => {
                                let stop = Arc::new(AtomicBool::new(false));
                                let read_fd = unsafe { libc::dup(fd.as_raw_fd()) };
                                if read_fd < 0 {
                                    emit(&ev_tx, &repaint, BtEvent::State(ConnectionState::Error("无法复制 RFCOMM 句柄".into())));
                                    continue;
                                }
                                let conn_obj = ActiveConnection { fd, stop: stop.clone() };
                                *active.lock().unwrap() = Some(conn_obj);

                                // Spawn reader thread
                                let ev_tx_r = ev_tx.clone();
                                let repaint_r = repaint.clone();
                                let active_r = active.clone();
                                std::thread::Builder::new()
                                    .name("bt-rfcomm-rx".into())
                                    .spawn(move || {
                                        rfcomm_reader_loop(read_fd, stop, ev_tx_r, repaint_r, active_r);
                                    })
                                    .ok();

                                emit(&ev_tx, &repaint, BtEvent::State(ConnectionState::Connected {
                                    mac: mac.clone(),
                                    name: name.clone(),
                                }));
                                emit(&ev_tx, &repaint, BtEvent::Log("SPP 连接成功，开始同步耳机状态...".into()));

                                // Initial state sync sequence
                                run_sync_sequence(&active, &ev_tx, &repaint).await;
                            }
                            Err(e) => {
                                emit(&ev_tx, &repaint, BtEvent::Log(format!("连接失败: {e}")));
                                emit(&ev_tx, &repaint, BtEvent::State(ConnectionState::Error(e)));
                            }
                        }
                    }
                    BtRequest::SendPacket { label, bytes } => {
                        send_one(&active, &ev_tx, &repaint, &label, &bytes);
                    }
                    BtRequest::SendPacketSequence(steps) => {
                        let active_seq = active.clone();
                        let ev_tx_seq = ev_tx.clone();
                        let repaint_seq = repaint.clone();
                        tokio::spawn(async move {
                            for (label, bytes, delay_ms) in steps {
                                send_one(&active_seq, &ev_tx_seq, &repaint_seq, &label, &bytes);
                                if delay_ms > 0 {
                                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                                }
                            }
                        });
                    }
                    BtRequest::SyncAll => {
                        if let Ok((_, codec)) = scan_bluez_devices(tracked_mac.as_deref()).await {
                            emit(&ev_tx, &repaint, BtEvent::ActiveCodec(codec));
                        }
                        run_sync_sequence(&active, &ev_tx, &repaint).await;
                    }
                }
            }
            _ = poll_interval.tick() => {
                tick_count = tick_count.wrapping_add(1);
                if let Ok((_, codec)) = scan_bluez_devices(tracked_mac.as_deref()).await {
                    emit(&ev_tx, &repaint, BtEvent::ActiveCodec(codec));
                }
                if tick_count % 3 == 0 {
                    let is_connected = active.lock().unwrap().is_some();
                    if is_connected {
                        let pkt = protocol::build_query_tws_state();
                        send_one(&active, &ev_tx, &repaint, "定时查询电量(0xF2)", &pkt);
                    }
                }
            }
            else => break,
        }
    }
}

fn send_one(
    active: &Arc<Mutex<Option<ActiveConnection>>>,
    ev_tx: &Sender<BtEvent>,
    repaint: &Arc<dyn Fn() + Send + Sync>,
    label: &str,
    bytes: &[u8],
) {
    let guard = active.lock().unwrap();
    if let Some(conn) = guard.as_ref() {
        match conn.write_all(bytes) {
            Ok(()) => {
                emit(
                    ev_tx,
                    repaint,
                    BtEvent::PacketTx {
                        label: label.to_string(),
                        raw: bytes.to_vec(),
                    },
                );
            }
            Err(e) => {
                emit(
                    ev_tx,
                    repaint,
                    BtEvent::Log(format!("发送失败 ({label}): {e}")),
                );
            }
        }
    } else {
        emit(
            ev_tx,
            repaint,
            BtEvent::PacketTx {
                label: format!("[预览未发送] {label}"),
                raw: bytes.to_vec(),
            },
        );
    }
}

async fn run_sync_sequence(
    active: &Arc<Mutex<Option<ActiveConnection>>>,
    ev_tx: &Sender<BtEvent>,
    repaint: &Arc<dyn Fn() + Send + Sync>,
) {
    let mut cmds: Vec<(&str, Vec<u8>)> = vec![
        ("查询功能集(0xD8)", protocol::build_query_d8()),
        ("查询电量/在线(0xF2)", protocol::build_query_tws_state()),
        ("查询降噪(0xCC)", protocol::build_query_anc()),
        ("查询高清编解码(0x91)", protocol::build_query_hd_codec()),
        ("查询音效(0xD5)", protocol::build_query_eq()),
        ("查询游戏模式(0x08)", protocol::build_query_game_mode()),
        ("查询双设备(0x7C)", protocol::build_query_dual_device()),
        ("查询固件版本(0xC6)", protocol::build_query_version()),
    ];
    for slot in GestureSlot::ALL {
        let label = match slot {
            GestureSlot::LeftDouble => "查询左耳按压2下(0xF0)",
            GestureSlot::RightDouble => "查询右耳按压2下(0xF0)",
            GestureSlot::LeftTriple => "查询左耳按压3下(0xF0)",
            GestureSlot::RightTriple => "查询右耳按压3下(0xF0)",
            GestureSlot::LeftLong => "查询左耳长按(0xF0)",
            GestureSlot::RightLong => "查询右耳长按(0xF0)",
        };
        cmds.push((label, protocol::build_query_control(slot)));
    }

    for (label, bytes) in cmds {
        if active.lock().unwrap().is_none() {
            break;
        }
        send_one(active, ev_tx, repaint, label, &bytes);
        tokio::time::sleep(Duration::from_millis(65)).await;
    }
}

fn rfcomm_reader_loop(
    fd: RawFd,
    stop: Arc<AtomicBool>,
    ev_tx: Sender<BtEvent>,
    repaint: Arc<dyn Fn() + Send + Sync>,
    active: Arc<Mutex<Option<ActiveConnection>>>,
) {
    let mut decoder = FrameDecoder::default();
    let mut buf = [0u8; 512];

    while !stop.load(Ordering::SeqCst) {
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let pr = unsafe { libc::poll(&mut pfd, 1, 250) };
        if pr < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if pr == 0 {
            continue;
        }
        if (pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
            break;
        }
        if (pfd.revents & libc::POLLIN) != 0 {
            let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            if n <= 0 {
                break;
            }
            let frames = decoder.push(&buf[..n as usize]);
            for (packet, raw) in frames {
                emit(&ev_tx, &repaint, BtEvent::PacketRx { packet, raw });
            }
        }
    }

    unsafe {
        libc::close(fd);
    }

    if !stop.load(Ordering::SeqCst) {
        let _ = active.lock().unwrap().take();
        emit(&ev_tx, &repaint, BtEvent::State(ConnectionState::Disconnected));
        emit(&ev_tx, &repaint, BtEvent::Log("蓝牙 SPP 连接已断开".to_string()));
    }
}

/// Enumerate paired BlueZ devices AND inspect active A2DP `MediaTransport1`
/// codec/sample rate using D-Bus `org.bluez` ObjectManager.
async fn scan_bluez_devices(
    preferred_mac: Option<&str>,
) -> Result<(Vec<BtDevice>, Option<ActiveAudioCodec>), String> {
    let conn = zbus::Connection::system()
        .await
        .map_err(|e| format!("无法连接系统 D-Bus: {e}"))?;

    let proxy = zbus::fdo::ObjectManagerProxy::builder(&conn)
        .destination("org.bluez")
        .map_err(|e| e.to_string())?
        .path("/")
        .map_err(|e| e.to_string())?
        .build()
        .await
        .map_err(|e| format!("无法访问 BlueZ ObjectManager: {e}"))?;

    let objects = proxy
        .get_managed_objects()
        .await
        .map_err(|e| format!("读取 BlueZ 设备列表失败: {e}"))?;

    let mut devices = Vec::new();
    let mut transports: Vec<(String, String, u8, Vec<u8>)> = Vec::new();

    for (path, ifaces) in objects {
        if let Some(props) = ifaces.get("org.bluez.Device1") {
            let mac = props
                .get("Address")
                .and_then(|v| String::try_from(v.clone()).ok())
                .unwrap_or_default();
            if !mac.is_empty() {
                let name = props
                    .get("Alias")
                    .or_else(|| props.get("Name"))
                    .and_then(|v| String::try_from(v.clone()).ok())
                    .unwrap_or_else(|| mac.clone());
                let paired = props
                    .get("Paired")
                    .and_then(|v| bool::try_from(v.clone()).ok())
                    .unwrap_or(false);
                let connected = props
                    .get("Connected")
                    .and_then(|v| bool::try_from(v.clone()).ok())
                    .unwrap_or(false);
                let uuids: Vec<String> = props
                    .get("UUIDs")
                    .and_then(|v| Vec::<String>::try_from(v.clone()).ok())
                    .unwrap_or_default();

                let has_edifier_spp = uuids
                    .iter()
                    .any(|u| u.eq_ignore_ascii_case(SPP_UUID))
                    || name.to_ascii_lowercase().contains("edifier")
                    || name.to_ascii_lowercase().contains("neobuds");

                if paired || connected || has_edifier_spp {
                    devices.push(BtDevice {
                        mac,
                        name,
                        object_path: path.to_string(),
                        paired,
                        connected,
                        has_edifier_spp,
                    });
                }
            }
        }

        if let Some(tprops) = ifaces.get("org.bluez.MediaTransport1") {
            let dev_path = tprops
                .get("Device")
                .and_then(|v| zbus::zvariant::OwnedObjectPath::try_from(v.clone()).ok())
                .map(|p| p.to_string())
                .unwrap_or_default();
            let state = tprops
                .get("State")
                .and_then(|v| String::try_from(v.clone()).ok())
                .unwrap_or_default();
            let codec_byte = tprops
                .get("Codec")
                .and_then(|v| u8::try_from(v.clone()).ok());
            let config_bytes = tprops
                .get("Configuration")
                .and_then(|v| Vec::<u8>::try_from(v.clone()).ok())
                .unwrap_or_default();

            if let Some(c) = codec_byte {
                transports.push((dev_path, state, c, config_bytes));
            }
        }
    }

    devices.sort_by(|a, b| {
        b.has_edifier_spp
            .cmp(&a.has_edifier_spp)
            .then(b.connected.cmp(&a.connected))
            .then(a.name.cmp(&b.name))
    });

    // Match active A2DP transport for the tracked/preferred Edifier device
    let target_dev_path = preferred_mac
        .and_then(|mac| {
            devices
                .iter()
                .find(|d| d.mac.eq_ignore_ascii_case(mac))
                .map(|d| d.object_path.as_str())
        })
        .or_else(|| {
            devices
                .iter()
                .find(|d| d.has_edifier_spp && d.connected)
                .map(|d| d.object_path.as_str())
        })
        .or_else(|| {
            devices
                .iter()
                .find(|d| d.connected)
                .map(|d| d.object_path.as_str())
        });

    let active_codec = target_dev_path.and_then(|target_path| {
        let mut matching: Vec<_> = transports
            .iter()
            .filter(|(dp, _, _, _)| dp == target_path)
            .collect();
        // Prefer active streaming transport over idle
        matching.sort_by_key(|(_, st, _, _)| if st == "active" { 0 } else { 1 });
        matching
            .into_iter()
            .find_map(|(_, _, codec_byte, cfg)| parse_a2dp_transport_codec(*codec_byte, cfg))
    });

    Ok((devices, active_codec))
}

struct SppProfileHandler {
    fd_tx: Mutex<Option<tokio::sync::oneshot::Sender<OwnedFd>>>,
}

#[zbus::interface(name = "org.bluez.Profile1")]
impl SppProfileHandler {
    async fn release(&self) {}

    async fn new_connection(
        &self,
        _device: ObjectPath<'_>,
        fd: zbus::zvariant::OwnedFd,
        _fd_properties: HashMap<String, OwnedValue>,
    ) {
        if let Some(tx) = self.fd_tx.lock().unwrap().take() {
            // Convert zbus OwnedFd into std::os::fd::OwnedFd
            let std_fd: OwnedFd = fd.into();
            let _ = tx.send(std_fd);
        }
    }

    async fn request_disconnection(&self, _device: ObjectPath<'_>) {}
}

/// Connect to Edifier SPP UUID: direct Linux RFCOMM via SDP channel lookup first
/// (fast ~100ms, zero-root, verified live on ch 18), with BlueZ ProfileManager1 fallback.
async fn connect_spp(mac: &str, object_path: Option<&str>) -> Result<OwnedFd, String> {
    let mac_owned = mac.to_string();
    let raw_res = tokio::task::spawn_blocking(move || connect_via_raw_rfcomm(&mac_owned))
        .await
        .map_err(|e| format!("RFCOMM 线程异常: {e}"))
        .and_then(|r| r);

    match raw_res {
        Ok(fd) => Ok(fd),
        Err(raw_err) => match connect_via_bluez_profile(mac, object_path).await {
            Ok(fd) => Ok(fd),
            Err(dbus_err) => Err(format!(
                "未能建立 SPP 连接（请确认耳机已开机并已连到电脑）: RFCOMM={raw_err}; D-Bus={dbus_err}"
            )),
        },
    }
}

async fn connect_via_bluez_profile(mac: &str, object_path: Option<&str>) -> Result<OwnedFd, String> {
    let conn = zbus::Connection::system()
        .await
        .map_err(|e| format!("D-Bus 连接失败: {e}"))?;

    let dev_path = if let Some(p) = object_path {
        p.to_string()
    } else {
        format!("/org/bluez/hci0/dev_{}", mac.replace(':', "_").to_uppercase())
    };

    let (fd_tx, fd_rx) = tokio::sync::oneshot::channel::<OwnedFd>();
    let profile_path = format!(
        "/org/neobuds_pc/spp_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() % 1_000_000)
            .unwrap_or(1)
    );

    conn.object_server()
        .at(
            profile_path.as_str(),
            SppProfileHandler {
                fd_tx: Mutex::new(Some(fd_tx)),
            },
        )
        .await
        .map_err(|e| format!("注册本地 D-Bus Profile 失败: {e}"))?;

    let pm_proxy = zbus::Proxy::new(
        &conn,
        "org.bluez",
        "/org/bluez",
        "org.bluez.ProfileManager1",
    )
    .await
    .map_err(|e| format!("获取 ProfileManager1 失败: {e}"))?;

    let mut opts: HashMap<&str, Value<'_>> = HashMap::new();
    opts.insert("Role", Value::from("client"));
    opts.insert("Name", Value::from("NeoBuds Evo Control"));
    opts.insert("AutoConnect", Value::from(false));

    let obj_path = ObjectPath::try_from(profile_path.as_str()).map_err(|e| e.to_string())?;
    pm_proxy
        .call_method("RegisterProfile", &(obj_path.clone(), SPP_UUID, opts))
        .await
        .map_err(|e| format!("BlueZ RegisterProfile 失败: {e}"))?;

    let dev_proxy = zbus::Proxy::new(&conn, "org.bluez", dev_path.as_str(), "org.bluez.Device1")
        .await
        .map_err(|e| format!("获取 Device1 代理失败: {e}"))?;

    let connect_res = tokio::time::timeout(
        Duration::from_secs(10),
        dev_proxy.call_method("ConnectProfile", &(SPP_UUID,)),
    )
    .await;

    let fd_res = match connect_res {
        Ok(Ok(_)) => tokio::time::timeout(Duration::from_secs(5), fd_rx)
            .await
            .map_err(|_| "等待 RFCOMM 文件描述符超时".to_string())
            .and_then(|r| r.map_err(|_| "未收到 RFCOMM 句柄".to_string())),
        Ok(Err(e)) => Err(format!("BlueZ ConnectProfile 失败: {e}")),
        Err(_) => Err("连接耳机超时（请确认耳机已取出并已连接电脑）".to_string()),
    };

    // Unregister temporary profile cleanly
    let _ = pm_proxy.call_method("UnregisterProfile", &(obj_path,)).await;

    fd_res
}

/// Direct Linux `AF_BLUETOOTH` / `BTPROTO_RFCOMM` connection.
/// Tries NeoBuds Evo's verified BES SPP channel (18) immediately (~100ms),
/// falling back to `sdptool records` dynamic SDP lookup if another channel is used.
fn connect_via_raw_rfcomm(mac: &str) -> Result<OwnedFd, String> {
    let bdaddr = parse_mac_reversed(mac)?;

    // Fast path: try channel 18 first (NeoBuds Evo `edif` SPP service channel),
    // then dynamically look up via SDP if needed.
    if let Ok(fd) = open_rfcomm_channel(bdaddr, 18) {
        return Ok(fd);
    }

    if let Some(sdp_ch) = find_rfcomm_channel_sdp(mac) {
        if sdp_ch != 18 {
            return open_rfcomm_channel(bdaddr, sdp_ch);
        }
    }

    Err("无法连接 RFCOMM 通道（请确认耳机已连接电脑）".to_string())
}

fn open_rfcomm_channel(bdaddr: [u8; 6], channel: u8) -> Result<OwnedFd, String> {
    const AF_BLUETOOTH: libc::c_int = 31;
    const BTPROTO_RFCOMM: libc::c_int = 3;

    #[repr(C)]
    struct SockAddrRc {
        rc_family: libc::sa_family_t,
        rc_bdaddr: [u8; 6],
        rc_channel: u8,
    }

    let sock = unsafe { libc::socket(AF_BLUETOOTH, libc::SOCK_STREAM, BTPROTO_RFCOMM) };
    if sock < 0 {
        return Err(format!(
            "socket(AF_BLUETOOTH) 失败: {}",
            std::io::Error::last_os_error()
        ));
    }

    let addr = SockAddrRc {
        rc_family: AF_BLUETOOTH as libc::sa_family_t,
        rc_bdaddr: bdaddr,
        rc_channel: channel,
    };

    let ret = unsafe {
        libc::connect(
            sock,
            &addr as *const SockAddrRc as *const libc::sockaddr,
            std::mem::size_of::<SockAddrRc>() as libc::socklen_t,
        )
    };
    if ret < 0 {
        let err = std::io::Error::last_os_error();
        unsafe { libc::close(sock) };
        return Err(format!("RFCOMM connect(ch={channel}) 失败: {err}"));
    }

    Ok(unsafe { OwnedFd::from_raw_fd(sock) })
}

fn parse_mac_reversed(mac: &str) -> Result<[u8; 6], String> {
    let parts: Vec<&str> = mac.split(':').collect();
    if parts.len() != 6 {
        return Err(format!("无效 MAC 地址: {mac}"));
    }
    let mut out = [0u8; 6];
    for (i, part) in parts.iter().enumerate() {
        out[5 - i] = u8::from_str_radix(part, 16).map_err(|_| format!("无效 MAC 字节: {part}"))?;
    }
    Ok(out)
}

fn find_rfcomm_channel_sdp(mac: &str) -> Option<u8> {
    let output = Command::new("sdptool")
        .args(["records", mac])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut in_edifier = false;
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("service rec") {
            in_edifier = false;
        }
        if lower.contains("edf00000") || lower.contains("service name: edif") {
            in_edifier = true;
        }
        if in_edifier && lower.contains("channel:") {
            if let Some(ch_str) = line.split(':').nth(1) {
                if let Ok(ch) = ch_str.trim().parse::<u8>() {
                    return Some(ch);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_a2dp_ldac_48k_and_96k() {
        // Real BlueZ MediaTransport1 Configuration from NeoBuds Evo on LDAC 48kHz
        let ldac_48 = parse_a2dp_transport_codec(0xFF, &[0x2D, 0x01, 0x00, 0x00, 0xAA, 0x00, 0x10, 0x01])
            .expect("should parse LDAC 48k");
        assert_eq!(ldac_48.codec_name, "LDAC");
        assert_eq!(ldac_48.sample_rate, "48K");
        assert!(ldac_48.is_hi_res);

        let ldac_96 = parse_a2dp_transport_codec(0xFF, &[0x2D, 0x01, 0x00, 0x00, 0xAA, 0x00, 0x04, 0x01])
            .expect("should parse LDAC 96k");
        assert_eq!(ldac_96.codec_name, "LDAC");
        assert_eq!(ldac_96.sample_rate, "96K");
        assert!(ldac_96.is_hi_res);
    }

    #[test]
    fn test_parse_a2dp_sbc_and_aac() {
        let sbc = parse_a2dp_transport_codec(0x00, &[0x11, 0x15, 0x02, 0x35])
            .expect("should parse SBC 48k");
        assert_eq!(sbc.codec_name, "SBC");
        assert_eq!(sbc.sample_rate, "48K");
        assert!(!sbc.is_hi_res);

        let aac = parse_a2dp_transport_codec(0x02, &[0x80, 0x01, 0x0C, 0x83, 0xE8, 0x00])
            .expect("should parse AAC 44.1k");
        assert_eq!(aac.codec_name, "AAC");
        assert_eq!(aac.sample_rate, "44.1K");
        assert!(!aac.is_hi_res);
    }
}
