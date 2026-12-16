# Edifier NeoBuds Evo Bluetooth Control Protocol (`EC_v8.5.6`)

Decompiled from `EC_v8.5.6_303-jiagu_1796215155.apk` (`classes4.dex`, `classes3.dex`, and AES-256-CBC decrypted `assets/products_release.json`).
All 61 `lib/arm64-v8a/*.so` native libraries were scanned and contain no Edifier Bluetooth protocol logic; the entire control protocol is implemented in Kotlin/Dalvik bytecode in `classes4.dex`.

> **Tooling note**: Craft Anything MCP tools (`core_target_open`, `native_strings_find`, `native_function_pseudocode`) were not available in this session's toolset; decompilation was performed directly from the APK's DEX bytecode (`classes4.dex` / `classes3.dex`) via `baksmali` and DEX structure parsing, with exact `classes4.dex` method bytecode addresses (`code_off`) listed below.

## 1. Product Profile (`assets/products_release.json`, id = 373)

Decrypted using `CryptUtil.aesCBCDecrypt` (`classes4.dex @ 0x0033ce40`, `AES/CBC/PKCS5Padding`):
- **ProductName / ProductModel**: `NeoBuds Evo` (`ProductScheme = BES`, `IsTWS = true`, `HeadsetType = 1`)
- **Protocol Version**: `2` (`<protocol-version>2</protocol-version>`)
- **Encryption Method**: `16` / `0x10` (`<encryption-method>16</encryption-method>` -> `EncryptionCode.Encryption10`)
- **Classic Bluetooth SPP UUID**: `EDF00000-EDFE-DFED-FEDF-EDFEDFEDFEDF` (`SPPManager.<init>`, `classes4.dex @ 0x00526718`)
- **BLE GATT Search UUID**: `0000e600-0000-1000-8000-00805f9b34fb` (`ProductConstant.NEOBUDS_EVO`)
- **BLE GATT Service UUID**: `4809e601-1a48-11e9-ab14-d663bd873d93`
- **BLE GATT Read/Notify Characteristic**: `48090001-1a48-11e9-ab14-d663bd873d93`
- **BLE GATT Write Characteristic**: `48090002-1a48-11e9-ab14-d663bd873d93`

## 2. Protocol V2 Packet Framing, Encryption, and Checksum

Decompiled function addresses in `classes4.dex`:
- `CommandBean.<init>([B)` (decode): `0x004f0728`
- `CommandBean.<init>(I[BLjava/lang/String;I)` (encode): `0x004f0480`
- `CommandManager.<init>()`: `0x004f5b04` (`bleVersion = 2`, `currentAppCode = 0xEC`, `BleV1CRCCode = 0x2019`)
- `CommandManager.addCRC([B)[B`: `0x004f0ce8`
- `CommandManager.checkCRC(CommandBean)Z`: `0x004f0b18`
- `CommandManager.decryptPayload([B)[B`: `0x004f0d64`
- `CommandManager.encryptPayload([B)[B`: `0x004f0de0`

### Packet Structure (Protocol V2, `bleVersion == 2`)
| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 1 | Header | `0xAA` (App -> Earbuds, `SendHeader`), `0xBB` (Earbuds -> App, `ReceiveHeader`), or `0xCC` (`ReceiveHeaderOld`) |
| 1 | 1 | AppCode | `0xEC` (`ECCommand$CommandAppCode.EC_CODE`) |
| 2 | 1 | CommandIndex | Command opcode (see Section 3) |
| 3..4 | 2 | PayloadLength | Big-endian `u16`: `((b[3] << 8) | b[4])` |
| 5..(5+N-1) | N | EncryptedPayload | Plaintext payload XORed byte-by-byte with `0xA5` (`EncryptionCode.Encryption10.value = 0xA5`) |
| 5+N | 1 | Checksum | 8-bit sum of bytes `0..(5+N-1)` modulo `256` (`sum & 0xFF`), computed **after** XOR encryption |

Total frame size = `N + 6` bytes.

## 3. Command Opcodes & Payload Formats

### 3.1 Device Capabilities (`0xD8` — `device_function_query`)
- Source: `D8Bean.<init>([B)` (`classes4.dex @ 0x004f9b58`)
- **Query**: `cmd = 0xD8`, payload `[]`
- **Response** (`D8Bean`):
  - `payload[0]` (`B0Bean`): bit7 `isTWS`, bit6 `isPeer`, bit5 `isRChannel`, bits0..3 legacy `ancValue`
  - `payload[13]` (`b13EQ`): EQ preset group index
  - `payload[16]` (`b16Tap`): Control Setting `ProductIndex`
  - `payload[17]` (`B17Bean`): bit0 LED, bit1 BeepSwitch, bit2 InEarDetection, bit3 TapSensitivity, bit4 ShowBoxBattery, bit5 GameMode, bit6 BeepVolume, bit7 DeviceReset
  - `payload[18]` (`B18Bean`): LDAC, LHDC, WearingFit, WindNoise, ClearPairingRecord
  - `payload[19]` (`B19Bean`): bit5 `isSupportPressure` ("按压" squeeze controls), bit6 `isSupportTouch`
  - `payload[20]` (`B20Bean`): bit2 `isSupportHiRes`, bit7 `isSupportOnDragTwo` (Dual Device Connection)
  - `payload[22]` (`B22Bean`): bit0 `isSupportHdAudioCodec` (Combined LDAC + LHDC `0x91`/`0x92`), bit7 `isSupportUltraAudioRes`

### 3.2 TWS Battery & Online Status (`0xF2` — `device_state_query`, `0xD0` — `battery_query`)
- Sources: `CommandManager.queryTwsState` (`classes4.dex @ 0x004f2768`), `CommandParser.parseDeviceState` (`classes4.dex @ 0x00432024`)
- **Query**: `cmd = 0xF2`, payload `[]`
- **Response** (`len >= 3`):
  - If `payload[0] == 4`: single headset (`payload[3]` = battery %, `payload[4] == 1` charging)
  - Otherwise TWS:
    - `payload[0]`: connection topology (`1` = Left only, `2` = Right only, `3` = Both L & R connected)
    - `payload[1]`: Left earbud battery percentage (`0..100`; offline if `payload[0] == 2` or `> 100`)
    - `payload[2]`: Right earbud battery percentage (`0..100`; offline if `payload[0] == 1` or `> 100`)
    - `payload[3]` (if `len >= 4`): Charging case battery (`0..100`; `0xFF` or `> 100` = offline)
    - `payload[4]` (if `len >= 5`): bit0..3 charging flag (`== 1`), bit4..7 `ancIsAvailable` (`(b >> 4) == 1`)

### 3.3 Noise Control (ANC) & Ambient Sound Level (`0xCC` query, `0xC1` set)
- Sources:
  - `CommandManager.setANCCommand`: `classes4.dex @ 0x004f296c`
  - `CommandParser.parseAnc`: `classes4.dex @ 0x00431e54`
  - `CommandParserHelper.getANCBean` (case `0x1F`): `classes4.dex @ 0x003ddfec`
  - `CommandParserHelper.getANCSliderBeanArray`: `classes4.dex @ 0x0041de18`
- **Query**: `cmd = 0xCC`, payload `[]`
- **Response** (Protocol V2): `[ancArrayIndex, activeMode, ambientGain]`
- **Set Mode**: `cmd = 0xC1`, **2-byte** payload `[ancArrayIndex, mode]` for ALL mode switches including Ambient Sound (`[0x1F, 0x04]`, `DeviceHomeFragment.setAnc` `classes4.dex @ 0x0026b39c` -> `CommandManager.setANCCommand$default(index, mode, 0, ...)`, verified live on NeoBuds Evo firmware `1.2.0` where a 3-byte packet is ignored for mode switching).
- **Set Ambient Gain** (when already in Ambient Sound mode): `cmd = 0xC1`, **3-byte** payload `[ancArrayIndex, 0x04, gain]` (`CommonTwsFragment.smali` L4125 / `DeviceHomeFragment.smali` L11766).
- **NeoBuds Evo ANC Array (`ancArrayIndex = 0x1F`)**:
  - `0x01`: 深度降噪 (`NOISE_CANCELLATION_HIGH`)
  - `0x02`: 舒适降噪 (`NOISE_CANCELLATION_MEDIUM`)
  - `0x03`: 轻度降噪 (`NOISE_CANCELLATION_LOW`)
  - `0x04`: 环境声 (`AMBIENT_SOUND`, adjustable gain)
    - Wire gain range: `min = 3`, `max = 9`
    - Display formula (`classes4.dex @ 0x0041de18`): `display_level = wire_gain - 6` -> range `-3` to `+3` (max `3` = wire `0x09`)
    - Wire conversion: `wire_gain = display_level + 6`
  - `0x05`: 防风噪 (`WIND_REDUCTION`)
  - `0x06`: 降噪关 (`NOISE_CANCELLATION_OFF`)

### 3.4 Touch / Squeeze Control Settings (`0xF0` query, `0xF1` set)
- Sources:
  - `CommandManager.getControlSettingCommand`: `classes4.dex @ 0x004f16ac`
  - `CommandManager.setControlSettingCommand`: `classes4.dex @ 0x004f305c`
  - `CommandParser.parseControlSetting`: `classes4.dex @ 0x00431f74`
  - `CommandParserHelper.getControlSettingOptions`: `classes4.dex @ 0x003f5a64`
  - `CommandParserHelper.getSameDataToP2D`: `classes4.dex @ 0x00400848`
  - `CommandParserHelper.getTapTitle`: `classes4.dex @ 0x0041ce2c`
  - `ControlSettingsActivity$operationCustomListener$2.click$getMultiValue`: `classes4.dex @ 0x00251a00`
- **Query**: `cmd = 0xF0`, payload `[combineIndex]`
- **Response**: `[combineIndex, actionCode]` or `[combineIndex, actionCode, ancCycleMask]`
- **Set**: `cmd = 0xF1`, payload `[combineIndex, actionCode]` (2 bytes) or `[combineIndex, 0x05, ancCycleMask]` (3 bytes when `actionCode == 0x05` Noise Control Mode in `P0x2D`)
- **Gesture `combineIndex` values**:
  - `0x01`: 左耳 按压2下 (Left Double-Press)
  - `0x02`: 右耳 按压2下 (Right Double-Press)
  - `0x03`: 左耳 按压3下 (Left Triple-Press)
  - `0x04`: 右耳 按压3下 (Right Triple-Press)
  - `0x08`: 左耳 长按 (Left Long-Press)
  - `0x09`: 右耳 长按 (Right Long-Press)
- **Action `actionCode` values (`P0x2D` / `CommandParserHelper.getSameDataToP2D`, verified live against NeoBuds Evo `0xD8[16] == 0x2D` and `0xF0` responses)**:
  - `0x00`: 无 (Disabled / None)
  - `0x01`: 上一曲 (Previous Track)
  - `0x02`: 下一曲 (Next Track)
  - `0x03`: 音量+ (Volume Up)
  - `0x04`: 音量- (Volume Down)
  - `0x05`: 降噪模式 (Noise Control Mode cycle; 3rd byte bitmask: bit `i` = `1 << i` for ANC mode index `0..5`, e.g. `0x29` = Deep + Ambient + Off)
  - `0x06`: 音效模式 (Sound / EQ Mode)
  - `0x07`: 语音助手 (Voice Assistant)

### 3.5 HD Audio Codec — LDAC & LHDC (`0x91` query, `0x92` set)
- Sources:
  - `CommandManager.queryHDAudioCodecMode`: `classes4.dex @ 0x004f22a8`
  - `CommandManager.setLDACAndLHDCState`: `classes4.dex @ 0x004f3848`
  - `CommandParser.parseHDAudioCodec`: `classes4.dex @ 0x0043219c`
  - `HDCodecData$LdacStyle01.<init>`: `classes4.dex @ 0x00439aec`
  - `HDCodecData$LhdcStyle01.<init>`: `classes4.dex @ 0x00439b8c`
- **Query**: `cmd = 0x91`, payload `[]`
- **Response** (`HDAudioCodecBean`): `[hdGroupIndex, ldacValue, lhdcValue]`
- **Set**: `cmd = 0x92`, payload `[hdGroupIndex, ldacValue, lhdcValue]`
  - Default `hdGroupIndex = 0x05` (`HDCodec05`: `LdacStyle01` + `LhdcStyle01` + `ProductRepairAndCloseMultiConnection`; updated dynamically from `0x91` response when connected)
- **LDAC values (`LdacStyle01`, `classes4.dex @ 0x00439aec`)**:
  - `0x00`: 关闭 LDAC (使用默认音频编解码)
  - `0x01`: 44.1/48kHz 采样率 (兼顾音频和连接质量)
  - `0x02`: 96kHz 采样率 (侧重音频质量)
- **LHDC values (`LhdcStyle01`, `classes4.dex @ 0x00439b8c`)**:
  - `0x00`: 关闭 LHDC (使用默认音频编解码)
  - `0x01`: 48kHz 采样率 (兼顾音频和连接质量)
  - `0x02`: 96kHz 采样率 (侧重音频质量)
  - `0x03`: 192kHz 采样率 (臻品音质)

### 3.6 Additional Supported Settings
- **EQ Sound Effects (`EQ 0x20`, verified live `0xD8[13] == 0x20`)**: `CommandManager.setEq` (`classes4.dex @ 0x004f34c4`), `CommandParser.parseEQ` (`classes4.dex @ 0x00432f94`): Query `0xD5`, Set `0xC4` (`0x00` 纯正/经典, `0x01` 动感, `0x02` 清晰人声, `0x03` 发烧友/自定义).
- **Game Mode**: `CommandManager.setSceneModeState` (`classes4.dex @ 0x004f46dc`), `CommandParser.parseGameState` (`classes4.dex @ 0x00433214`): Query `0x08`, Set `0x09` (`[0x00]` Off / `[0x01]` On).
- **Dual Device Connection**: `CommandManager.setDoubleDevice` (`classes4.dex @ 0x004f33f8`): Query `0x7C`, Set `0x7D` (`[0x00]` Off / `[0x01]` On).
- **Firmware Version**: Query `0xC6` (`[]`).
- **Enter Bluetooth Pairing**: `0xCF` (`[]`), **Shutdown**: `0xCE` (`[]`), **Factory Reset**: `0x07` (`[]`).
