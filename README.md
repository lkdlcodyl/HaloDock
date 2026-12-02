<p align="center"><img src="assets/icon-256.png" width="128" alt="Halo Dock 图标"></p>

<h1 align="center">Halo Dock</h1>

<p align="center"><a href="README.en.md">English</a></p>

一个很小的托盘程序：在 **macOS 菜单栏** / **Windows 通知区域** 显示通过 Razer Mouse Dock Pro / Mouse Dock V2 Pro 连接的无线鼠标电量；也可以让底座灯环或鼠标灯光按电量变色，或者给它们单独设置 RGB 灯效。

不需要安装 Razer Synapse（雷云），也不需要驱动。

- 单个可执行文件，约 1.5 MB；常驻内存约 14 MB（macOS 实测；打开过一次设置窗口后约 29 MB，因为系统 WebView 库会留在内存里）
- 每次读取只发 2～3 条 USB 命令，其余时间完全休眠
- macOS 上**不需要任何系统权限**（不读取鼠标输入，只和底座做 USB 控制传输）

## 支持的设备

底座：

| 底座 | USB ID | 状态 |
|---|---|---|
| Mouse Dock Pro | `1532:00A4` | 已在 macOS 上验证 |
| Mouse Dock V2 Pro | `1532:00F1` | 理论支持（ID 来自 openrazer，协议应相同），未验证 |

鼠标（Razer 官方列出的、可与上述底座配对的型号；ID 是底座上报的鼠标无线 ID）：

| 鼠标 | ID | 状态 |
|---|---|---|
| Naga V3 Pro | `00E8` | 已验证 |
| Naga V2 Pro | `00A8` | 理论支持 |
| Basilisk V3 Pro | `00AB` | 理论支持 |
| Basilisk V3 Pro 35K | `00CD` | 理论支持（其它项目已验证） |
| Basilisk V3 Pro 35K Phantom Green | `00D7` | 理论支持 |
| Basilisk V4 Pro | `00E3` | 理论支持（仅 V2 底座） |
| Cobra Pro | `00B0` | 理论支持 |
| Cobra HyperSpeed | `00DB` | 理论支持 |

不在表里的鼠标也会读取电量，只是显示为「Mouse XXXX」。欢迎提交验证结果。

> **关于 Naga V3 Pro 显示 100%**：这款鼠标的固件在充满后的较长一段使用时间内（社区反馈约 20 小时）都会上报 100%，雷云里看到的也是同一个值。Halo Dock 显示的是鼠标固件自己上报的原始电量。

## 功能

- 菜单栏 / 托盘图标是一个「光环」电量刻度：亮起的长度就是电量，充电时显示闪电。光环用和应用图标一致的 RGB 渐变，数字显示在光环中间，电量低于 20% 时变红（macOS 上数字由系统字体绘制，自动适配深浅色菜单栏）。也可以完全不在状态栏显示：关闭后再次打开 Halo Dock 即可回到设置
- 设置窗口（菜单 →「设置…」），所有选项点选即生效：
  - **刷新间隔**：1 / 2 / 3 / 5 / 10 / 15 / 20 / 30 分钟，或自定义 1～1440 分钟
  - **底座灯光**，两种模式：
    - **电量颜色**：三个内置配色——经典（绿→黄→橙→红）、极光（青→蓝→紫→品红）、余烬（暖白→琥珀→深红），也可以自定义 2～8 个色点（电量 + 颜色）；支持平滑渐变（OKLab 插值）或分段、亮度调节，以及**预览模式**（底座固定显示所选电量的颜色，方便挑配色）
    - **灯光效果**：常亮、呼吸、双色呼吸、随机呼吸、彩虹循环、关闭，可选颜色和亮度
  - **鼠标灯光**：常亮、呼吸、双色呼吸、随机呼吸、彩虹循环、按键反应、关闭；可以全部灯区统一设置，或按灯区分别设置（Naga V3 Pro：滚轮、Logo）。可选**跟随电量变色**（用底座的配色方案），以及**低电量自动关灯**（充电时恢复）。由 Halo Dock 实时控制
  - **开机自启**
- 底座和鼠标的灯光开关关闭时，Halo Dock 完全不改动它们现有的灯光
- 发给底座的颜色做了 LED 伽马校正，灯环上的颜色和屏幕上看到的更一致
- 灯光只写入设备内存、不写闪存，频繁更新也不会损耗设备。Halo Dock 控制灯光时，设备闪存里的默认灯效是「关闭」：电脑睡眠时底座和鼠标的灯会熄灭，唤醒后底座一连上就自动恢复（会在几秒内重试，无需手动刷新）；退出 Halo Dock 时也会关灯
- 鼠标关机、底座拔掉时自动每分钟重试，恢复后立即显示
- 界面语言跟随系统（简体中文 / English）

## 安装

从 [Releases](../../releases) 下载：

- **macOS**：解压后把 `HaloDock.app` 拖进「应用程序」。首次打开如被拦截，右键 →「打开」。
- **Windows**：解压后直接运行 `halodock.exe`。设置窗口使用系统自带的 WebView2（Windows 10/11 一般已预装）。

**请先退出 Razer Synapse**，否则两个程序会同时控制底座（尤其是灯光）。

设置保存在 `~/Library/Application Support/HaloDock/config.json`（macOS）或 `%APPDATA%\HaloDock\config.json`（Windows），一般不需要手动编辑。同一目录下的 `halodock.log` 记录睡眠/唤醒和出错信息，反馈问题时可以附上。

## 从源码构建

需要 [Rust](https://rustup.rs) stable。

```bash
cargo build --release             # 当前平台
sh scripts/bundle-macos.sh        # 生成通用版 target/HaloDock.app
./target/release/halodock --once   # 只读一次并打印，便于排查问题
```

## 协议说明

底座使用 90 字节的 HID Feature Report。事务号（第 1 字节）的高 3 位决定目标：`0xE0–0xFF` 是底座本身，`0x00–0x1F` 是配对的鼠标。程序流程：

1. `0x00/0xBF`（发给底座）：读取配对槽位，得到鼠标 ID 和是否在线
2. `0x07/0x80`、`0x07/0x84`（发给鼠标，事务号 `0x1F`）：电量（0–255）和充电状态
3. `0x0F/0x02` / `0x0F/0x04`（发给底座或鼠标）：灯效与亮度，可选是否写入闪存

详见 [`src/protocol.rs`](src/protocol.rs)。协议信息来自对自有设备的观测以及 [openrazer](https://github.com/openrazer/openrazer) 公开的资料；本项目没有复制其代码。设备 ID 参考了 openrazer 与 [razer-battery-report](https://github.com/xzeldon/razer-battery-report)。

## 免责声明

本项目是独立的开源项目，与 Razer Inc. **没有任何关联**，也未获得其认可或授权。Razer、Naga、Basilisk、Cobra、Mouse Dock Pro、Synapse 是 Razer Inc. 的商标，本文仅为说明兼容性而提及。

本软件不包含、也不分发任何 Razer 的软件、固件、图标或其它素材。它会向底座发送灯光设置命令，使用风险自负。

## 更名说明

0.3 之前本项目叫 DockBat。从旧版本升级时，设置和「开机自启」会自动迁移，无需重新设置。

## 许可证

[MIT](LICENSE)
