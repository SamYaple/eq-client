//! File properties for native Windows MSVC builds of the client.
use std::{env, fs, path::PathBuf, process::Command};

pub(super) fn stamp(version: &str) {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }

    let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("Cargo sets the target architecture");
    let sdk = find_msvc_tools::find_windows_sdk(&arch).expect("Windows SDK required");
    let rc = sdk
        .path()
        .map(|dir| dir.join("rc.exe"))
        .find(|p| p.is_file())
        .expect("Windows SDK resource compiler (rc.exe) required");

    // VERSIONINFO stores four 16-bit components. Preserve the complete
    // Cargo version in the two strings, including any prerelease suffix.
    let [major, minor, patch] = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    ]
    .map(|part| {
        part.parse::<u16>()
            .expect("Windows version component exceeds 65535")
    });
    let numbers = format!("{major},{minor},{patch},0");
    let text = format!(
        r#"1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0
FILEOS 0x40004L
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "Marginal Advantage"
            VALUE "FileVersion", "{version}"
            VALUE "OriginalFilename", "eq-client.exe"
            VALUE "ProductName", "Marginal Advantage"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let file = out.join("version.rc");
    let result = out.join("version.res");
    fs::write(&file, text).expect("write Windows version resource");
    let status = Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&result)
        .arg(&file)
        .status()
        .expect("run Windows resource compiler");
    assert!(
        status.success(),
        "Windows resource compiler failed with {status}"
    );
    println!("cargo:rustc-link-arg-bin=eq-client={}", result.display());
}
