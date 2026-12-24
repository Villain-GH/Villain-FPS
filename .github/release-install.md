## Install

**Windows:**
1. Download `Villain-FPV-v<version>-windows-x64.zip` (or the bare `villain_fpv.dll`).
2. Copy `villain_fpv.dll` into your `mods\` folder. Do **not** replace any `.exe`.
3. Turn **OFF** any other first-person setting or mod, including one built into your launcher.
4. Launch the game. `villain_fpv.ini` (all your settings) and `villain_fpv.log` appear in `mods\`. Edits to the `.ini` apply live, except `[mirrors]`.

**Linux:**
1. Download `Villain-FPV-v<version>-linux-x64.tar.gz` (or the bare `villain_fpv.so`).
2. Copy `villain_fpv.so` into your `mods/` folder. Close the game first.
3. Launch the game. `villain_fpv.ini` (all your settings) appears beside the `.so`. Edits apply live, except `[mirrors]`.

Running the Windows version under Proton? Use `villain_fpv.dll`.

**Updating:** drop the new `villain_fpv.dll` / `villain_fpv.so` into `mods/` — Villain-FPV automatically removes any old `villain_fps.dll` / `villain_fps.so` install and migrates `villain_fps.ini` to `villain_fpv.ini`.

**Coming from v1.4.7 or older?** On the first launch the mod moves `fp-drivecam.ini` and `mirrors.ini` into `villain_fpv.ini`, then shortens that file to the settings you changed. Your old files stay beside it with `.old` at the end. To go back to an older version, delete the new `villain_fpv.ini` and remove `.old` from the old names.

**Moving to another PC or mod folder:** copy `villain_fpv.ini` beside the mod before the first launch there. Your mileage is in `odometer.ini`: beside the DLL on Windows, in the hidden data folder inside `mods/` on Linux.

## Controls

![Villain-FPV Controls Reference](https://raw.githubusercontent.com/Villain-GH/Villain-FPV/v<version>/docs/controls.png)

### Park (`P`) Mode (Manual Shifting)
- Hold **Shift Down** (`X` on gamepad / `]` on keyboard, ~1.2s) while stopped to enter **Park (`P`)** — entering a turned-off car in Manual mode also starts in `P`.
- While in `P`, the drivetrain is disconnected and the handbrake is locked: the car stays planted on slopes and you can **rev the engine freely without moving**.
- Tap **Shift Up** (`B` / `[`) to shift into `1st`, or **Shift Down** (`X` / `]`) for Reverse (`R`).

### How to Change Hotkeys
- **In-game (recommended):** Open the overlay (`F6` or `Hold D-Pad Down + RB`), go to the **CONTROLS** tab, select any key or button, click or press `Enter` / `A`, then press the new one. `Esc` sets it to `off`; `View` / `Back` / `Select` cancels.
- **Via `villain_fpv.ini` (live-reloaded within about two seconds of saving):** Edit `menu_key` (e.g. `menu_key = F7`, `F8`, `HOME`, `INSERT`, `off`), `menu_button` (e.g. `RB`, `LB`, `Y`, `off`), `repair_key` / `repair_button`, `fuel_key` / `fuel_button`, `visor_key` / `visor_button`, `hazards_key` / `hazards_button`, `windows_key` / `windows_button`, or `manual_*` / `manual_key_*` in `mods/villain_fpv.ini`.

> **Mirror reflections note:** Adjustable mirrors steer real-time ray-traced reflections directly, but crisp mirror reflections need full-resolution reflections.

`SHA256SUMS.txt` lists the checksum of every file.
