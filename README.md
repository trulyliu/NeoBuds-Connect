# NeoBuds-Connect

Linux 桌面端漫步者 **Edifier NeoBuds Evo** 蓝牙耳机控制应用（使用 Rust + `eframe`/`egui` 构建），让你在连接 Linux PC 时无需掏出手机，即可直接调节耳机的各项核心设置。

## 应用截图

| 主页 · 降噪与环境声控制 | 操控设置 · 左右耳按压手势 | 高清音频编解码 · LDAC / LHDC |
| :---: | :---: | :---: |
| ![主页](screenshots/home.png) | ![操控设置](screenshots/controls.png) | ![高清音频编解码](screenshots/codec.png) |

## 主要功能

- **降噪与环境声模式**：支持一键切换 6 种模式（深度降噪、舒适降噪、轻度降噪、环境声、防风噪、降噪关），右侧滑块支持 `-3` 到 `+3` 七档环境声强弱调节。
- **实时电量监控**：通过蓝牙 SPP 通道自动连接并同步左耳、右耳及充电盒在线状态与电量。
- **按压操控设置**：支持分别配置左耳 / 右耳的「按压2下」「按压3下」「长按」动作，支持自定义长按切换降噪模式的循环组合。
- **高清音频编解码**：支持查询与配置 LDAC（44.1/48kHz、96kHz、关闭）与 LHDC（48kHz、96kHz、192kHz、关闭）采样率。
- **更多耳机设置**：支持切换 4 种音效模式（纯正、动感、清晰人声、发烧友）、低延迟游戏模式、双设备连接，以及进入蓝牙配对、耳机关机、恢复出厂等快捷控制。
- **Linux 系统托盘与后台常驻**：
  - 支持最小化 / 关闭窗口自动隐藏至系统托盘（原生 StatusNotifierItem，适配 KDE Plasma 等桌面环境）。
  - 左键点击托盘图标快速显示 / 隐藏主窗口；在托盘图标上滚动鼠标滚轮可直接微调环境声等级。
  - 右键托盘菜单即可直接查看电量、切换降噪/环境声模式与等级、切换音效模式、开关游戏模式与双设备连接。
- **单实例运行**：仅允许运行一个应用实例；重复启动时会自动将已在后台或托盘中的窗口拉回前台，并自动退出新进程，避免蓝牙 SPP 通道冲突。
- **实时蓝牙协议报文日志**：设备页内置十六进制收发报文监视器，便于排查连接与协议交互。

## 下载与安装

可直接前往 [Releases](https://github.com/trulyliu/NeoBuds-Connect/releases) 页面下载预编译安装包（每次推送 `v*` 标签由 GitHub Actions 自动构建）：

- **Debian / Ubuntu / Linux Mint（`.deb`）**：`sudo apt install ./NeoBuds-Connect_*_amd64.deb`
- **Fedora / RHEL / openSUSE（`.rpm`）**：`sudo dnf install ./NeoBuds-Connect-*.x86_64.rpm`
- **通用 Linux（`.AppImage`）**：`chmod +x NeoBuds-Connect-*-x86_64.AppImage && ./NeoBuds-Connect-*-x86_64.AppImage`（文件名带版本号并内置 `gh-releases-zsync` 通配符更新信息，支持在 AppImageLauncher 菜单中右键原地增量更新）
- **独立二进制文件**：下载 `NeoBuds-Connect-*-linux-x86_64` 或 `.tar.gz` 压缩包，赋予可执行权限后直接运行。

## 从源码编译运行

### 环境依赖（Linux）

- Rust 工具链（`cargo` / `rustc`）
- BlueZ 蓝牙服务（耳机先在系统蓝牙设置中完成配对并连接）
- 常用中文字体（如 Noto Sans CJK，用于界面中文渲染）

### 构建与运行

```bash
cargo build --release
./target/release/neobuds-evo-pc
```

开发调试模式可直接运行：

```bash
cargo run
```

运行单元测试：

```bash
cargo test
```

### 命令行选项

- `--tab <home|controls|codec|device>`：指定启动时打开的页面。
- `--screenshot <output.png>`：无焦点渲染后保存界面截图并自动退出。

## 协议文档与更新日志

- 耳机的蓝牙 SPP 通信帧格式、XOR 加密校验及各功能指令定义详见 [MECHANICS.md](MECHANICS.md)。
- 版本变更记录详见 [CHANGELOG.md](CHANGELOG.md)。
