## Install

**Windows (VODKA / Tequila / Jaxe / LARP):**
1. Download `Villain-FPV-v<version>-VODKA-LARP-plugin-windows-x64.zip` (or the bare `villain_fpv.dll`).
2. Copy `villain_fpv.dll` into your launcher's `mods\` folder (beside `vodka.exe` / `larp.exe`, or **Mods -> Open folder** in the VODKA launcher). Do **not** replace your launcher `.exe`.
3. Turn **OFF** your launcher's own First-Person setting (e.g. VODKA `Settings -> Effects & Camera -> First-person view`).
4. Launch the game. `villain_fpv.ini`, `fp-drivecam.ini` and `villain_fpv.log` appear in `mods\`. Edits to the `.ini` files apply live.

**Linux (PengVIn):**
1. Download `Villain-FPV-v<version>-PengVIn-linux-x64.tar.gz` (or the bare `villain_fpv.so`).
2. Copy `villain_fpv.so` into your PengVIn `mods/` folder (or the path in `title.mods` in `config.toml`). Close the game first.
3. Launch the game. `villain_fpv.ini` and `fp-drivecam.ini` appear beside the `.so`. Edits apply live.

Running VODKA / LARP under Proton? Use the Windows `villain_fpv.dll`.

**Updating:** drop the new `villain_fpv.dll` / `villain_fpv.so` into `mods/` — Villain-FPV automatically removes any old `villain_fps.dll` / `villain_fps.so` install and migrates `villain_fps.ini` (and PengVIn `state.toml`) to `villain_fpv`.

## Controls

![Villain-FPV Controls Reference](https://raw.githubusercontent.com/Villain-GH/Villain-FPV/v<version>/docs/controls.png)

### How to Change Hotkeys
- **In-game (recommended):** Open the overlay (`F6` or `Hold D-Pad Down + RB`), go to the **HUD** tab, select **Overlay Hotkey** (keyboard or gamepad), click or press `Enter` / `A`, then press the new key or button (`Esc` / `B` unbinds to `off`). **Repair Hotkey** is in **VEHICLE** and **Sunvisor Hotkey** is in **MIRRORS**.
- **Via `villain_fpv.ini` (live-reloaded every second):** Edit `menu_key` (e.g. `menu_key = F7`, `F8`, `HOME`, `INSERT`, `off`), `menu_button` (e.g. `RB`, `LB`, `Y`, `off`), `repair_key` / `repair_button`, `visor_key` / `visor_button`, or `manual_*` / `manual_key_*` in `mods/villain_fpv.ini`.

> **Mirror reflections note:** Adjustable mirrors steer real-time ray-traced reflections directly, but proper crisp mirror reflections require a launcher that supports full-resolution reflections.

`SHA256SUMS.txt` lists the checksum of every file.
