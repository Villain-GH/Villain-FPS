use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.0.0".into());
    let mut parts = ver.split(['.', '-']).map(|s| s.parse::<u16>().unwrap_or(0));
    let major = parts.next().unwrap_or(1);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let rc_path = out_dir.join("villain_fpv.rc");
    let obj_path = out_dir.join("villain_fpv_res.o");

    let rc = format!(
        r#"1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x2L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "Villain-GH"
            VALUE "FileDescription", "Villain-FPV Gameplay and Camera Plugin"
            VALUE "FileVersion", "{major}.{minor}.{patch}.0"
            VALUE "InternalName", "villain_fpv.dll"
            VALUE "LegalCopyright", "Copyright (c) 2026 Villain-GH (GPL-3.0-or-later)"
            VALUE "OriginalFilename", "villain_fpv.dll"
            VALUE "ProductName", "Villain-FPV"
            VALUE "ProductVersion", "{major}.{minor}.{patch}.0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );

    fs::write(&rc_path, rc).expect("write villain_fpv.rc");

    // Resource compiler: `WINDRES` when set, else the mingw-w64 cross one. Without it the DLL
    // builds fine, only without version details in its properties.
    println!("cargo:rerun-if-env-changed=WINDRES");
    let windres = env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".into());
    let status = Command::new(&windres)
        .args([
            "-i",
            rc_path.to_str().unwrap(),
            "-O",
            "coff",
            "-o",
            obj_path.to_str().unwrap(),
        ])
        .status();

    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg={}", obj_path.display());
        }
        Ok(s) => println!("cargo:warning={windres} failed with {s}; building without VERSIONINFO"),
        Err(e) => {
            println!("cargo:warning=could not run {windres} ({e}); building without VERSIONINFO")
        }
    }
}
