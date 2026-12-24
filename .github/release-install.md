## Install

**Windows (VODKA / Tequila / Jaxe / LARP):**
1. Download `Villain-FPV-v<version>-VODKA-LARP-plugin-windows-x64.zip` (or the bare `villain_fpv.dll`).
2. Copy `villain_fpv.dll` into your launcher's `mods\` folder (beside `vodka.exe` / `larp.exe`, or **Mods -> Open folder** in the VODKA launcher). Do **not** replace your launcher `.exe`.
3. Turn **OFF** your launcher's own First-Person setting (e.g. VODKA `Settings -> Effects & Camera -> First-person view`).
4. Launch the game. `villain_fpv.ini` (all your settings) and `villain_fpv.log` appear in `mods\`. Edits to the `.ini` apply live, except `[mirrors]`.

**Linux (PengVIn):**
1. Download `Villain-FPV-v<version>-PengVIn-linux-x64.tar.gz` (or the bare `villain_fpv.so`).
2. Copy `villain_fpv.so` into your PengVIn `mods/` folder (or the path in `title.mods` in `config.toml`). Close the game first.
3. Launch the game. `villain_fpv.ini` (all your settings) appears beside the `.so`. Edits apply live, except `[mirrors]`.

Running VODKA / LARP under Proton? Use the Windows `villain_fpv.dll`.

**Updating:** drop the new `villain_fpv.dll` / `villain_fpv.so` into `mods/` — Villain-FPV automatically removes any old `villain_fps.dll` / `villain_fps.so` install and migrates `villain_fps.ini` (and PengVIn `state.toml`) to `villain_fpv`.

**Coming from v1.4.7 or older?** On the first launch the mod moves `fp-drivecam.ini` and `mirrors.ini` into `villain_fpv.ini`, then shortens that file to the settings you changed. Your old files stay beside it with `.old` at the end. To go back to an older version, delete the new `villain_fpv.ini` and remove `.old` from the old names.

**Moving to another PC or mod folder:** copy `villain_fpv.ini` beside the mod before the first launch there. Your mileage is in `odometer.ini`: beside the DLL on Windows, in `.pengvin/data/<mod id>/` on PengVIn.

## Controls

![Villain-FPV Controls Reference](https://raw.githubusercontent.com/Villain-GH/Villain-FPV/v<version>/docs/controls.png)

### Park (`P`) Mode (Manual Shifting)
- Hold **Shift Down** (`X` on gamepad / `]` on keyboard, ~1.2s) while stopped to enter **Park (`P`)** — entering a turned-off car in Manual mode also starts in `P`.
- While in `P`, the drivetrain is disconnected and the handbrake is locked: the car stays planted on slopes and you can **rev the engine freely without moving**.
- Tap **Shift Up** (`B` / `[`) to shift into `1st`, or **Shift Down** (`X` / `]`) for Reverse (`R`).

### How to Change Hotkeys
- **In-game (recommended):** Open the overlay (`F6` or `Hold D-Pad Down + RB`), go to the **HUD** tab, select **Overlay Hotkey** (keyboard or gamepad), click or press `Enter` / `A`, then press the new key or button (`Esc` / `B` unbinds to `off`). **Repair**, **Hazards** and **Windows** hotkeys are in **VEHICLE** and **Sunvisor Hotkey** is in **MIRRORS**.
- **Via `villain_fpv.ini` (live-reloaded within about two seconds of saving):** Edit `menu_key` (e.g. `menu_key = F7`, `F8`, `HOME`, `INSERT`, `off`), `menu_button` (e.g. `RB`, `LB`, `Y`, `off`), `repair_key` / `repair_button`, `visor_key` / `visor_button`, `hazards_key` / `hazards_button`, `windows_key` / `windows_button`, or `manual_*` / `manual_key_*` in `mods/villain_fpv.ini`.

> **Mirror reflections note:** Adjustable mirrors steer real-time ray-traced reflections directly, but proper crisp mirror reflections require a launcher that supports full-resolution reflections.

`SHA256SUMS.txt` lists the checksum of every file.
