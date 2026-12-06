//! Baut das Programm-Symbol (LUMA-Zeichen) und die Versionsangaben in luma.exe ein,
//! damit Windows (Explorer → Eigenschaften → Details, Taskleiste) Name und Version zeigt.
//!
//! windres (MinGW) scheitert an Ordnern mit Leerzeichen ("Craft Anything"), deshalb
//! wird die Ressource in einem Ordner unter %TEMP% übersetzt und das Ergebnis
//! direkt zur exe gelinkt.

#[path = "src/icon_art.rs"]
mod icon_art;

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let work = std::env::temp_dir().join(format!("luma-res-{version}"));
    let _ = std::fs::create_dir_all(&work);

    // ICO mit mehreren Größen
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [16u32, 24, 32, 48, 64, 128, 256] {
        let img = ico::IconImage::from_rgba_data(size, size, icon_art::rgba(size));
        dir.add_entry(ico::IconDirEntry::encode(&img).expect("icon"));
    }
    dir.write(std::fs::File::create(work.join("luma.ico")).expect("ico file")).expect("write ico");

    let v: Vec<&str> = version.split('.').collect();
    let num = format!("{}, {}, {}, 0", v.first().unwrap_or(&"0"), v.get(1).unwrap_or(&"0"), v.get(2).unwrap_or(&"0"));
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "luma.ico"
1 VERSIONINFO
FILEVERSION {num}
PRODUCTVERSION {num}
FILEOS 0x40004
FILETYPE 0x1
{{
BLOCK "StringFileInfo"
{{
BLOCK "040704b0"
{{
VALUE "CompanyName", "LUMA"
VALUE "FileDescription", "LUMA - League Utility & Match Assistant"
VALUE "FileVersion", "{version}"
VALUE "InternalName", "luma"
VALUE "LegalCopyright", "Privat - nur fuer den eigenen Gebrauch"
VALUE "OriginalFilename", "LUMA.exe"
VALUE "ProductName", "LUMA"
VALUE "ProductVersion", "{version}"
}}
}}
BLOCK "VarFileInfo"
{{
VALUE "Translation", 0x0407, 0x04b0
}}
}}
"#
    );
    std::fs::write(work.join("luma.rc"), rc).expect("rc");

    let gnu = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    let ok = if gnu {
        Command::new("windres")
            .current_dir(&work)
            .args(["-i", "luma.rc", "--output-format=coff", "-o", "luma_res.o"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else {
        Command::new("rc").current_dir(&work).args(["/nologo", "/fo", "luma_res.res", "luma.rc"]).status().map(|s| s.success()).unwrap_or(false)
    };
    if !ok {
        println!("cargo:warning=Programm-Symbol nicht eingebaut (kein Ressourcen-Compiler gefunden) - die exe laeuft trotzdem.");
        return;
    }
    let obj = if gnu { "luma_res.o" } else { "luma_res.res" };
    let dest = out.join(obj);
    std::fs::copy(work.join(obj), &dest).expect("copy res");
    println!("cargo:rustc-link-arg-bins={}", dest.display());
}
