<a name="top"></a>

<h1 align="center">Villain-FPV</h1>

<h3 align="center">First person, a 5-layout speedometer with a live settings & colour overlay, proper gated manual shifting, and a living driving camera.<br>One drop-in file, native on Windows and Linux.</h3>

<p align="center">
  <a href="https://github.com/Villain-GH/Villain-FPV/releases/latest"><img src="https://img.shields.io/github/v/release/Villain-GH/Villain-FPV?style=for-the-badge&label=stable&color=b91c1c" alt="Latest stable release"></a>
  <a href="https://github.com/Villain-GH/Villain-FPV/releases"><img src="https://raw.githubusercontent.com/Villain-GH/Villain-FPV/badges/downloads.svg" alt="Downloads"></a>
  <a href="https://github.com/Villain-GH/Villain-FPV/stargazers"><img src="https://img.shields.io/github/stars/Villain-GH/Villain-FPV?style=for-the-badge&color=ffd678" alt="Stars"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-8a5cff?style=for-the-badge" alt="License: GPL-3.0-or-later"></a>
  <a href="https://ko-fi.com/villaininthisgame"><img src="https://img.shields.io/badge/support%20me-1f1f2e?style=for-the-badge&logo=kofi&logoColor=ff5e5b" alt="Support me on Ko-fi"></a>
  <br>
  <img src="https://img.shields.io/badge/game-1.0.2.1-1f1f2e?style=for-the-badge" alt="Game version 1.0.2.1">
  <img src="https://img.shields.io/badge/runs%20on-Windows%20%7C%20Linux-1f1f2e?style=for-the-badge" alt="Runs on Windows and Linux">
</p>

<p align="center"><b>
  <a href="#quick-install">Install</a> ·
  <a href="#what-you-can-do">Features</a> ·
  <a href="#see-it-in-action">Screenshots</a> ·
  <a href="#controls">Controls</a> ·
  <a href="#settings">Settings</a> ·
  <a href="#troubleshooting">Troubleshooting</a> ·
  <a href="https://github.com/Villain-GH/Villain-FPV/issues">Report a bug</a> ·
  <a href="https://github.com/Villain-GH/Villain-Wear">Villain Wear</a>
</b></p>

<p align="center">
  <img src="docs/speedometers.gif" alt="Villain-FPV speedometer layouts: Classic (dial), Forza (forza), Need for Speed (nfs), Manual 6 (man6), Gear Badge (gear), and Custom Colors, with the rolling odometer" width="440">
</p>

---

**Villain-FPV** adds a first-person view on foot and in vehicles, a 5-layout speedometer with a live in-game settings & colour selector overlay, proper gated manual shifting (ported from `0xAuro/NativeTransmission`), the `fp-drivecam` head and per-vehicle seat dynamics, first-person exposure compensation, and a separate field of view for each of the four gameplay cameras. Everything can be tuned live in-game (`F6` or `Hold D-Pad Down + RB`) or in plain `.ini` files that reload live while you play. It runs natively on both systems:

- **Windows:** one drop-in plugin, **`villain_fpv.dll`**, loaded from your `mods\` folder; no `.exe` is replaced.
- **Linux:** one native drop-in mod, **`villain_fpv.so`**, loaded from your `mods/` folder.

**Download** the **[latest release](https://github.com/Villain-GH/Villain-FPV/releases/latest)**.

| System | File |
|---|---|
| Windows | `Villain-FPV-v<version>-windows-x64.zip` (or the bare `villain_fpv.dll`) |
| Linux | `Villain-FPV-v<version>-linux-x64.tar.gz` (or the bare `villain_fpv.so`) |

**Author:** Villain ([Villain-GH](https://github.com/Villain-GH))
**License:** GNU General Public License v3.0 or later (`GPL-3.0-or-later`)

## See it in action

<p align="center">
  <img src="docs/mirrors-aim-mode.gif" alt="Live power-mirror aiming with Left Stick / WASD while looking around with Right Stick / Mouse" width="49%">
  <img src="docs/sunvisor.gif" alt="Smooth flip-down driver and passenger sunvisors" width="49%">
</p>

<p align="center">
  <img src="docs/fov-slider.gif" alt="Live in-game F6 overlay sweeping 1P Vehicle FOV from 60 to 130 degrees" width="100%">
</p>

## What you can do

### Live In-Game Settings & Colour Overlay (`F6` / `Hold D-Pad Down + RB`)
- **No text editing required.** Tune every Villain-FPV option live with instant preview and automatic `.ini` saving across 7 tabs:
  - **HUD:** layout, units (`mph`/`kmh`/`off`), scale, opacity, X/Y position, demo preview on foot, **Odometer** on/off, **Odometer Counts** (all vehicles or per vehicle), **Realistic Mileage**, and Windows HDR paper-white nits.
  - **COLORS:** visual swatch picker (20 vivid presets + expandable fine R/G/B sliders) for all 7 speedometer zones (`low`, `mid`, `redline`, `needle`, `gear`, `nos`, `fuel`).
  - **SHIFTING:** manual/auto toggle, input mode, idle creep & strength, upshift throttle cut, armed auto-clutch, over-rev guard, engine wear & scale, opt-in engine stall, and hold-brake-to-reverse.
  - **CAM / FOV:** first person, phone focus fix, **Distant LOD Fix (High FOV)** (keeps far-off textures & LODs sharp at 90°+), **Vehicle Entry Forward Fix** (stops 1P looking behind you when entering a vehicle), 1P Base Exposure & Speed Exposure Value (EV), DriveCam toggles, **Camera Motion** (overall strength of all drivecam movement), **Look Over Crests & Dips**, and all 4 camera FOVs.
  - **VEHICLE:** one-click **Repair Current Vehicle** (also fills the tank or battery) and **Fill Fuel** (**Charge Battery** in an electric vehicle), **Hazard Lights** and **All Windows** down/up, live **Traffic Density** & **Parked Vehicle Density** (`0.0x`–`3.0x`), **Adjust This Vehicle's Camera** (live, saved for each vehicle model), a **Camera Position From** switch between the vehicle's own position and its class one, and per-class seat offsets (`car`, `bike`, `quad`, `boat`, `aircraft`).
  - **MIRRORS:** live power-mirror aiming for Left, Right, and Rearview mirrors (saved per vehicle) plus animated Driver & Passenger flip-down sunvisors.
  - **CONTROLS:** every key and gamepad button in one list, press-to-bind: shifting, clutch, manual/auto, speedometer, overlay, repair, fill fuel, sunvisor, hazards and windows, plus a reset.

### Live First-Person Camera Position (Per Vehicle)
- **Move your seat while you look:** pick **Adjust This Vehicle's Camera** in the `VEHICLE` tab. The menu collapses to a small bar, then **Left Stick** or **WASD / Arrows** moves the camera left/right and up/down, and `LT`/`RT` or `Q`/`E` moves it back/forward. **Right Stick** and **Mouse Look** stay free.
- **Saved per vehicle model** in `villain_fpv.ini`, up to 25 cm each way. `X`/`Backspace` returns to the default for that vehicle type. Works with DriveCam motion on or off.

### Adjustable Vehicle Mirrors & Flip-Down Sunvisors
- **Live Power-Mirror Aiming:** Pick **Adjust Left / Right / Rearview Mirror** in the `MIRRORS` tab to collapse the menu into a compact bottom HUD bar and aim the mirror smoothly with **Left Stick** or **WASD / Arrows**, while **Right Stick** and **Mouse Look** stay completely free so you can look straight at the mirror as you adjust it. Switch mirrors on the fly with `LB`/`RB` or `Q`/`E`, reset with `X`/`Backspace`, and save with `Enter`/`A`/`B`.
- **Per-Vehicle Memory:** Every vehicle model remembers its own Left, Right, and Rearview mirror angles and re-applies them automatically whenever you get back in.
- **Driver & Passenger Sunvisors:** Smoothly flip down the driver (`sunvisor_l`) or passenger (`sunvisor_r`) sunvisor from the `MIRRORS` tab or with your own sunvisor hotkey (**CONTROLS** tab, off by default) — the hotkey automatically detects whether you are in the driver or front passenger seat and flips your own visor.
- > **Important — Full-Resolution Reflections Required:** Rotating a mirror steers its real-time ray-traced reflection directly, **but proper, crisp mirror reflections need full-resolution reflections**. On stock/half-resolution reflection setups, mirror reflections will still angle with the mirror but will remain low-resolution/blurry.
- **Safe with game menus, HDR and Framegen.** Renders through the same HDR-aware compositor as the speedometer (no extra window/ImGui hook), auto-closes whenever Pause, Map, Mod Shop, Cutscene or Photo Studio opens, and only clears dirty pixels.

### Speedometer & Cycle HUD
- **Five looks + Off:** `dial` (classic round dial with eased needle, gear ring, `MAN`/`AUTO`, NOS and fuel/charge bars), `forza` (sweeping tach arc and gear badge), `nfs` (segmented neon RPM blocks with a shift light), `man6` (compact digital box), `gear` (minimal gear-only badge with RPM strip) and `off`.
- **Rolling odometer:** one running total across every vehicle, or each vehicle's own distance (**Odometer Counts**, `speedometer_odometer_per_vehicle`), in miles or km to match your speed units. The number wheels roll like a real one as you drive. It shows on the `dial`, `forza`, `nfs` and `man6` layouts and keeps counting while hidden. Turn it off in the **HUD** tab or with `speedometer_odometer = false`.
- **Realistic mileage (optional):** with per-vehicle counting, every vehicle starts with a random mileage. Newer and nicer vehicles tend to have few miles, older and rougher ones many. Turn it on with **Realistic Mileage** or `speedometer_odometer_realism = true`. Vehicles are told apart by model and plate, so ones without a plate share a distance per model.

  <img src="docs/odometer.gif" alt="Close-up of the odometer wheels rolling from 9999.9 to 10000.0 miles" width="420">

- **Cycle HUD anytime:** hold `D-Pad Down` + press `B` (or press `0` on keyboard) in a vehicle to cycle `dial -> forza -> nfs -> man6 -> gear -> off`.
- **Out of the way.** Hidden on foot (unless Demo or Overlay is open), in the pause menu and map, in mod shops / Pay 'n' Spray, during cutscenes and in Photo Studio.

### Proper Gated Manual Shifting (NativeTransmission v0.2.1 core)
- **Dedicated pedals & true Reverse (`P` / `R` / `1–N`):** `RT` accelerates in both forward and reverse gears; `LT` brakes in all gears without accidentally shifting into reverse.
- **Hold brake to reverse (off by default, `manual_brake_reverses`):** keep holding `LT` once stopped and the car selects `R` and backs up on `LT`, as in automatic. `RT` then brakes, and puts it back in `1st` once stopped.
- **Park (`P`) Mode — Free-Revving & Parking Brake:** In Manual mode, hold Shift Down (`X` / `]`, ~1.2s) while stopped to put the car in **Park (`P`)** (and entering a turned-off car starts in `P` automatically). Park disconnects the drivetrain and locks the handbrake so the car stays planted on hills and lets you **rev the engine freely in place without moving**. Tap **Shift Up** (`B` / `[`) to drop into `1st`, or **Shift Down** (`X` / `]`) for Reverse (`R`).
- **Ratio-based idle creep & clutch coast:** smooth creep in 1st, 2nd (weaker) and Reverse when off brakes and clutch; holding clutch off gas/brake releases standstill auto-brake so cars roll freely on slopes.
- **Upshift throttle cut & armed auto-clutch:** crisp rev drops on upshifts (`120 ms`), and `LB` automatically returns to the game for drive-by aiming/shooting when armed.
- **Engine wear & opt-in stalling:** realistic wear from sustained redlining (`>2.5s`), bad downshifts and moving `1st -> R` slams (clamped at 10% health so the engine smokes without exploding), plus opt-in lugging stalls in 2nd+ gear.
- **Gamepad & keyboard simultaneously (`manual_input = auto`):** works with Xbox, PlayStation, Switch Pro and keyboard (`[`, `]`, `-`, `=`, `0`), excludes boats/aircraft automatically, keeps Villain-FPV's shop-menu & anti-gear-fight safeguards, and gives the shift and clutch buttons back to the game while the phone is out (from NativeTransmission v0.4.1).

### First person & Driving camera (`fp-drivecam`)
- **First person as View's 4th step.** Press View / `V` (or the Camera Menu `1 / 2 / 3 / 4`) to cycle into first person on foot and in vehicles.
- **First Person Driving Only (off by default, `first_person_driving_only`):** the camera glides into first person while you climb into a vehicle and back to third person while you climb out. View still works, so you can leave first person in a vehicle that is hard to see out of; it stays that way until you next get in.
- **Sharp phone calls & over-exposure ramp.** Keeps the world sharp during first-person calls (`phone_focus`) and smoothly dims exterior overexposure as vehicle speed rises (`fp_vehicle_exposure_ev` / `fp_vehicle_speed_exposure_ev`).
- **Seat eye offsets per vehicle class & head dynamics:** braking, acceleration, cornering, bumps, impacts, gear-shift head nods, horizon levelling, wheelie side-peek and speed FOV.

### Gameplay FOV
- **One field of view per camera:** third person on foot, third person in vehicles, first person on foot and first person in vehicles (`60` to `130` horizontal degrees at 16:9, or `default`).
- **Everything scales with it:** aiming, scopes, sprint and the drivecam speed FOV.
- **Phone:** while the phone is out in first person, a wide FOV eases down to the game's own so you can read the screen, then eases back.
- **Getting in and out:** first person eases between your on-foot and vehicle FOV.

## Quick install

### Windows
1. Extract the zip and copy **`villain_fpv.dll`** into your **`mods\`** folder. Do **not** replace any `.exe`.
2. **Turn off any other first-person setting or mod**, including one built into your launcher. Left on, it forces first person and you can't switch back through the Camera Menu.
3. Start the game. On the first run `villain_fpv.ini` and `villain_fpv.log` appear in `mods\`.

Running the Windows version under Proton on Linux? The same `villain_fpv.dll` works there.

### Linux
1. Close the title.
2. Extract the archive and copy **`villain_fpv.so`** into your **`mods/`** folder.
3. Start the title. `villain_fpv.ini` appears beside the mod on the first run.

**Updating:** drop the new `villain_fpv.dll` / `villain_fpv.so` into `mods/` — Villain-FPV automatically cleans up any leftover `villain_fps.dll` / `villain_fps.so`, migrates `villain_fps.ini` to `villain_fpv.ini`, and keeps your `B` up / `X` down shift defaults intact.

**Coming from v1.4.7 or older?** On the first launch the mod moves `fp-drivecam.ini` and `mirrors.ini` into `villain_fpv.ini`, then shortens that file to the settings you changed. Your old files stay beside it with `.old` at the end. To go back to an older version, delete the new `villain_fpv.ini` and remove `.old` from the old names.

## Controls

<p align="center">
  <img src="docs/controls.png" alt="Villain-FPV Controls Reference" width="100%">
</p>

| Action | Gamepad (default) | Keyboard (default) |
| --- | --- | --- |
| Open Live Settings Overlay | Hold `D-Pad Down` + `RB` | `F6` (customizable) |
| Repair Current Vehicle | Hold `D-Pad Down` + `repair_button` (off) | `repair_key` (press-to-bind in overlay / INI) |
| Fill Fuel / Charge Battery | Hold `D-Pad Down` + `fuel_button` (off) | `fuel_key` (press-to-bind in overlay / INI) |
| Flip Sunvisor (Your Seat) | Hold `D-Pad Down` + `visor_button` (off) | `visor_key` (press-to-bind in overlay / INI) |
| Hazard Lights On / Off | Hold `D-Pad Down` + `hazards_button` (off) | `hazards_key` (press-to-bind in overlay / INI) |
| Roll All Windows Down / Up | Hold `D-Pad Down` + `windows_button` (off) | `windows_key` (press-to-bind in overlay / INI) |
| Aim Selected Mirror (`MIRRORS` tab) | `Left Stick` aim · `Right Stick` look · `Y` Left<->Right · `LB`/`RB` cycle · `X` reset · `A`/`B` done | `WASD`/Arrows aim · Mouse look · `R` Left<->Right · `Q`/`E` cycle · `Backspace` reset · `Enter`/`Esc` done |
| Adjust Camera Position (`VEHICLE` tab) | `Left Stick` left/right/up/down · `LT`/`RT` back/forward · `Right Stick` look · D-Pad fine step · `X` reset · `A`/`B` done | `WASD`/Arrows left/right/up/down · `Q`/`E` back/forward · Mouse look · `Backspace` reset · `Enter`/`Esc` done |
| Cycle Speedometer HUD | Hold `D-Pad Down` + `B` (in car) | `0` (in car) |
| Toggle Manual / Automatic | `B` + `X` together (in car) | `=` |
| Shift Up / Down (`1st <-> R`) | `B` / `X` | `[` / `]` |
| Park (`P`) — handbrake + free rev (while stopped) | Hold `X` (~1.2s) · `B` for `1st` / `X` for `R` | Hold `]` (~1.2s) · `[` for `1st` / `]` for `R` |
| Clutch (hold, manual) | `LB` | `-` |
| Accelerate (fwd & reverse) | `RT` | -- |
| Brake (all gears) | `LT` | -- |
| First Person | `View` / Camera Menu | `V` |
| DriveCam On / Off (1P in car) | Hold `View` (0.5s) | Hold `V` (0.5s) |

The shifting, clutch, speedometer, overlay, repair, fuel, sunvisor, hazard and window bindings can be changed live in the overlay's **CONTROLS** tab or in `villain_fpv.ini` (`manual_up`, `manual_down`, `manual_clutch`, `manual_hands_off`, `manual_hud_cycle`, `manual_key_*`, `menu_key`, `menu_button`, `repair_key`, `repair_button`, `fuel_key`, `fuel_button`, `visor_key`, `visor_button`, `hazards_key`, `hazards_button`, `windows_key`, `windows_button`).

### Changing Hotkeys
- **In-game:** Open the overlay (`F6` or `Hold D-Pad Down + RB`) -> **CONTROLS** tab -> select a row (keyboard rows end in `(KB)`, gamepad rows in `(Pad)`) -> click or press `Enter` / `A` -> press your new key or button. `Esc` sets it to `off`; `View` / `Back` / `Select` cancels. If something else already used that key, the two swap.
- **In `villain_fpv.ini`:** Edit `menu_key = F7` (or `F8`, `HOME`, `INSERT`, `off`, etc.), `menu_button`, `repair_key` / `repair_button`, `fuel_key` / `fuel_button`, `visor_key` / `visor_button`, or `manual_*` / `manual_key_*` — changes reload live within about two seconds of saving.

## Settings
Edit everything live in the in-game overlay (`F6` / `Hold D-Pad Down + RB`), or edit `villain_fpv.ini` directly (reloaded live within about two seconds of saving, except `[mirrors]`, which loads at launch). All your settings are in that one file. It lists only what you changed; [`all-settings.ini`](all-settings.ini) shows every setting with its default, so to change one that is not in your file, add its line:

- **Main settings:** speedometer (`speedometer`, `speedometer_layout`, `speedometer_scale`, `speedometer_opacity`, `speedometer_x` / `speedometer_y`, `speedometer_odometer`, `speedometer_odometer_per_vehicle`, `speedometer_odometer_realism`, `dial_color_*`, `hdr_paper_white_nits`), gated shifting (`manual_*`), overlay and vehicle keys (`menu_key`, `menu_button`, `repair_key`, `repair_button`, `fuel_key`, `fuel_button`, `visor_key`, `visor_button`, `hazards_key`, `hazards_button`, `windows_key`, `windows_button`), first person & exposure (`first_person`, `first_person_driving_only`, `phone_focus`, `fp_vehicle_exposure_ev`, `fp_vehicle_speed_exposure_ev`), `drivecam_enabled` and the four FOV rows.
- **`[camera]`:** every drivecam setting, including `motion_scale`, `vertical_look_enabled`, `vertical_look_scale` and the per-class eye offsets (`car_eye_up_m`, `car_eye_fwd_m` and the bike, quad, boat and aircraft pairs), plus the camera position you saved for each vehicle. Camera positions apply with DriveCam motion on or off.
- **`[mirrors]`:** Left, Right and Rearview mirror angles and sunvisor flip angle for each vehicle (added when you first adjust a vehicle's mirrors). Mirrors that fold when the vehicle is locked swing open to your angles in half a second when you get in.

**Moving to another PC or mod folder:** copy `villain_fpv.ini` beside the mod before the first launch there.

**Your mileage** is in its own file, `odometer.ini`, because it is saved every few seconds while you drive. Edit or copy it only with the game closed.

**On Linux**, the mod's own folder in the hidden data folder inside `mods/` holds `odometer.ini` and a backup of `villain_fpv.ini`. If an update replaces the mod's folder, your mileage is still there and your settings are restored at the next launch. To reset to defaults, delete both copies of `villain_fpv.ini` with the game closed. On Windows both files stay beside the DLL.

On Linux the four FOV rows start at `default`, so any FOV sliders in the Pause Menu keep working until you set a number.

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
- **Something doesn't work:** post your log with the bug report: `villain_fpv.log` in `mods\` on Windows, or the mod's log on Linux. Lines start with the part they come from, such as `transmission:`, `overlay:`, `fp-drivecam:` or `speedometer:`.
- **Linux:** close the title before replacing `villain_fpv.so`; copying over it while the game runs can crash it.

## Building from source
```bash
# Linux (native .so)
cargo build --release
cp target/release/libvillain_fpv.so target/release/villain_fpv.so

# Windows (drop-in .dll, cross-compiled on Linux with mingw-w64)
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# output: target/x86_64-pc-windows-gnu/release/villain_fpv.dll
```

Every release is built by GitHub Actions from its tag; `SHA256SUMS.txt` on the release lists the checksums.

## Credits
- **First person, speedometer, live settings & colour overlay, gameplay FOV, exposure, phone focus and packaging:** Villain ([Villain-GH](https://github.com/Villain-GH)), GPL-3.0-or-later.
- **Gated manual transmission (`v0.2.1`):** 0xAuro ([0xAuro/NativeTransmission](https://github.com/0xAuro/NativeTransmission)), MonolithBI ([MonolithBI/Eq-Transmission-control](https://github.com/MonolithBI/Eq-Transmission-control)), and jackonick ([jackonick/Manual-6](https://github.com/jackonick/Manual-6), `b81bb19`), GPL-3.0-or-later.
- **First-person driving camera (`fp-drivecam` v0.5.3, `07d6ad1`):** Stygia ([reqlay/fp-drivecam](https://github.com/reqlay/fp-drivecam)), MIT (`src/drivecam/LICENSE-fp-drivecam`).

<p align="right"><a href="#top">Back to top</a></p>
