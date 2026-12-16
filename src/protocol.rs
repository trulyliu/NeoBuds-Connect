//! Edifier Protocol V2 (Encryption10 / XOR 0xA5) packet framing, command builders,
//! and response parsers derived from EC_v8.5.6 (`CommandBean`, `CommandManager`,
//! `CommandParser`, `CommandParserHelper`, `HDCodecData`, `D8Bean`).
#![allow(dead_code)]

/// Classic Bluetooth SPP RFCOMM UUID advertised by Edifier NeoBuds Evo.
pub const SPP_UUID: &str = "edf00000-edfe-dfed-fedf-edfedfedfedf";

/// BLE GATT UUIDs from decrypted `assets/products_release.json` (id = 373).
pub const BLE_SERVICE_UUID: &str = "4809e601-1a48-11e9-ab14-d663bd873d93";
pub const BLE_READ_UUID: &str = "48090001-1a48-11e9-ab14-d663bd873d93";
pub const BLE_WRITE_UUID: &str = "48090002-1a48-11e9-ab14-d663bd873d93";

/// Protocol V2 framing constants.
pub const HEADER_SEND: u8 = 0xAA;
pub const HEADER_RECV: u8 = 0xBB;
pub const HEADER_RECV_OLD: u8 = 0xCC;
pub const APP_CODE_EC: u8 = 0xEC;
pub const XOR_KEY_ENCRYPTION_10: u8 = 0xA5;

/// Default NeoBuds Evo capability indices (updated dynamically from device replies).
pub const DEFAULT_ANC_ARRAY_INDEX: u8 = 0x1F;
pub const DEFAULT_HD_CODEC_GROUP_INDEX: u8 = 0x05;

/// Ambient sound gain wire range for ANC 0x1F (`min = 3`, `max = 9`, display = `wire - 6`).
pub const AMBIENT_GAIN_WIRE_MIN: u8 = 3;
pub const AMBIENT_GAIN_WIRE_MAX: u8 = 9;
pub const AMBIENT_GAIN_DISPLAY_OFFSET: i8 = -6;

/// Command opcodes from `com.edifier.product_connect.command.CommandIndex`.
pub mod cmd {
    pub const DEVICE_RESET: u8 = 0x07;
    pub const GAME_STATE_QUERY: u8 = 0x08;
    pub const GAME_STATE_SET: u8 = 0x09;
    pub const LHDC_STATE_QUERY: u8 = 0x37;
    pub const LHDC_STATE_SET: u8 = 0x38;
    pub const LDAC_STATE_QUERY: u8 = 0x48;
    pub const LDAC_STATE_SET: u8 = 0x49;
    pub const ONE_TO_TWO_QUERY: u8 = 0x7C;
    pub const ONE_TO_TWO_SET: u8 = 0x7D;
    pub const QUERY_HD_AUDIO_CODEC: u8 = 0x91;
    pub const SET_HD_AUDIO_CODEC: u8 = 0x92;
    pub const ANC_SET: u8 = 0xC1;
    pub const EQ_SET: u8 = 0xC4;
    pub const VERSION_QUERY: u8 = 0xC6;
    pub const CLEAR_PAIRING_RECORD: u8 = 0xC7;
    pub const MAC_QUERY: u8 = 0xC8;
    pub const NAME_QUERY: u8 = 0xC9;
    pub const NAME_SET: u8 = 0xCA;
    pub const ANC_QUERY: u8 = 0xCC;
    pub const SHUTDOWN: u8 = 0xCE;
    pub const REPAIR: u8 = 0xCF;
    pub const BATTERY_QUERY: u8 = 0xD0;
    pub const EQ_QUERY: u8 = 0xD5;
    pub const DEVICE_FUNCTION_QUERY: u8 = 0xD8;
    pub const CONTROL_QUERY: u8 = 0xF0;
    pub const CONTROL_SET: u8 = 0xF1;
    pub const DEVICE_STATE_QUERY: u8 = 0xF2;
    pub const IN_EAR_QUERY: u8 = 0xFB;
    pub const IN_EAR_SET: u8 = 0xFC;
}

/// Decoded Protocol V2 packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub header: u8,
    pub app_code: u8,
    pub command: u8,
    pub payload: Vec<u8>,
}

/// Build an outgoing Protocol V2 packet (Encryption10: payload XOR 0xA5, 8-bit sum checksum).
pub fn encode_v2_packet(command: u8, payload: &[u8]) -> Vec<u8> {
    let len = payload.len();
    let mut buf = Vec::with_capacity(len + 6);
    buf.push(HEADER_SEND);
    buf.push(APP_CODE_EC);
    buf.push(command);
    buf.push(((len >> 8) & 0xFF) as u8);
    buf.push((len & 0xFF) as u8);
    for &b in payload {
        buf.push(b ^ XOR_KEY_ENCRYPTION_10);
    }
    let checksum = buf.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    buf.push(checksum);
    buf
}

/// Format raw bytes as uppercase space-separated hex string.
pub fn to_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Incremental stream decoder for incoming Protocol V2 RFCOMM packets.
#[derive(Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
}

impl FrameDecoder {
    pub fn push(&mut self, data: &[u8]) -> Vec<(Packet, Vec<u8>)> {
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();

        loop {
            // Advance to next valid receive header (0xBB or 0xCC)
            if let Some(pos) = self
                .buf
                .iter()
                .position(|&b| b == HEADER_RECV || b == HEADER_RECV_OLD)
            {
                if pos > 0 {
                    self.buf.drain(..pos);
                }
            } else {
                self.buf.clear();
                break;
            }

            if self.buf.len() < 6 {
                break;
            }

            let app_code = self.buf[1];
            if app_code != APP_CODE_EC {
                self.buf.remove(0);
                continue;
            }

            let payload_len = ((self.buf[3] as usize) << 8) | (self.buf[4] as usize);
            if payload_len > 1024 {
                // Corrupt header; resync
                self.buf.remove(0);
                continue;
            }

            let total_len = payload_len + 6;
            if self.buf.len() < total_len {
                break;
            }

            let raw: Vec<u8> = self.buf[..total_len].to_vec();
            let expected_crc = raw[..total_len - 1]
                .iter()
                .fold(0u8, |acc, &b| acc.wrapping_add(b));
            if raw[total_len - 1] != expected_crc {
                // Bad checksum; skip one byte and resync
                self.buf.remove(0);
                continue;
            }

            self.buf.drain(..total_len);

            let decrypted: Vec<u8> = raw[5..5 + payload_len]
                .iter()
                .map(|&b| b ^ XOR_KEY_ENCRYPTION_10)
                .collect();

            out.push((
                Packet {
                    header: raw[0],
                    app_code: raw[1],
                    command: raw[2],
                    payload: decrypted,
                },
                raw,
            ));
        }

        out
    }
}

/// Noise Control (ANC) modes for NeoBuds Evo (`ANC 0x1F`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AncMode {
    Deep = 1,
    Medium = 2,
    Low = 3,
    Ambient = 4,
    Wind = 5,
    Off = 6,
}

impl AncMode {
    pub const ALL: [AncMode; 6] = [
        AncMode::Deep,
        AncMode::Medium,
        AncMode::Low,
        AncMode::Ambient,
        AncMode::Wind,
        AncMode::Off,
    ];

    pub fn from_byte(b: u8) -> Option<Self> {
        match b {
            1 => Some(AncMode::Deep),
            2 => Some(AncMode::Medium),
            3 => Some(AncMode::Low),
            4 => Some(AncMode::Ambient),
            5 => Some(AncMode::Wind),
            6 => Some(AncMode::Off),
            _ => None,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            AncMode::Deep => "深度降噪",
            AncMode::Medium => "舒适降噪",
            AncMode::Low => "轻度降噪",
            AncMode::Ambient => "环境声",
            AncMode::Wind => "防风噪",
            AncMode::Off => "降噪关",
        }
    }

    pub fn bit_index(self) -> u8 {
        (self as u8) - 1
    }
}

/// Convert display ambient level (`-3..=+3`) to wire byte (`3..=9`).
pub fn ambient_display_to_wire(display: i8) -> u8 {
    let clamped = display.clamp(-3, 3);
    (clamped - AMBIENT_GAIN_DISPLAY_OFFSET) as u8
}

/// Convert wire byte (`3..=9`) to display ambient level (`-3..=+3`).
pub fn ambient_wire_to_display(wire: u8) -> i8 {
    let clamped = wire.clamp(AMBIENT_GAIN_WIRE_MIN, AMBIENT_GAIN_WIRE_MAX);
    (clamped as i8) + AMBIENT_GAIN_DISPLAY_OFFSET
}

/// Which earbud side is selected in Touch/Squeeze Controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EarSide {
    Left,
    Right,
}

/// Gesture slots (`combineIndex` in `0xF0`/`0xF1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureSlot {
    LeftDouble = 0x01,
    RightDouble = 0x02,
    LeftTriple = 0x03,
    RightTriple = 0x04,
    LeftLong = 0x08,
    RightLong = 0x09,
}

impl GestureSlot {
    pub const ALL: [GestureSlot; 6] = [
        GestureSlot::LeftDouble,
        GestureSlot::RightDouble,
        GestureSlot::LeftTriple,
        GestureSlot::RightTriple,
        GestureSlot::LeftLong,
        GestureSlot::RightLong,
    ];

    pub fn for_side(side: EarSide) -> [GestureSlot; 3] {
        match side {
            EarSide::Left => [
                GestureSlot::LeftDouble,
                GestureSlot::LeftTriple,
                GestureSlot::LeftLong,
            ],
            EarSide::Right => [
                GestureSlot::RightDouble,
                GestureSlot::RightTriple,
                GestureSlot::RightLong,
            ],
        }
    }

    pub fn from_byte(b: u8) -> Option<Self> {
        match b {
            0x01 => Some(GestureSlot::LeftDouble),
            0x02 => Some(GestureSlot::RightDouble),
            0x03 => Some(GestureSlot::LeftTriple),
            0x04 => Some(GestureSlot::RightTriple),
            0x08 => Some(GestureSlot::LeftLong),
            0x09 => Some(GestureSlot::RightLong),
            _ => None,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            GestureSlot::LeftDouble | GestureSlot::RightDouble => "按压2下",
            GestureSlot::LeftTriple | GestureSlot::RightTriple => "按压3下",
            GestureSlot::LeftLong | GestureSlot::RightLong => "长按",
        }
    }
}

/// Control actions for NeoBuds Evo (`P0x2D` / `CommandParserHelper.getSameDataToP2D`,
/// verified live against NeoBuds Evo `0xD8[16] == 0x2D` and `0xF0` responses).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlAction {
    None = 0x00,
    PrevTrack = 0x01,
    NextTrack = 0x02,
    VolumeUp = 0x03,
    VolumeDown = 0x04,
    AncMode = 0x05,
    SoundMode = 0x06,
    VoiceAssistant = 0x07,
}

impl ControlAction {
    pub const ALL: [ControlAction; 8] = [
        ControlAction::PrevTrack,
        ControlAction::NextTrack,
        ControlAction::VolumeUp,
        ControlAction::VolumeDown,
        ControlAction::AncMode,
        ControlAction::SoundMode,
        ControlAction::VoiceAssistant,
        ControlAction::None,
    ];

    pub fn from_byte(b: u8) -> Self {
        match b {
            0x01 => ControlAction::PrevTrack,
            0x02 => ControlAction::NextTrack,
            0x03 => ControlAction::VolumeUp,
            0x04 => ControlAction::VolumeDown,
            0x05 => ControlAction::AncMode,
            0x06 => ControlAction::SoundMode,
            0x07 => ControlAction::VoiceAssistant,
            _ => ControlAction::None,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            ControlAction::None => "无",
            ControlAction::PrevTrack => "上一曲",
            ControlAction::NextTrack => "下一曲",
            ControlAction::VolumeUp => "音量+",
            ControlAction::VolumeDown => "音量-",
            ControlAction::AncMode => "降噪模式",
            ControlAction::SoundMode => "音效模式",
            ControlAction::VoiceAssistant => "语音助手",
        }
    }
}

/// LDAC codec options (`HDCodecData$LdacStyle01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LdacMode {
    Off = 0x00,
    Rate44Or48k = 0x01,
    Rate96k = 0x02,
}

impl LdacMode {
    pub fn from_byte(b: u8) -> Self {
        match b {
            0x01 => LdacMode::Rate44Or48k,
            0x02 => LdacMode::Rate96k,
            _ => LdacMode::Off,
        }
    }

    pub fn title_zh(self) -> &'static str {
        match self {
            LdacMode::Rate96k => "96kHz采样率",
            LdacMode::Rate44Or48k => "44.1/48kHz采样率",
            LdacMode::Off => "关闭LDAC",
        }
    }

    pub fn subtitle_zh(self) -> &'static str {
        match self {
            LdacMode::Rate96k => "侧重音频质量",
            LdacMode::Rate44Or48k => "兼顾音频和连接质量",
            LdacMode::Off => "使用默认音频编解码",
        }
    }
}

/// LHDC codec options (`HDCodecData$LhdcStyle01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LhdcMode {
    Off = 0x00,
    Rate48k = 0x01,
    Rate96k = 0x02,
    Rate192k = 0x03,
}

impl LhdcMode {
    pub fn from_byte(b: u8) -> Self {
        match b {
            0x01 => LhdcMode::Rate48k,
            0x02 => LhdcMode::Rate96k,
            0x03 => LhdcMode::Rate192k,
            _ => LhdcMode::Off,
        }
    }

    pub fn title_zh(self) -> &'static str {
        match self {
            LhdcMode::Rate192k => "192kHz采样率",
            LhdcMode::Rate96k => "96kHz采样率",
            LhdcMode::Rate48k => "48kHz采样率",
            LhdcMode::Off => "关闭LHDC",
        }
    }

    pub fn subtitle_zh(self) -> &'static str {
        match self {
            LhdcMode::Rate192k => "臻品音质",
            LhdcMode::Rate96k => "侧重音频质量",
            LhdcMode::Rate48k => "兼顾音频和连接质量",
            LhdcMode::Off => "使用默认音频编解码",
        }
    }
}

/// EQ preset modes for NeoBuds Evo (`EQ 0x20`, verified live `0xD8[13] == 0x20`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqPreset {
    Classic = 0x00,
    Dynamic = 0x01,
    ClearVocal = 0x02,
    Custom = 0x03,
}

impl EqPreset {
    pub const ALL: [EqPreset; 4] = [
        EqPreset::Classic,
        EqPreset::Dynamic,
        EqPreset::ClearVocal,
        EqPreset::Custom,
    ];

    pub fn from_byte(b: u8) -> Self {
        match b {
            0x01 => EqPreset::Dynamic,
            0x02 => EqPreset::ClearVocal,
            0x03 => EqPreset::Custom,
            _ => EqPreset::Classic,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            EqPreset::Classic => "纯正",
            EqPreset::Dynamic => "动感",
            EqPreset::ClearVocal => "清晰人声",
            EqPreset::Custom => "发烧友",
        }
    }
}

/// Parsed TWS battery and online state from `0xF2`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwsBattery {
    pub left_online: bool,
    pub right_online: bool,
    pub left_pct: Option<u8>,
    pub right_pct: Option<u8>,
    pub case_pct: Option<u8>,
    pub charging: bool,
    pub anc_available: bool,
}

impl Default for TwsBattery {
    fn default() -> Self {
        Self {
            left_online: true,
            right_online: true,
            left_pct: Some(51),
            right_pct: Some(45),
            case_pct: None,
            charging: false,
            anc_available: true,
        }
    }
}

/// Parsed `0xD8` device feature flags.
#[derive(Debug, Clone, Default)]
pub struct D8Capabilities {
    pub is_tws: bool,
    pub eq_group: u8,
    pub control_product_index: u8,
    pub support_game_mode: bool,
    pub support_in_ear: bool,
    pub support_box_battery: bool,
    pub support_pressure: bool,
    pub support_hires: bool,
    pub support_dual_device: bool,
    pub support_hd_codec: bool,
}

pub fn parse_d8(payload: &[u8]) -> D8Capabilities {
    let b = |i: usize| payload.get(i).copied().unwrap_or(0);
    let b0 = b(0);
    let b17 = b(17);
    let b19 = b(19);
    let b20 = b(20);
    let b22 = b(22);
    D8Capabilities {
        is_tws: (b0 >> 7) & 1 == 1,
        eq_group: b(13),
        control_product_index: b(16),
        support_in_ear: (b17 >> 2) & 1 == 1,
        support_box_battery: (b17 >> 4) & 1 == 1,
        support_game_mode: (b17 >> 5) & 1 == 1,
        support_pressure: (b19 >> 5) & 1 == 1,
        support_hires: (b20 >> 2) & 1 == 1,
        support_dual_device: (b20 >> 7) & 1 == 1,
        support_hd_codec: (b22 & 1) == 1,
    }
}

pub fn parse_tws_battery(payload: &[u8]) -> Option<TwsBattery> {
    if payload.len() < 3 {
        return None;
    }
    if payload[0] == 4 {
        let bat = payload.get(3).copied().filter(|&v| v <= 100);
        let chg = payload.get(4).copied().unwrap_or(0) == 1;
        return Some(TwsBattery {
            left_online: true,
            right_online: true,
            left_pct: bat,
            right_pct: bat,
            case_pct: None,
            charging: chg,
            anc_available: true,
        });
    }
    let topo = payload[0];
    let left_online = topo != 2 && payload[1] <= 100;
    let right_online = topo != 1 && payload[2] <= 100;
    let left_pct = if left_online { Some(payload[1]) } else { None };
    let right_pct = if right_online { Some(payload[2]) } else { None };
    let case_pct = payload.get(3).copied().filter(|&v| v <= 100 && v > 0);
    let charging = payload.get(4).copied().unwrap_or(0) & 0x0F == 1;
    let anc_available = if payload.len() >= 6 {
        (payload[4] >> 4) == 1
    } else {
        true
    };
    Some(TwsBattery {
        left_online,
        right_online,
        left_pct,
        right_pct,
        case_pct,
        charging,
        anc_available,
    })
}

// --- Command builders ---

pub fn build_query_d8() -> Vec<u8> {
    encode_v2_packet(cmd::DEVICE_FUNCTION_QUERY, &[])
}

pub fn build_query_tws_state() -> Vec<u8> {
    encode_v2_packet(cmd::DEVICE_STATE_QUERY, &[])
}

pub fn build_query_anc() -> Vec<u8> {
    encode_v2_packet(cmd::ANC_QUERY, &[])
}

/// Switch ANC mode (always 2-byte payload `[ancArrayIndex, mode]`, matching Android
/// `DeviceHomeFragment` -> `CommandManager.setANCCommand$default(index, mode, 0, ...)`).
/// NeoBuds Evo firmware requires this 2-byte packet to enter Ambient Sound (`0x04`)
/// from any other ANC mode; sending a 3-byte gain packet while not in Ambient mode
/// does not switch the DSP mode.
pub fn build_set_anc_mode(anc_array_index: u8, mode: AncMode) -> Vec<u8> {
    encode_v2_packet(cmd::ANC_SET, &[anc_array_index, mode as u8])
}

/// Adjust Ambient Sound gain (`-3..=+3` -> wire `3..=9`) while in Ambient Sound mode
/// (3-byte payload `[ancArrayIndex, 0x04, wire_gain]`, matching Android slider handler).
pub fn build_set_ambient_gain(anc_array_index: u8, ambient_display: i8) -> Vec<u8> {
    let wire_gain = ambient_display_to_wire(ambient_display);
    encode_v2_packet(
        cmd::ANC_SET,
        &[anc_array_index, AncMode::Ambient as u8, wire_gain],
    )
}

pub fn build_query_control(slot: GestureSlot) -> Vec<u8> {
    encode_v2_packet(cmd::CONTROL_QUERY, &[slot as u8])
}

pub fn build_set_control(slot: GestureSlot, action: ControlAction, anc_cycle_mask: Option<u8>) -> Vec<u8> {
    if action == ControlAction::AncMode {
        let mask = anc_cycle_mask.unwrap_or(0x29); // Deep + Ambient + Off
        encode_v2_packet(cmd::CONTROL_SET, &[slot as u8, action as u8, mask])
    } else {
        encode_v2_packet(cmd::CONTROL_SET, &[slot as u8, action as u8])
    }
}

pub fn build_query_hd_codec() -> Vec<u8> {
    encode_v2_packet(cmd::QUERY_HD_AUDIO_CODEC, &[])
}

pub fn build_set_hd_codec(group_index: u8, ldac: LdacMode, lhdc: LhdcMode) -> Vec<u8> {
    encode_v2_packet(
        cmd::SET_HD_AUDIO_CODEC,
        &[group_index, ldac as u8, lhdc as u8],
    )
}

pub fn build_query_eq() -> Vec<u8> {
    encode_v2_packet(cmd::EQ_QUERY, &[])
}

pub fn build_set_eq(preset: EqPreset) -> Vec<u8> {
    encode_v2_packet(cmd::EQ_SET, &[preset as u8])
}

pub fn build_query_game_mode() -> Vec<u8> {
    encode_v2_packet(cmd::GAME_STATE_QUERY, &[])
}

pub fn build_set_game_mode(enabled: bool) -> Vec<u8> {
    encode_v2_packet(cmd::GAME_STATE_SET, &[u8::from(enabled)])
}

pub fn build_query_dual_device() -> Vec<u8> {
    encode_v2_packet(cmd::ONE_TO_TWO_QUERY, &[])
}

pub fn build_set_dual_device(enabled: bool) -> Vec<u8> {
    encode_v2_packet(cmd::ONE_TO_TWO_SET, &[u8::from(enabled)])
}

pub fn build_query_version() -> Vec<u8> {
    encode_v2_packet(cmd::VERSION_QUERY, &[])
}

pub fn build_query_name() -> Vec<u8> {
    encode_v2_packet(cmd::NAME_QUERY, &[])
}

pub fn build_repair() -> Vec<u8> {
    encode_v2_packet(cmd::REPAIR, &[])
}

pub fn build_shutdown() -> Vec<u8> {
    encode_v2_packet(cmd::SHUTDOWN, &[])
}

pub fn build_factory_reset() -> Vec<u8> {
    encode_v2_packet(cmd::DEVICE_RESET, &[])
}

/// Human-readable command name for protocol log.
pub fn command_name(opcode: u8) -> &'static str {
    match opcode {
        cmd::DEVICE_FUNCTION_QUERY => "查询功能集(0xD8)",
        cmd::DEVICE_STATE_QUERY => "查询电量/在线(0xF2)",
        cmd::BATTERY_QUERY => "查询电量(0xD0)",
        cmd::ANC_QUERY => "查询降噪(0xCC)",
        cmd::ANC_SET => "设置降噪(0xC1)",
        cmd::CONTROL_QUERY => "查询操控(0xF0)",
        cmd::CONTROL_SET => "设置操控(0xF1)",
        cmd::QUERY_HD_AUDIO_CODEC => "查询高清编解码(0x91)",
        cmd::SET_HD_AUDIO_CODEC => "设置高清编解码(0x92)",
        cmd::EQ_QUERY => "查询音效(0xD5)",
        cmd::EQ_SET => "设置音效(0xC4)",
        cmd::GAME_STATE_QUERY => "查询游戏模式(0x08)",
        cmd::GAME_STATE_SET => "设置游戏模式(0x09)",
        cmd::ONE_TO_TWO_QUERY => "查询双设备(0x7C)",
        cmd::ONE_TO_TWO_SET => "设置双设备(0x7D)",
        cmd::VERSION_QUERY => "查询固件版本(0xC6)",
        cmd::NAME_QUERY => "查询设备名(0xC9)",
        cmd::REPAIR => "重新配对(0xCF)",
        cmd::SHUTDOWN => "关机(0xCE)",
        cmd::DEVICE_RESET => "恢复出厂(0x07)",
        _ => "未知指令",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_v2_packet_encode_and_decode_roundtrip() {
        // Switch ANC mode to Ambient (0x04): must be 2-byte payload [0x1F, 0x04]
        let tx_mode = build_set_anc_mode(0x1F, AncMode::Ambient);
        assert_eq!(tx_mode[0], 0xAA);
        assert_eq!(tx_mode[1], 0xEC);
        assert_eq!(tx_mode[2], 0xC1);
        assert_eq!(tx_mode[3], 0x00);
        assert_eq!(tx_mode[4], 0x02);
        assert_eq!(tx_mode[5], 0x1F ^ 0xA5);
        assert_eq!(tx_mode[6], 0x04 ^ 0xA5);
        let mode_crc = tx_mode[..7].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        assert_eq!(tx_mode[7], mode_crc);

        // Set Ambient gain: array 0x1F, Ambient (0x04), display +3 (wire 0x09)
        let tx = build_set_ambient_gain(0x1F, 3);
        assert_eq!(tx[0], 0xAA);
        assert_eq!(tx[1], 0xEC);
        assert_eq!(tx[2], 0xC1);
        assert_eq!(tx[3], 0x00);
        assert_eq!(tx[4], 0x03);
        assert_eq!(tx[5], 0x1F ^ 0xA5);
        assert_eq!(tx[6], 0x04 ^ 0xA5);
        assert_eq!(tx[7], 0x09 ^ 0xA5);
        let expected_crc = tx[..8].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        assert_eq!(tx[8], expected_crc);

        // Simulate receive packet (header 0xBB) with same payload
        let mut rx = tx.clone();
        rx[0] = HEADER_RECV;
        let rx_crc = rx[..8].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        rx[8] = rx_crc;

        let mut dec = FrameDecoder::default();
        let frames = dec.push(&rx);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].0.command, cmd::ANC_SET);
        assert_eq!(frames[0].0.payload, vec![0x1F, 0x04, 0x09]);
        assert_eq!(ambient_wire_to_display(frames[0].0.payload[2]), 3);
    }

    #[test]
    fn test_hd_codec_packet() {
        let pkt = build_set_hd_codec(0x05, LdacMode::Rate96k, LhdcMode::Rate192k);
        assert_eq!(pkt[2], 0x92);
        assert_eq!(pkt[5], 0x05 ^ 0xA5);
        assert_eq!(pkt[6], 0x02 ^ 0xA5);
        assert_eq!(pkt[7], 0x03 ^ 0xA5);
    }

    #[test]
    fn test_control_packet() {
        let pkt = build_set_control(GestureSlot::LeftDouble, ControlAction::NextTrack, None);
        assert_eq!(pkt[2], 0xF1);
        assert_eq!(pkt[4], 2);
        assert_eq!(pkt[5], 0x01 ^ 0xA5);
        assert_eq!(pkt[6], 0x02 ^ 0xA5);
    }
}
