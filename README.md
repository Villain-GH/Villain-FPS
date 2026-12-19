<a name="top"></a>

<h1 align="center">Villain-FPS</h1>

<h3 align="center">First person, a speedometer, a manual gearbox and a living driving camera for the game.<br>One drop-in file, native on Windows and Linux.</h3>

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

Villain-FPS adds a first-person view on foot and in vehicles, a speedometer with four looks, a Manual 6 gearbox with clutch, the fp-drivecam head and seat dynamics, and a separate field of view for each of the four gameplay cameras. Everything is set in plain `.ini` files that reload live while you play. It runs natively on both systems:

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

### First person
- **First person as View's 4th step.** Press View / `V` (or the Camera Menu `1 / 2 / 3 / 4`) to cycle into first person on foot and in vehicles.
- **Sharp phone calls.** The world stays in focus during first-person phone calls (`phone_focus`).
- **Exposure that keeps up.** First-person driving dims the outside view as speed rises, so the windscreen doesn't wash out (`fp_vehicle_speed_exposure_ev`, default `-1.5`).

### Speedometer
- **Four looks:** `dial` (classic round dial with eased needle, gear ring, `MAN`/`AUTO`, NOS and fuel/charge bars), `forza` (sweeping tach arc and gear badge), `nfs` (segmented neon RPM blocks with a shift light) and `man6` (compact digital box).
- **Your colours.** Seven colour zones (`#RRGGBB`): low, mid, redline, needle, gear, NOS and fuel.
- **Size, opacity and position**, in mph or km/h, with HDR brightness on Windows.
- **Out of the way.** Hidden on foot, in the pause menu and map, during cutscenes and in Photo Studio.

### Manual 6 gearbox
- **Manual or automatic, any time.** Press `B` + `X` together in a vehicle to switch.
- **Shift yourself:** tap `B` / `X` to go up and down, with over-rev protection. Hold `LB` for the clutch.
- **Rebind it.** Every button can be changed, Xbox or PlayStation names.
- **Holds your gear** even when another mod's auto-repair or the game tries to shift for you.

### Driving camera (fp-drivecam)
- **Seat eye offsets per vehicle class:** car, bike, quad, boat and aircraft each sit the eye where it belongs.
- **Head dynamics:** braking, acceleration, cornering, bumps and impacts move the head; gear shifts nod it.
- **Horizon levelling** on bikes, quads, boats and aircraft, with a side peek on wheelies.
- **Speed FOV:** the view widens with speed, acceleration and braking.
- **Calm when it should be:** eases off while you use the phone or look around, and follows the game's own camera blends.

### Gameplay FOV
- **One field of view per camera:** third person on foot, third person in vehicles, first person on foot and first person in vehicles (`60` to `130` horizontal degrees at 16:9, or `default`).
- **Everything scales with it:** aiming, scopes, sprint and the drivecam speed FOV. No F10 menu needed.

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

**Updating:** replace the `.dll` / `.so`. Your `.ini` files are kept, and new settings are added to `fp-drivecam.ini` for you.

## Controls
- **First person:** View / `V`, or the Camera Menu `1 / 2 / 3 / 4`.
- **Manual / automatic:** `B` + `X` together in a vehicle.
- **Shift up / down:** `B` / `X` in manual.
- **Clutch:** hold `LB`.
- **Drivecam on / off:** hold View (controller) or `V` (keyboard) for half a second while in first person in a vehicle. It switches between the game's own first person and drivecam, and the choice is saved (`drivecam_active` in `fp-drivecam.ini`). A short press still cycles the camera as usual.

Buttons are set in `villain_fps.ini` (`manual_up`, `manual_down`, `manual_clutch`).

## Settings
Two files, both edited in any text editor and reloaded live every second:

- **`villain_fps.ini`:** speedometer (`speedometer`, `speedometer_layout`, `speedometer_scale`, `speedometer_opacity`, `speedometer_x` / `speedometer_y`, `dial_color_*`), Manual 6 (`manual_enabled`, `manual_start_on` and the buttons), first person (`first_person`, `phone_focus`, `fp_vehicle_exposure_ev`, `fp_vehicle_speed_exposure_ev`), `drivecam_enabled` and the four FOV rows.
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
- **Something doesn't work:** post your log with the bug report: `villain_fps.log` in `mods\` on Windows, or the mod's log in the PengVIn Launcher on Linux. Lines start with the part they come from, such as `manual6:`, `fp-drivecam:` or `speedometer:`.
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

<details>
<summary><b>Older standalone package (v1.0.1, larp-villain)</b></summary>

The v1.0.1 Windows build was a complete package, not a file to drop into VODKA's or GIMZZY's folder.

1. Download **`Villain-FPS-v1.0.1-windows-x64.zip`** and extract the whole zip to a folder you own, as `C:\Games\Villain-FPS`.
2. Double-click **`install.cmd`**: it asks for the game's folder, downloads DLSS or FSR for your graphics card, asks where the shader cache goes, and puts a shortcut on the desktop. Coming from larp-villain 0.7/0.8: `install.cmd -From D:\larp-villain-v0.8.0` takes your game folder, FOV and camera settings, key bindings, DLSS/FSR files and shader cache.
3. Start with the desktop shortcut or `series-x.cmd`. The first start compiles shaders (15 to 25 minutes, once).
4. Turn mods on or off in **`options.ini`**. FOV per camera: `bin\fov.ini`.

On Linux the same zip runs through Proton with `./run-linux.sh` (needs Proton, `unzip` and a Vulkan driver). Settings there are environment variables, for example `LARP_SPEEDOMETER=kmh LARP_SPEEDOMETER_LAYOUT=man6 ./run-linux.sh`.

</details>

## Credits
- **First person, speedometer, gameplay FOV, exposure, phone focus and packaging:** Villain ([Villain-GH](https://github.com/Villain-GH)), GPL-3.0-or-later.
- **First-person driving camera (`fp-drivecam` v0.5.3, `07d6ad1`):** Stygia ([reqlay/fp-drivecam](https://github.com/reqlay/fp-drivecam)), MIT (`src/drivecam/LICENSE-fp-drivecam`).
- **Manual 6 gearbox (`b81bb19`):** jackonick ([jackonick/Manual-6](https://github.com/jackonick/Manual-6)), GPL-3.0-or-later.

<p align="right"><a href="#top">Back to top</a></p>
