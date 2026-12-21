<a name="top"></a>

<h1 align="center">Villain-FPV</h1>

<h3 align="center">First person, a 5-layout speedometer with a live settings & colour overlay, proper gated manual shifting, and a living driving camera.<br>One drop-in file, native on Windows and Linux.</h3>

<p align="center">
  <a href="https://github.com/Villain-GH/Villain-FPS/releases/latest"><img src="https://img.shields.io/github/v/release/Villain-GH/Villain-FPS?style=for-the-badge&label=stable&color=b91c1c" alt="Latest stable release"></a>
  <a href="https://github.com/Villain-GH/Villain-FPS/releases"><img src="https://img.shields.io/github/downloads/Villain-GH/Villain-FPS/total?style=for-the-badge&label=downloads&color=2f855a" alt="Downloads"></a>
  <a href="https://github.com/Villain-GH/Villain-FPS/stargazers"><img src="https://img.shields.io/github/stars/Villain-GH/Villain-FPS?style=for-the-badge&color=ffd678" alt="Stars"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-8a5cff?style=for-the-badge" alt="License: GPL-3.0-or-later"></a>
  <br>
  <img src="https://img.shields.io/badge/game-1.0.2.1-1f1f2e?style=for-the-badge" alt="Game version 1.0.2.1">
  <img src="https://img.shields.io/badge/runs%20on-Windows%20%7C%20Linux%20(PengVIn)-1f1f2e?style=for-the-badge" alt="Runs on Windows and Linux (PengVIn)">
  <img src="https://img.shields.io/badge/exe%20replacement-not%20needed-1f1f2e?style=for-the-badge" alt="No exe replacement needed">
</p>

<p align="center"><b>
  <a href="#quick-install">Install</a> ·
  <a href="#what-you-can-do">Features</a> ·
  <a href="#see-it-in-action">Screenshots</a> ·
  <a href="#controls">Controls</a> ·
  <a href="#settings">Settings</a> ·
  <a href="#troubleshooting">Troubleshooting</a> ·
  <a href="https://github.com/Villain-GH/Villain-FPS/issues">Report a bug</a> ·
  <a href="https://github.com/Villain-GH/Villain-Wear">Villain Wear</a>
</b></p>

---

**Villain-FPV** (formerly Villain-FPS; keeps the same `villain_fps.dll` / `villain_fps.so` / `villain_fps.ini` drop-in names so existing installs update cleanly) adds a first-person view on foot and in vehicles, a 5-layout speedometer with a live in-game settings & colour selector overlay, proper gated manual shifting (ported from `0xAuro/NativeTransmission`), the `fp-drivecam` head and per-vehicle seat dynamics, first-person exposure compensation, and a separate field of view for each of the four gameplay cameras. Everything can be tuned live in-game (`F6` or `Hold D-Pad Down + RB`) or in plain `.ini` files that reload live while you play. It runs natively on both systems:

- **Windows:** one drop-in plugin, **`villain_fps.dll`**, for VODKA, Tequila, LARP, GIMZZY and Jaxe. It loads from the launcher's `mods\` folder; no `.exe` is replaced.
- **Linux:** a native PengVIn mod, **`villain_fps.so`**, dropped into the PengVIn `mods/` folder.

**Download** the **[latest release](https://github.com/Villain-GH/Villain-FPS/releases/latest)**.

| System | File |
|---|---|
| Windows | `Villain-FPS-v<version>-VODKA-LARP-plugin-windows-x64.zip` (or the bare `villain_fps.dll`) |
| Linux (PengVIn) | `Villain-FPS-v<version>-PengVIn-linux-x64.tar.gz` (or the bare `villain_fps.so`) |

**Author:** Villain ([Villain-GH](https://github.com/Villain-GH))
**License:** GNU General Public License v3.0 or later (`GPL-3.0-or-later`)

## See it in action

![First-person driving with the speedometer dial](docs/first-person.jpg)

| Classic (`dial`, default) | Forza (`forza`) | Need for Speed (`nfs`) | Custom colour zones (`dial_color_*`) |
| :---: | :---: | :---: | :---: |
| <img src="docs/speedometer-dial.png" alt="Classic dial" width="210"> | <img src="docs/speedometer-forza.png" alt="Forza dial" width="210"> | <img src="docs/speedometer-nfs.png" alt="Need for Speed dial" width="210"> | <img src="docs/speedometer-custom.png" alt="Custom colour zones example" width="210"> |

## What you can do

### Live In-Game Settings & Colour Overlay (`F6` / `Hold D-Pad Down + RB`)
- **No text editing required.** Tune every Villain-FPV option live with instant preview and automatic `.ini` saving across 5 tabs:
  - **HUD:** layout, units (`mph`/`kmh`/`off`), scale, opacity, X/Y position, demo preview on foot, Windows HDR paper-white nits, and press-to-bind **Overlay Hotkey** (`menu_key` / `menu_button`).
  - **COLORS:** visual swatch picker (20 vivid presets + expandable fine R/G/B sliders) for all 7 speedometer zones (`low`, `mid`, `redline`, `needle`, `gear`, `nos`, `fuel`).
  - **SHIFTING:** manual/auto toggle, input mode, idle creep & strength, upshift throttle cut, armed auto-clutch, over-rev guard, engine wear & scale, and opt-in engine stall.
  - **CAM / FOV:** first person, phone focus fix, **Distant LOD Fix (High FOV)** (keeps far-off textures & LODs sharp at 90°+), **Vehicle Entry Forward Fix** (stops 1P looking behind you when entering a vehicle), 1P Base Exposure & Speed Exposure Value (EV), DriveCam toggles, and all 4 camera FOVs.
  - **VEHICLE:** one-click **Repair Current Vehicle** + press-to-bind **Repair Hotkey** (`repair_key` / `repair_button`), live **Traffic Density** & **Parked Vehicle Density** (`0.0x`–`3.0x`), per-vehicle saved camera height/forward offsets, and per-class seat offsets (`car`, `bike`, `quad`, `boat`, `aircraft`).
- **Safe with game menus, HDR and Framegen.** Renders through the same HDR-aware compositor as the speedometer (no extra window/ImGui hook), auto-closes whenever Pause, Map, Mod Shop, Cutscene or Photo Studio opens, and only clears dirty pixels.

### Speedometer & Cycle HUD
- **Five looks + Off:** `dial` (classic round dial with eased needle, gear ring, `MAN`/`AUTO`, NOS and fuel/charge bars), `forza` (sweeping tach arc and gear badge), `nfs` (segmented neon RPM blocks with a shift light), `man6` (compact digital box), `gear` (minimal gear-only badge with RPM strip) and `off`.
- **Cycle HUD anytime:** hold `D-Pad Down` + press `B` (or press `0` on keyboard) in a vehicle to cycle `dial -> forza -> nfs -> man6 -> gear -> off`.
- **Out of the way.** Hidden on foot (unless Demo or Overlay is open), in the pause menu and map, in mod shops / Pay 'n' Spray, during cutscenes and in Photo Studio.

### Proper Gated Manual Shifting (NativeTransmission v0.2.1 core)
- **Dedicated pedals & true Reverse (`P` / `R` / `1–N`):** `RT` accelerates in both forward and reverse gears; `LT` brakes in all gears without accidentally shifting into reverse.
- **Park (`P`) mode:** hold shift-down (`~1.2s` while stopped) to enter `P` (rev freely with native handbrake held), plus auto-park on entering a turned-off car or exiting in manual. Shift up for `1st` or down for `R`.
- **Ratio-based idle creep & clutch coast:** smooth creep in 1st, 2nd (weaker) and Reverse when off brakes and clutch; holding clutch off gas/brake releases standstill auto-brake so cars roll freely on slopes.
- **Upshift throttle cut & armed auto-clutch:** crisp rev drops on upshifts (`120 ms`), and `LB` automatically returns to the game for drive-by aiming/shooting when armed.
- **Engine wear & opt-in stalling:** realistic wear from sustained redlining (`>2.5s`), bad downshifts and moving `1st -> R` slams (clamped at 10% health so the engine smokes without exploding), plus opt-in lugging stalls in 2nd+ gear.
- **Gamepad & keyboard simultaneously (`manual_input = auto`):** works with Xbox, PlayStation, Switch Pro and keyboard (`[`, `]`, `-`, `=`, `0`), excludes boats/aircraft automatically, and keeps Villain-FPV's shop-menu & anti-gear-fight safeguards.

### First person & Driving camera (`fp-drivecam`)
- **First person as View's 4th step.** Press View / `V` (or the Camera Menu `1 / 2 / 3 / 4`) to cycle into first person on foot and in vehicles.
- **Sharp phone calls & over-exposure ramp.** Keeps the world sharp during first-person calls (`phone_focus`) and smoothly dims exterior overexposure as vehicle speed rises (`fp_vehicle_exposure_ev` / `fp_vehicle_speed_exposure_ev`).
- **Seat eye offsets per vehicle class & head dynamics:** braking, acceleration, cornering, bumps, impacts, gear-shift head nods, horizon levelling, wheelie side-peek and speed FOV.

### Gameplay FOV
- **One field of view per camera:** third person on foot, third person in vehicles, first person on foot and first person in vehicles (`60` to `130` horizontal degrees at 16:9, or `default`).
- **Everything scales with it:** aiming, scopes, sprint and the drivecam speed FOV.

## Quick install

### Windows (VODKA / Tequila / LARP / GIMZZY / Jaxe)
1. Extract the zip and copy **`villain_fps.dll`** into your launcher's **`mods\`** folder (beside `vodka.exe`, `tequila.exe` or `larp.exe`, or **Mods -> Open folder** in the VODKA launcher). Do **not** replace your launcher's `.exe`.
2. **Turn off your launcher's own first-person setting** (VODKA: **Settings -> Effects & Camera -> First-person view**, or `F7` in game). Left on, it forces first person and you can't switch back through the Camera Menu.
3. Start the game. On the first run `villain_fps.ini`, `fp-drivecam.ini` and `villain_fps.log` appear in `mods\`.

Running VODKA or LARP under Proton on Linux? The same `villain_fps.dll` works there.

### Linux (PengVIn)
1. Close the title.
2. Extract the archive and copy **`villain_fps.so`** into your PengVIn **`mods/`** folder (`<pengvin>/mods/`, or the path set in `title.mods` in `config.toml`).
3. Start the title. PengVIn loads the mod, and `villain_fps.ini` and `fp-drivecam.ini` appear beside it on the first run.

**Updating:** replace the `.dll` / `.so`. Your `.ini` files are kept and existing `B` up / `X` down shift defaults stay intact.

## Controls

| Action | Gamepad (default) | Keyboard (default) |
| --- | --- | --- |
| Open Live Settings Overlay | Hold `D-Pad Down` + `RB` | `F6` (customizable) |
| Repair Current Vehicle | Hold `D-Pad Down` + `repair_button` (off) | `repair_key` (press-to-bind in overlay / INI) |
| Cycle Speedometer HUD | Hold `D-Pad Down` + `B` (in car) | `0` (in car) |
| Toggle Manual / Automatic | `B` + `X` together (in car) | `=` |
| Shift Up / Down (`1st <-> R`) | `B` / `X` | `[` / `]` |
| Park (`P`) (while stopped) | Hold `X` (~1.2s) | Hold `]` (~1.2s) |
| Clutch (hold, manual) | `LB` | `-` |
| Accelerate (fwd & reverse) | `RT` | -- |
| Brake (all gears) | `LT` | -- |
| First Person | `View` / Camera Menu | `V` |
| DriveCam On / Off (1P in car) | Hold `View` (0.5s) | Hold `V` (0.5s) |

All bindings can be customised live in the overlay (click/Enter/A -> press key, `Esc` unbinds to `off`; LMB disallowed) or in `villain_fps.ini` (`manual_up`, `manual_down`, `manual_clutch`, `manual_hands_off`, `manual_hud_cycle`, `manual_key_*`, `menu_key`, `menu_button`, `repair_key`, `repair_button`).

## Settings
Edit everything live in the in-game overlay (`F6` / `Hold D-Pad Down + RB`), or edit the two `.ini` files directly (reloaded live every second):

- **`villain_fps.ini`:** speedometer (`speedometer`, `speedometer_layout`, `speedometer_scale`, `speedometer_opacity`, `speedometer_x` / `speedometer_y`, `dial_color_*`, `hdr_paper_white_nits`), gated shifting (`manual_*`), overlay keys (`menu_key`, `menu_button`), first person & exposure (`first_person`, `phone_focus`, `fp_vehicle_exposure_ev`, `fp_vehicle_speed_exposure_ev`), `drivecam_enabled` and the four FOV rows.
- **`fp-drivecam.ini`:** every drivecam setting, including the per-class eye offsets (`car_eye_up_m`, `car_eye_fwd_m` and the bike, quad, boat and aircraft pairs).

On PengVIn the four FOV rows start at `default`, so PengVIn's own Pause Menu FOV sliders keep working until you set a number.

### Suggested FOV values (horizontal degrees at 16:9)

| Feel | Third person | First person |
| --- | --- | --- |
| Game default | `default` (~79) | `default` (~84) |
| Comfortable | `85` to `95` | `90` to `105` |
| Wide / PC feel | `95` to `105` | `100` to `115` |
| Ultrawide / max | `110` to `130` | `110` to `130` |

## Troubleshooting
- **Stuck in first person, or the Camera Menu won't leave it:** turn off your launcher's own first-person setting (see Quick install), or set `first_person = false` to keep only the launcher's.
- **Windows Defender or SmartScreen blocks the DLL:** a few scanners flag game hooks as suspicious. Add your `mods\` folder to the Windows Security exclusions, and before extracting right-click the zip, choose **Properties** and tick **Unblock**. You can check every file against `SHA256SUMS.txt` on the release.
- **Something doesn't work:** post your log with the bug report: `villain_fps.log` in `mods\` on Windows, or the mod's log in the PengVIn Launcher on Linux. Lines start with the part they come from, such as `transmission:`, `overlay:`, `fp-drivecam:` or `speedometer:`.
- **Linux:** close the title before replacing `villain_fps.so`; copying over it while the game runs can crash it.

## Building from source
```bash
# Linux (PengVIn native .so)
cargo build --release
cp target/release/libvillain_fps.so target/release/villain_fps.so

# Windows (drop-in .dll, cross-compiled on Linux with mingw-w64)
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# output: target/x86_64-pc-windows-gnu/release/villain_fps.dll
```

Every release is built by GitHub Actions from its tag; `SHA256SUMS.txt` on the release lists the checksums.

## Credits
- **First person, speedometer, live settings & colour overlay, gameplay FOV, exposure, phone focus and packaging:** Villain ([Villain-GH](https://github.com/Villain-GH)), GPL-3.0-or-later.
- **Gated manual transmission (`v0.2.1`):** 0xAuro ([0xAuro/NativeTransmission](https://github.com/0xAuro/NativeTransmission)), MonolithBI ([MonolithBI/Eq-Transmission-control](https://github.com/MonolithBI/Eq-Transmission-control)), and jackonick ([jackonick/Manual-6](https://github.com/jackonick/Manual-6), `b81bb19`), GPL-3.0-or-later.
- **First-person driving camera (`fp-drivecam` v0.5.3, `07d6ad1`):** Stygia ([reqlay/fp-drivecam](https://github.com/reqlay/fp-drivecam)), MIT (`src/drivecam/LICENSE-fp-drivecam`).

<p align="right"><a href="#top">Back to top</a></p>
