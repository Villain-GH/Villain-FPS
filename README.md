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
cd /home/villain/larp-test/villain-fps
cargo build --release
cp target/release/libvillain_fps.so target/release/villain_fps.so
```

---

## Install — VODKA / LARP / GIMZZY (`larp-villain`)

1. Use the built `larp.exe` from `larp-villain` (`target/x86_64-pc-windows-msvc/release/larp.exe` or the release zip — replaces `bin\larp.exe`).
2. Launch normally (`series-x.cmd` on Windows, `./run-linux.sh` on Linux/Proton).
3. On first launch, `larp.exe` creates **`fov.ini`** and **`fp-drivecam.ini`** beside itself (`bin\fov.ini`).
4. Edit `fov.ini` in Notepad or any text editor and save — changes apply **live in-game within 0.5 seconds** (no F10 menu required).
5. To disable any piece via environment variables: `LARP_FOV=0`, `LARP_SPEEDOMETER=off`, `LARP_MANUAL=0`, `LARP_FP_DRIVECAM=0`, `LARP_FIRST_PERSON=0`.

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
