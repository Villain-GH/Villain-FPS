//! One `villain_fpv.ini` for everything the player sets.
//!
//! Speedometer, keys, first person and FOV come first, followed by a `[camera]` and a `[mirrors]`
//! section. Each part reads and saves only its own text, so equal names in two parts never mix.

use std::fs;
use std::io::{self, ErrorKind};
use std::ops::Range;
use std::path::Path;
#[cfg(any(unix, test))]
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use crate::config::{Config, write_file_atomic};
use crate::drivecam::DriveCamConfig;

/// First line of the file, which lists only what differs from the defaults.
pub const HEADER: &str = "# Only what you changed. All settings: https://github.com/Villain-GH/Villain-FPV/blob/main/all-settings.ini";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Main,
    Camera,
    Mirrors,
}

/// Modified time and length of the file.
pub type Stamp = (SystemTime, u64);

/// What a part looks like on disk after a save.
pub struct Saved {
    pub stamp: Stamp,
    pub text: String,
}

/// Held for every read-change-write of the file, since three parts save to it.
static IO: Mutex<()> = Mutex::new(());

pub fn lock() -> MutexGuard<'static, ()> {
    IO.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Part {
    const SECTIONS: [(Self, &'static str); 2] =
        [(Self::Camera, "[camera]"), (Self::Mirrors, "[mirrors]")];

    /// Where this part's text sits in the file, without its header line.
    fn range(self, file: &str) -> Option<Range<usize>> {
        let mut start = (self == Self::Main).then_some(0);
        let mut seen = [false; Self::SECTIONS.len()];
        let mut at = 0;
        for line in file.split_inclusive('\n') {
            let next = at + line.len();
            let name = line.split(['#', ';']).next().unwrap_or_default().trim();
            // A repeated header is plain text, so nothing below it gets lost.
            let header = Self::SECTIONS
                .iter()
                .position(|(_, header)| name.eq_ignore_ascii_case(header))
                .filter(|&i| !std::mem::replace(&mut seen[i], true));
            if let Some(i) = header {
                if let Some(start) = start {
                    return Some(start..at);
                }
                start = (Self::SECTIONS[i].0 == self).then_some(next);
            }
            at = next;
        }
        start.map(|start| start..at)
    }

    pub fn text(self, file: &str) -> Option<&str> {
        self.range(file).map(|range| &file[range])
    }

    /// The file with this part's text replaced, adding its section when missing.
    fn replaced(self, file: &str, text: &str) -> String {
        let eol = if file.contains("\r\n") { "\r\n" } else { "\n" };
        let end_line = |out: &mut String| {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push_str(eol);
            }
        };
        let mut out;
        if let Some(range) = self.range(file) {
            out = format!("{}{text}", &file[..range.start]);
            if range.end < file.len() {
                end_line(&mut out);
                out.push_str(&file[range.end..]);
            }
        } else {
            out = file.to_owned();
            end_line(&mut out);
            for (part, header) in Self::SECTIONS {
                if part == self {
                    out.push_str(header);
                    out.push_str(eol);
                }
            }
            out.push_str(text);
        }
        out
    }
}

/// Keeps a file with odd characters readable instead of failing on it.
pub fn read(path: &Path) -> io::Result<String> {
    fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// True when there is nothing to load: no file, or an empty one left by a crash.
pub fn is_blank(path: &Path) -> bool {
    match read(path) {
        Ok(file) => file.trim().is_empty(),
        Err(e) => e.kind() == ErrorKind::NotFound,
    }
}

/// Same settings, ignoring the blank line that adding a section after this part leaves behind.
pub fn same_text(a: &str, b: &str) -> bool {
    a.trim_end() == b.trim_end()
}

/// This part's text, empty when its section is missing.
pub fn read_part(path: &Path, part: Part) -> io::Result<String> {
    read(path).map(|file| part.text(&file).unwrap_or_default().to_owned())
}

pub fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Saves one part and leaves the others as they are on disk.
pub fn update(path: &Path, part: Part, edit: impl FnOnce(&str) -> String) -> Option<Saved> {
    let _io = lock();
    let (old, missing) = match read(path) {
        // An editor may be halfway through saving, and the other parts are not known yet.
        Ok(file) if file.trim().is_empty() && part != Part::Main => return None,
        Ok(file) => (file, false),
        Err(e) if e.kind() == ErrorKind::NotFound && part == Part::Main => {
            (format!("{HEADER}\n"), true)
        }
        // Writing without knowing the other parts would erase them.
        Err(_) => return None,
    };
    let new = part.replaced(&old, &edit(part.text(&old).unwrap_or_default()));
    if missing || new != old {
        write_file_atomic(path, &new).ok()?;
    }
    Some(Saved {
        stamp: stamp(path)?,
        text: part.text(&new).unwrap_or_default().to_owned(),
    })
}

/// Pulls the separate files of v1.4.7 and older into `ini` once, then renames them to `.old`.
pub fn import_old(ini: &Path) {
    for (part, name) in [
        (Part::Camera, "fp-drivecam.ini"),
        (Part::Mirrors, "mirrors.ini"),
    ] {
        let old = ini.with_file_name(name);
        let has_section = read(ini).is_ok_and(|file| part.text(&file).is_some());
        if has_section || !old.is_file() {
            continue;
        }
        let imported = read(&old).is_ok_and(|text| {
            let text = text.trim_start_matches('\u{feff}');
            update(ini, part, |_| text.to_owned()).is_some()
        });
        if !imported {
            crate::log(&format!(
                "settings: cannot move {name} into {}",
                ini.display()
            ));
            continue;
        }
        crate::log(&format!("settings: moved {name} into {}", ini.display()));
        if part == Part::Camera {
            // The standalone fp-drivecam mod reads the same file name.
            let standalone = ["fp_drivecam.dll", "fp_drivecam.asi", "libfp_drivecam.so"];
            if standalone.iter().any(|f| ini.with_file_name(f).exists()) {
                continue;
            }
        }
        if let Err(e) = fs::rename(&old, ini.with_file_name(format!("{name}.old"))) {
            crate::log(&format!(
                "settings: cannot rename {name} to {name}.old: {e}"
            ));
        }
    }
}

/// `v` with up to `places` decimals and no trailing zeros.
pub fn num(v: f32, places: usize) -> String {
    let text = format!("{v:.places$}");
    let text = if places == 0 {
        &text
    } else {
        text.trim_end_matches('0').trim_end_matches('.')
    };
    if text == "-0" { "0" } else { text }.to_owned()
}

/// `text` without blank lines and without settings that change nothing. Comments stay with `notes`.
pub fn condense<T: PartialEq>(
    text: &str,
    notes: bool,
    key_val: impl Fn(&str) -> Option<(&str, &str)>,
    parse: impl Fn(&str) -> T,
) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let join = |lines: &[String]| {
        lines
            .iter()
            .map(|l| format!("{l}{eol}"))
            .collect::<String>()
    };
    let mut lines: Vec<String> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| match key_val(l) {
            _ if notes => Some(l.to_owned()),
            Some((k, v)) => Some(format!("{k} = {v}")),
            None => None,
        })
        .collect();
    let all = parse(text);
    if parse(&join(&lines)) != all {
        return text.to_owned();
    }
    let mut i = 0;
    while i < lines.len() {
        let line = lines.remove(i);
        if key_val(&line).is_none() || parse(&join(&lines)) != all {
            lines.insert(i, line);
            i += 1;
        }
    }
    join(&lines)
}

/// Shortens a file from v1.4.7 or older, which listed every setting with its comments. That file
/// stays beside the new one as `.old`.
pub fn shorten_old(ini: &Path) {
    let _io = lock();
    let Ok(file) = read(ini) else { return };
    if file.trim().is_empty() || file.lines().any(|l| l.trim() == HEADER) {
        return;
    }
    let mut name = ini.file_name().unwrap_or_default().to_owned();
    name.push(".old");
    let old = ini.with_file_name(name);
    // Shortened before, so any comments in it are the player's own.
    let notes = old.exists();
    if !notes && let Err(e) = fs::copy(ini, &old) {
        crate::log(&format!("settings: cannot keep {}: {e}", old.display()));
        return;
    }
    let file = file.trim_start_matches('\u{feff}');
    let eol = if file.contains("\r\n") { "\r\n" } else { "\n" };
    let main = Part::Main.text(file).unwrap_or_default();
    let mut new = format!("{HEADER}{eol}{}", Config::condense(main, notes));
    if let Some(text) = Part::Camera.text(file) {
        let text = DriveCamConfig::upgrade_v0_4(text);
        new = Part::Camera.replaced(&new, &DriveCamConfig::condense(&text, notes));
    }
    if let Some(text) = Part::Mirrors.text(file) {
        new = Part::Mirrors.replaced(&new, &crate::mirrors::condense(text, notes));
    }
    match write_file_atomic(ini, &new) {
        Ok(()) => crate::log(&format!(
            "settings: shortened {} to the changed settings",
            ini.display()
        )),
        Err(e) => crate::log(&format!("settings: cannot shorten {}: {e}", ini.display())),
    }
}

/// Copy of the settings in PengVIn's data folder, which survives an update that replaces the mod
/// folder.
#[cfg(any(unix, test))]
pub struct Backup {
    ini: PathBuf,
    copy: PathBuf,
    last: Option<Stamp>,
    done: Option<Stamp>,
}

#[cfg(any(unix, test))]
impl Backup {
    /// Puts the copy back when `ini` is gone or empty. `None` when that fails, so the good copy is not
    /// replaced with fresh defaults.
    pub fn restore(ini: &Path, data_dir: &Path) -> Option<Self> {
        let copy = data_dir.join("villain_fpv.ini");
        if is_blank(ini) && !is_blank(&copy) {
            if let Err(e) = read(&copy).and_then(|text| write_file_atomic(ini, &text)) {
                crate::log(&format!("settings: cannot restore {}: {e}", copy.display()));
                return None;
            }
            crate::log(&format!("settings: restored from {}", copy.display()));
        }
        Some(Self {
            ini: ini.to_owned(),
            copy,
            last: None,
            done: None,
        })
    }

    /// Called about once a second. Copies a changed file once it has stayed the same for a call.
    pub fn tick(&mut self) {
        let now = stamp(&self.ini);
        if now.is_none() || now == self.done || std::mem::replace(&mut self.last, now) != now {
            return;
        }
        let _io = lock();
        if let Ok(text) = read(&self.ini)
            && !text.trim().is_empty()
            && write_file_atomic(&self.copy, &text).is_ok()
        {
            self.done = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("villain_fpv_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parts_stay_apart_in_any_order() {
        for eol in ["\n", "\r\n"] {
            let file = [
                "a = 1",
                "",
                "[Mirrors]",
                "0x1 = 2",
                "",
                "[camera] # note",
                "enabled = false",
                "[camera]",
                "b = 3",
                "",
            ]
            .join(eol);
            let text = |part: Part, file: &str| part.text(file).map(|t| t.replace("\r\n", "\n"));
            assert_eq!(text(Part::Main, &file).unwrap(), "a = 1\n\n");
            assert_eq!(text(Part::Mirrors, &file).unwrap(), "0x1 = 2\n\n");
            let camera = "enabled = false\n[camera]\nb = 3\n";
            assert_eq!(text(Part::Camera, &file).unwrap(), camera);

            // Saving a part unchanged changes nothing, and a changed part leaves the others alone.
            for part in [Part::Main, Part::Camera, Part::Mirrors] {
                assert_eq!(part.replaced(&file, part.text(&file).unwrap()), file);
            }
            let new = Part::Mirrors.replaced(&file, "0x1 = 9");
            assert_eq!(text(Part::Mirrors, &new).unwrap(), "0x1 = 9\n");
            assert_eq!(text(Part::Main, &new).unwrap(), "a = 1\n\n");
            assert_eq!(text(Part::Camera, &new).unwrap(), camera);
        }
    }

    #[test]
    fn a_missing_section_is_added_at_the_end() {
        assert_eq!(Part::Camera.text("a = 1"), None);
        let file = Part::Camera.replaced("a = 1", "b = 2\n");
        assert_eq!(file, "a = 1\n[camera]\nb = 2\n");
        let file = Part::Mirrors.replaced(&file, "c = 3\n");
        assert_eq!(file, "a = 1\n[camera]\nb = 2\n[mirrors]\nc = 3\n");
        assert_eq!(Part::Main.replaced(&file, "a = 1"), file);
    }

    #[test]
    fn old_files_move_in_once() {
        let dir = folder("import");
        let ini = dir.join("villain_fpv.ini");
        let (camera, mirrors) = (dir.join("fp-drivecam.ini"), dir.join("mirrors.ini"));
        let main = "menu_key = F7\n";
        fs::write(&ini, main).unwrap();
        fs::write(
            &camera,
            "\u{feff}enabled = false\nveh_eye_0000abcd = 0.1, 0.2\n",
        )
        .unwrap();
        fs::write(&mirrors, "0x0000ABCD = 1,2,3,4,5,6,7\n").unwrap();
        import_old(&ini);

        let part = |part| read_part(&ini, part).unwrap();
        assert_eq!(part(Part::Main), main);
        assert!(part(Part::Camera).starts_with("enabled = false\nveh_eye_0000abcd = 0.1, 0.2\n"));
        assert_eq!(part(Part::Mirrors), "0x0000ABCD = 1,2,3,4,5,6,7\n");
        // `enabled` is also an old name for the FOV switch, which must not see the camera's.
        assert!(Config::parse(&part(Part::Main)).fov_enabled);
        assert!(!camera.exists() && dir.join("fp-drivecam.ini.old").exists());
        assert!(!mirrors.exists() && dir.join("mirrors.ini.old").exists());

        // An older version run in between writes a new default file, which must not win.
        let before = read(&ini).unwrap();
        fs::write(&camera, "enabled = true\n").unwrap();
        import_old(&ini);
        assert_eq!(read(&ini).unwrap(), before);
        assert!(camera.exists());

        // The standalone fp-drivecam mod keeps its own file.
        fs::write(&ini, main).unwrap();
        fs::write(dir.join("fp_drivecam.dll"), "").unwrap();
        import_old(&ini);
        assert!(part(Part::Camera).starts_with("enabled = true"));
        assert!(camera.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_never_erases_what_it_cannot_read() {
        let dir = folder("unreadable");
        let ini = dir.join("villain_fpv.ini");
        assert!(update(&ini, Part::Camera, |_| "a = 1\n".into()).is_none());
        assert!(!ini.exists());
        fs::write(&ini, "\n").unwrap();
        assert!(update(&ini, Part::Camera, |_| "a = 1\n".into()).is_none());
        fs::remove_file(&ini).unwrap();
        // A folder in its place exists but cannot be read as a file.
        fs::create_dir(&ini).unwrap();
        assert!(update(&ini, Part::Main, |_| "a = 1\n".into()).is_none());
        assert!(ini.is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_come_back_after_the_mod_folder_is_replaced() {
        let dir = folder("backup");
        let (mods, data) = (dir.join("mod"), dir.join("data"));
        fs::create_dir_all(&mods).unwrap();
        fs::create_dir_all(&data).unwrap();
        let (ini, copy) = (mods.join("villain_fpv.ini"), data.join("villain_fpv.ini"));

        let mut backup = Backup::restore(&ini, &data).unwrap();
        backup.tick();
        assert!(!ini.exists() && !copy.exists());
        fs::write(&ini, "menu_key = F7\n").unwrap();
        backup.tick();
        assert!(!copy.exists());
        backup.tick();
        assert_eq!(read(&copy).unwrap(), "menu_key = F7\n");

        fs::remove_dir_all(&mods).unwrap();
        backup.tick();
        backup.tick();
        assert_eq!(read(&copy).unwrap(), "menu_key = F7\n");
        // The folder cannot be written yet, so there is no backup to spoil the good copy.
        assert!(Backup::restore(&ini, &data).is_none());
        fs::create_dir_all(&mods).unwrap();
        assert!(Backup::restore(&ini, &data).is_some());
        assert_eq!(read(&ini).unwrap(), "menu_key = F7\n");

        fs::write(&ini, "").unwrap();
        assert!(Backup::restore(&ini, &data).is_some());
        assert_eq!(read(&ini).unwrap(), "menu_key = F7\n");

        // A file that is there always wins over the copy.
        fs::write(&ini, "menu_key = F8\n").unwrap();
        assert!(Backup::restore(&ini, &data).is_some());
        assert_eq!(read(&ini).unwrap(), "menu_key = F8\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_old_full_file_shrinks_to_the_changed_settings() {
        let dir = folder("shorten");
        let ini = dir.join("villain_fpv.ini");
        let old = dir.join("villain_fpv.ini.old");
        for eol in ["\n", "\r\n"] {
            let full = include_str!("../all-settings.ini")
                .replace(
                    "dial_color_low = default",
                    "dial_color_low = #3D5AFE # blue",
                )
                .replace(
                    "first_person_vehicle = default",
                    "first_person_vehicle = 96.5",
                )
                .replace("manual_up = B", "manual_up = X")
                .replace("manual_down = X", "manual_down = B")
                .replace("drivecam_active = true", "drivecam_active = false")
                .replace("max_yaw_deg = 28.0", "max_yaw_deg = 22.0 # mine")
                .replace(
                    "\n[mirrors]\n",
                    "veh_eye_0000abcd = 0.100, -0.050, 0.020, off\n\n[mirrors]\n",
                )
                + "0x0000ABCD = 1.0,-0.0,3.5,4.0,5.0,6.0,-105.0\n0x0000ABCE = 0.0,0.0,0.0,0.0,0.0,0.0,170.0\n";
            let full = format!("\u{feff}{}", full.replace('\n', eol));
            fs::write(&ini, &full).unwrap();
            shorten_old(&ini);
            let short = read(&ini).unwrap();
            let expected = [
                HEADER,
                "dial_color_low = #3D5AFE",
                "manual_up = X",
                "manual_down = B",
                "first_person_vehicle = 96.5",
                "[camera]",
                "drivecam_active = false",
                "max_yaw_deg = 22.0",
                "veh_eye_0000abcd = 0.100, -0.050, 0.020, off",
                "[mirrors]",
                "0x0000ABCD = 1,0,3.5,4,5,6",
                "0x0000ABCE = 0,0,0,0,0,0,170",
            ];
            assert_eq!(short.lines().collect::<Vec<_>>(), expected);
            assert_eq!(read(&old).unwrap(), full);
            shorten_old(&ini);
            assert_eq!(read(&ini).unwrap(), short);
            fs::remove_file(&old).unwrap();
        }

        // Without our first line, comments may be the player's own when `.old` is already there.
        fs::write(&old, "first").unwrap();
        fs::write(&ini, "# mine\n\nmenu_key = F7\nspeedometer = mph\n").unwrap();
        shorten_old(&ini);
        assert_eq!(
            read(&ini).unwrap(),
            format!("{HEADER}\n# mine\nmenu_key = F7\n")
        );
        assert_eq!(read(&old).unwrap(), "first");
        let _ = fs::remove_dir_all(&dir);
    }
}
