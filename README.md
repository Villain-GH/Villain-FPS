# Villain-FPS

![First-person driving with the speedometer dial](docs/first-person.jpg)

| Classic (`dial`, default) | Forza (`forza`) | Need for Speed (`nfs`) | Custom Color Zones (`dial_color_*`) |
| :---: | :---: | :---: | :---: |
| <img src="docs/speedometer-dial.png" alt="Classic dial" width="210"> | <img src="docs/speedometer-forza.png" alt="Forza dial" width="210"> | <img src="docs/speedometer-nfs.png" alt="Need for Speed dial" width="210"> | <img src="docs/speedometer-custom.png" alt="Custom color zones example" width="210"> |

First-person, speedometer, driving camera dynamics, Manual 6 gearbox, and 4-camera gameplay FOV for GTA VI (build 1.0.2.1), supporting **Windows (VODKA / LARP / GIMZZY drop-in `villain_fps.dll`)** and **Linux (PengVIn drop-in `villain_fps.so`, or Proton VODKA/LARP)**.

## What is included

- **First Person (View's 4th step)** — press View / `V` (or Camera Menu `1 / 2 / 3 / 4`) to cycle into first person on foot and in vehicles (`first_person = true` in `villain_fps.ini`). **Turn OFF any built-in First-Person setting in your launcher** (VODKA `Settings -> Effects & Camera -> First-person view`, Tequila, LARP, etc.) so it does not force first person and override the Camera Menu.
- **Speedometer (4 layouts + live custom color zones)** — crisp anti-aliased RGBA8 renderer with live-reloaded `speedometer_layout` in `villain_fps.ini`:
  - `dial` *(default)*: classic round dial with fine ticks, scale numbers, redline band, eased needle, center gear ring, `MAN`/`AUTO`, slanted digital speed with dim leading zeros, and curved NOS & Fuel/Charge bars with icon/% readouts.
  - `forza`: Forza Horizon/Motorsport-inspired sweeping tach arc with glowing fill, racing needle, rounded gear badge, and oversized digital speed.
  - `nfs`: Need for Speed-inspired 28-block segmented neon RPM arc, redline shift-light flash, angled gear badge, and glowing NOS bar.
  - `man6`: compact digital box layout.
  - **Custom color zones** (`#RRGGBB` or `default` in `villain_fps.ini`): `dial_color_low`, `dial_color_mid`, `dial_color_redline`, `dial_color_needle`, `dial_color_gear`, `dial_color_nos`, `dial_color_fuel`.
- **Manual 6 Gearbox with Clutch** (by jackonick, up to `b81bb19`) — press `B + X` together in a vehicle to toggle manual/auto, tap `B` / `X` to shift up/down with over-rev protection, hold `LB` for clutch.
- **First-Person Driving Camera (`fp-drivecam` v0.5.3 by Stygia, `07d6ad1`)** — per-vehicle seat eye offsets, braking/accel/cornering/bump/impact head dynamics, bike/quad/boat/aircraft horizon leveling, wheelie side-peek, gear-shift head response, and dynamic speed/accel/braking FOV (`fp-drivecam.ini`, live-reloaded).
- **Per-Camera Gameplay FOV (4 cameras, no F10 menu needed)** — independent horizontal FOV at 16:9 (`60`–`130` or `default`) for:
  - `third_person_foot`
  - `third_person_vehicle`
  - `first_person_foot`
  - `first_person_vehicle`
  Aiming, scopes, sprint, and `fp-drivecam` dynamic speed FOV all scale proportionally.

---

## Install — Windows (VODKA / Tequila / LARP / GIMZZY / Jaxe drop-in plugin, no `.exe` replacement)

1. Download **`Villain-FPS-v<version>-VODKA-LARP-plugin-windows-x64.zip`** (or bare **`villain_fps.dll`**) from [Releases](https://github.com/Villain-GH/Villain-FPS/releases/latest).
2. Open your launcher's **`mods\`** folder (beside `vodka.exe`, `tequila.exe`, `larp.exe`, or click **Mods -> Open folder** in the VODKA launcher).
3. Copy **`villain_fps.dll`** into `mods\`. Do **not** replace your launcher `.exe`.
4. **Important:** Turn **OFF** any built-in First-Person toggle in your launcher (for example, VODKA **Settings -> Effects & Camera -> First-person view**, or F7 in-game). Leaving the launcher's own first-person toggle enabled forces first person and prevents switching back via the Camera Menu.
5. Launch the game normally. On first run, `villain_fps.dll` creates **`villain_fps.ini`**, **`fp-drivecam.ini`**, and **`villain_fps.log`** in `mods\`.
6. Edit `mods\villain_fps.ini` or `mods\fp-drivecam.ini` in any text editor and save — changes apply **live in-game every second** (no restart needed).

> **Note:** On Windows, `villain_fps.dll` is a standalone DLL (standard Windows system DLLs only, no extra runtime files). If you only want the speedometer/Manual 6/FOV and prefer your launcher's own First-Person toggle, set `first_person = false` in `mods\villain_fps.ini`.

---

## Install — Linux (PengVIn drop-in native `.so` mod)

1. Download **`Villain-FPS-v<version>-PengVIn-linux-x64.tar.gz`** (or bare **`villain_fps.so`**) from [Releases](https://github.com/Villain-GH/Villain-FPS/releases/latest).
2. Copy **`villain_fps.so`** into your PengVIn `mods/` folder (`<pengvin>/mods/` or the path set in `title.mods` in `config.toml`).
3. Launch the game. PengVIn loads `villain_fps.so` automatically and creates **`villain_fps.ini`** and **`fp-drivecam.ini`** beside it on first run.
4. Edit `villain_fps.ini` or `fp-drivecam.ini` in any text editor and save — changes apply **live in-game every second** (no restart, no F10 menu).

> **Note on PengVIn's built-in Pause Menu FOV:** All 4 FOV rows in `villain_fps.ini` default to `default` (untouched), so PengVIn's built-in Pause Menu FOV sliders work normally out of the box. Setting a number (`60`–`130`) in `villain_fps.ini` overrides that camera live.
>
> **Linux under Proton (VODKA / LARP):** If you run Windows VODKA/LARP through Proton instead of PengVIn, drop **`villain_fps.dll`** into your VODKA/LARP `mods/` folder — the same Windows plugin works under Proton.

---

## Building from source

```bash
# Linux (PengVIn native .so)
cargo build --release
cp target/release/libvillain_fps.so target/release/villain_fps.so

# Windows (VODKA / LARP / GIMZZY drop-in .dll, cross-compiled on Linux with mingw-w64)
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# output: target/x86_64-pc-windows-gnu/release/villain_fps.dll
```

---

## Install — Standalone Windows / Proton Package (v1.0.1 `larp-villain`)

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
- **First-Person Driving Camera (`fp-drivecam` v0.5.3):** Stygia ([reqlay/fp-drivecam](https://github.com/reqlay/fp-drivecam)), MIT (`src/drivecam/LICENSE-fp-drivecam`).
- **Manual 6 Gearbox (`b81bb19`):** jackonick ([jackonick/Manual-6](https://github.com/jackonick/Manual-6)), GPL-3.0-or-later.
