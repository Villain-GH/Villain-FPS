# Villain-FPS

![First-person driving with the speedometer dial](docs/first-person.jpg)

<p align="center"><img src="docs/speedometer-dial.png" alt="The speedometer dial: gear, MAN/AUTO, MPH, NOS and fuel bars" width="320"></p>

First-person, speedometer, driving camera dynamics, Manual 6 gearbox, and 4-camera gameplay FOV for GTA VI (build 1.0.2.1), supporting **both PengVIn (Linux Vulkan)** and **VODKA / LARP / GIMZZY (`larp-villain`, Windows & Proton DX12)**.

## What is included

- **First Person (View's 4th step)** — built into both PengVIn (`title.first_person = true`) and `larp-villain` (`LARP_FIRST_PERSON=1`).
- **Speedometer** — round dial (RPM/speed arc, redline, ticks, eased needle, center gear ring, `MAN`/`AUTO`, MPH or KM/H, curved NOS & Fuel/Charge bars) or compact `man6` box layout.
- **Manual 6 Gearbox with Clutch** (by jackonick, up to `b81bb19`) — press `B + X` together in a vehicle to toggle manual/auto, tap `B` / `X` to shift up/down with over-rev protection, hold `LB` for clutch.
- **First-Person Driving Camera (`fp-drivecam` v0.5.2 by Stygia, `622aef9`)** — braking/accel/cornering/bump/impact head dynamics, bike/quad/boat/aircraft horizon leveling, wheelie side-peek, gear-shift head response, and dynamic speed/accel/braking FOV (`fp-drivecam.ini`, live-reloaded).
- **Per-Camera Gameplay FOV (4 cameras, no F10 menu needed)** — independent horizontal FOV at 16:9 (`60`–`130` or `default`) for:
  - `third_person_foot`
  - `third_person_vehicle`
  - `first_person_foot`
  - `first_person_vehicle`
  Aiming, scopes, sprint, and `fp-drivecam` dynamic speed FOV all scale proportionally.

---

## Install — PengVIn (drop-in native `.so` mod)

Simple drop-in install:

1. Copy **`villain_fps.so`** into your PengVIn `mods/` folder (either `<pengvin>/mods/` or the folder set in PengVIn `title.mods`).
2. Launch the game. PengVIn loads `villain_fps.so` automatically and creates **`villain_fps.ini`** and **`fp-drivecam.ini`** beside it on first run.
3. Edit `villain_fps.ini` in any text editor and save — changes apply **live in-game every second** (no restart, no F10 menu).

> **Note on PengVIn's built-in Pause Menu FOV:** All 4 FOV rows in `villain_fps.ini` default to `default` (untouched), so PengVIn's built-in Pause Menu FOV sliders work normally out of the box. Setting a number (`60`–`130`) in `villain_fps.ini` overrides that camera live.

### Building `villain_fps.so` from source

```bash
cargo build --release
cp target/release/libvillain_fps.so target/release/villain_fps.so
```

---

## Install — Windows Plugin (drop-in `villain_fps.dll` for VODKA / LARP / GIMZZY — no `.exe` replacement)

1. Download **`Villain-FPS-v1.1.0-VODKA-LARP-plugin-windows-x64.zip`**.
2. Copy **`villain_fps.dll`** directly into your existing VODKA / LARP / GIMZZY **`mods\`** folder (beside `vodka.exe` or `larp.exe`). Do **not** replace any `.exe`.
3. Launch the game normally. `villain_fps.dll` creates **`villain_fps.ini`** and **`fp-drivecam.ini`** beside it in `mods\` on first run (live-reloaded every second; log in `mods\villain_fps.log`).
4. Includes First Person (`first_person = true`, automatically skipped if your launcher already enables `LARP_FIRST_PERSON=1`), Speedometer (DX12 overlay), Manual 6 gearbox + clutch (`XInputGetState`), `fp-drivecam` v0.5.2, and 4-camera Gameplay FOV.

### Building `villain_fps.dll` from source (cross-compiling on Linux)

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# output: target/x86_64-pc-windows-gnu/release/villain_fps.dll
```

---

## Install — Windows Standalone Package (`larp-villain`)

The Windows build is a complete package, not a file to drop into VODKA's or GIMZZY's folder (VODKA's launcher starts `vodka.exe`, and its shader set differs from this build's).

1. Download **`Villain-FPS-v<version>-windows-x64.zip`** and extract the whole zip (right-click > Extract All) to a folder you own, as `C:\Games\Villain-FPS`.
2. Double-click **`install.cmd`**: it asks for the game's folder (drag it into the window), downloads DLSS or FSR for your graphics card, asks where the shader cache goes, and puts a shortcut on the desktop. Coming from larp-villain 0.7/0.8: `install.cmd -From D:\larp-villain-v0.8.0` takes your game folder, FOV and camera settings, key bindings, DLSS/FSR files and shader cache. Saves are shared already (`%APPDATA%\GimzzyLarp\data`).
3. Start with the desktop shortcut or `series-x.cmd`. The first start compiles shaders (15 to 25 minutes, once).
4. Turn mods on or off, and pick mph/km/h or the speedometer look, in **`options.ini`**. FOV per camera: `bin\fov.ini`, live while playing (created at the first start).

## Install — Linux (LARP / VODKA build under Proton)
The same Windows zip runs on Linux through Proton. `run-linux.sh` sets everything up on the first run.

Needs: Proton (GE-Proton or Steam's Proton, found automatically in `~/.steam` / `~/.local/share/Steam`; or set `PROTON_DIR` to its `files` folder), `unzip`, and a Vulkan driver (Mesa RADV on AMD, or the NVIDIA proprietary driver).

1. Extract the zip and run the script from that folder:
   ```
   unzip Villain-FPS-v<version>-windows-x64.zip
   cd Villain-FPS-v<version>-windows-x64
   chmod +x run-linux.sh get-d3dcompiler.sh
   ./run-linux.sh
   ```
2. On the first run it asks for the game folder (the one with `game_scarlett_master.exe`) and offers to download `d3dcompiler_47.dll` (needed for ray-traced lighting). It saves your answers in `~/.local/share/larp-villain/config`, creates a Wine prefix there, and copies Proton's DXVK `dxgi.dll` plus the bundled patched vkd3d-proton (`linux/vkd3d-proton/`, needed on AMD RADV) next to `larp.exe`.
3. After that, start the game with `./run-linux.sh`. The first start compiles shaders, which takes 15 to 25 minutes, once.

Settings on Linux: `options.ini` is not read. Use environment variables instead, for example `LARP_SPEEDOMETER=kmh LARP_SPEEDOMETER_LAYOUT=man6 ./run-linux.sh`. Turn a mod off with `LARP_FIRST_PERSON=0`, `LARP_SPEEDOMETER=off`, `LARP_MANUAL=0`, `LARP_FP_DRIVECAM=0` or `LARP_FOV=0`. `bin/fov.ini` and `bin/fp-drivecam.ini` reload live, as on Windows.

Run without prompts: `GAME_DIR=/path/to/game LARP_VILLAIN=$PWD ./run-linux.sh`. Saves, cache and logs go to `~/.local/share/larp-villain/` (`STATE_DIR` changes this).

DLSS / FSR on Linux (optional): copy `bin/dlss`, `bin/fsr` and `bin/streamline` from a Windows install of this package (or a GIMZZY package) into `bin/`. The download script is Windows-only for now. Without these files the game still runs, only without the DLSS and FSR options.

---

## Suggested FOV values (horizontal degrees at 16:9)

| Feel | Third Person | First Person |
| --- | --- | --- |
| Game default | `default` (~79°) | `default` (~84°) |
| Comfortable | `85` – `95` | `90` – `105` |
| Wide / PC feel | `95` – `105` | `100` – `115` |
| Ultrawide / max | `110` – `130` | `110` – `130` |

## Credits & Licenses

- **First Person, Speedometer, Gameplay FOV integration & Villain-FPS packaging:** Villain-GH (GPL-3.0-or-later).
- **First-Person Driving Camera (`fp-drivecam` v0.5.2):** Stygia ([reqlay/fp-drivecam](https://github.com/reqlay/fp-drivecam)), MIT (`src/drivecam/LICENSE-fp-drivecam`).
- **Manual 6 Gearbox (`b81bb19`):** jackonick ([jackonick/Manual-6](https://github.com/jackonick/Manual-6)), GPL-3.0-or-later.
