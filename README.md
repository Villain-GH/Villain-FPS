# Villain-FPS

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

## Install — Windows (VODKA / LARP / GIMZZY based, `larp-villain`)

The Windows build is a complete package, not a file to drop into VODKA's or GIMZZY's folder (VODKA's launcher starts `vodka.exe`, and its shader set differs from this build's).

1. Download **`Villain-FPS-v<version>-windows-x64.zip`** and extract the whole zip (right-click > Extract All) to a folder you own, as `C:\Games\Villain-FPS`.
2. Double-click **`install.cmd`**: it asks for the game's folder (drag it into the window), downloads DLSS or FSR for your graphics card, asks where the shader cache goes, and puts a shortcut on the desktop. Coming from larp-villain 0.7/0.8: `install.cmd -From D:\larp-villain-v0.8.0` takes your game folder, FOV and camera settings, key bindings, DLSS/FSR files and shader cache. Saves are shared already (`%APPDATA%\GimzzyLarp\data`).
3. Start with the desktop shortcut or `series-x.cmd`. The first start compiles shaders (15 to 25 minutes, once).
4. Turn mods on or off, and pick mph/km/h or the speedometer look, in **`options.ini`**. FOV per camera: `bin\fov.ini`, live while playing (created at the first start).

Linux / Proton: unpack the same zip and run `./run-linux.sh`.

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
