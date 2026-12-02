<p align="center"><img src="assets/icon-256.png" width="128" alt="Halo Dock icon"></p>

<h1 align="center">Halo Dock</h1>

<p align="center"><a href="README.md">简体中文</a></p>

A tiny tray app that shows the battery level of a wireless mouse connected through a Razer Mouse Dock Pro or Mouse Dock V2 Pro, in the **macOS menu bar** or the **Windows notification area**. It can also colour the dock's light ring or the mouse lighting by battery level, or give them RGB effects of your choice.

No Razer Synapse, no drivers.

- One executable of about 1.5 MB; about 14 MB of memory (measured on macOS; about 29 MB once the settings window has been opened, as the system web view libraries stay loaded)
- Each reading is 2–3 USB commands; the app sleeps the rest of the time
- **No permissions needed on macOS**: it never reads mouse input, it only sends USB control transfers to the dock

## Supported devices

Docks:

| Dock | USB id | Status |
|---|---|---|
| Mouse Dock Pro | `1532:00A4` | Verified on macOS |
| Mouse Dock V2 Pro | `1532:00F1` | Expected to work (id from openrazer, same protocol assumed), untested |

Mice (the models Razer lists as compatible with these docks; the id is the mouse's wireless id as the dock reports it):

| Mouse | Id | Status |
|---|---|---|
| Naga V3 Pro | `00E8` | Verified |
| Naga V2 Pro | `00A8` | Expected to work |
| Basilisk V3 Pro | `00AB` | Expected to work |
| Basilisk V3 Pro 35K | `00CD` | Expected to work (verified by another project) |
| Basilisk V3 Pro 35K Phantom Green | `00D7` | Expected to work |
| Basilisk V4 Pro | `00E3` | Expected to work (V2 dock only) |
| Cobra Pro | `00B0` | Expected to work |
| Cobra HyperSpeed | `00DB` | Expected to work |

A mouse that is not listed is still read, it is only shown as "Mouse XXXX". Test reports are welcome.

> **Naga V3 Pro showing 100%**: after a full charge this mouse's firmware keeps reporting 100% for a long stretch of use (users report around 20 hours). Synapse shows the same value. Halo Dock shows whatever the mouse reports.

## Features

- The menu bar / tray icon is a "halo" gauge: the lit part of the ring is the battery level, with a bolt while charging. The ring uses the app icon's RGB gradient with the number in the middle, turning red below 20% (on macOS the number is system text, following light and dark menu bars). It can also be hidden altogether; open Halo Dock again to get back to the settings
- A settings window (menu → "Settings…") where every option applies as you click:
  - **Refresh interval**: 1 / 2 / 3 / 5 / 10 / 15 / 20 / 30 minutes, or any custom value from 1 to 1440
  - **Dock lighting**, in one of two modes:
    - **Battery colour**: three built-in schemes (Classic: green → yellow → orange → red; Aurora: cyan → blue → violet → magenta; Ember: warm white → amber → deep red) or your own 2–8 colour stops (level + colour); smooth (OKLab) or stepped transitions, brightness, and a **preview mode** that holds the colour of a chosen level while you pick a scheme
    - **Lighting effect**: static, breathing, two-colour breathing, random breathing, spectrum or off, with colour and brightness
  - **Mouse lighting**: static, breathing, two-colour breathing, random breathing, spectrum, reactive or off, for all zones at once or per zone (Naga V3 Pro: scroll wheel, logo). Optionally **follow the battery level** (in the dock's scheme) and **switch off on low battery** (back on while charging). Driven live by Halo Dock
  - **Launch at login**
- With the dock or mouse lighting switched off in Halo Dock, their lighting is left exactly as it is
- Colours sent to the dock are gamma-corrected for LEDs, so the ring matches what you see on screen
- Lighting is sent to the devices' memory, never written to flash, so frequent updates cause no wear. While Halo Dock controls the lighting, the devices' stored default is "off": the dock and the mouse go dark while the computer sleeps, and light up again within seconds of waking, with no manual refresh; quitting Halo Dock switches them off too
- Retries every minute while the mouse is off or the dock is unplugged
- English and Simplified Chinese UI, following the system language

## Install

Download from [Releases](../../releases):

- **macOS**: unzip and move `HaloDock.app` to Applications. If Gatekeeper blocks the first launch, right-click → Open.
- **Windows**: unzip and run `halodock.exe`. The settings window uses the system's WebView2 runtime (preinstalled on Windows 10/11 in most cases).

**Quit Razer Synapse first**, otherwise both programs will drive the dock (and its lighting).

Settings are stored in `~/Library/Application Support/HaloDock/config.json` (macOS) or `%APPDATA%\HaloDock\config.json` (Windows); there is normally no need to edit them by hand. `halodock.log` in the same folder records sleep and wake events and errors; attach it to bug reports.

## Building

Requires stable [Rust](https://rustup.rs).

```bash
cargo build --release             # current platform
sh scripts/bundle-macos.sh        # universal target/HaloDock.app
./target/release/halodock --once   # print one reading and exit, useful for bug reports
```

## Protocol

The dock speaks 90-byte HID feature reports. The top 3 bits of the transaction id (byte 1) pick the target: `0xE0–0xFF` is the dock itself, `0x00–0x1F` is the paired mouse.

1. `0x00/0xBF` to the dock: pairing slots, with each mouse's id and online flag
2. `0x07/0x80` and `0x07/0x84` to the mouse (transaction id `0x1F`): level (0–255) and charging flag
3. `0x0F/0x02` and `0x0F/0x04` to the dock or the mouse: lighting effect and brightness, optionally saved to flash

See [`src/protocol.rs`](src/protocol.rs). The protocol details come from observing the author's own hardware and from what [openrazer](https://github.com/openrazer/openrazer) documents publicly; no openrazer code is copied. Device ids were cross-checked with openrazer and [razer-battery-report](https://github.com/xzeldon/razer-battery-report).

## Disclaimer

This is an independent open-source project. It is **not affiliated with, endorsed by or sponsored by Razer Inc.** Razer, Naga, Basilisk, Cobra, Mouse Dock Pro and Synapse are trademarks of Razer Inc., named here only to describe compatibility.

The project contains and distributes no Razer software, firmware, icons or other assets. It sends lighting commands to the dock; use at your own risk.

## Former name

Before 0.3 the project was called DockBat. When upgrading, settings and launch at login carry over automatically.

## License

[MIT](LICENSE)
