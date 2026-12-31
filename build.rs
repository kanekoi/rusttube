//! Puts the icon and version information into the exe with windres (MSYS2 or any MinGW).
use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("app.o");
    let tool = env::var("WINDRES").unwrap_or("windres".into());
    match Command::new(&tool).args(["-O", "coff", "-i", "assets/app.rc", "-o"]).arg(&out).status() {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bin=afterglow={}", out.display()),
        _ => println!("cargo:warning={tool} did not run: the exe will have no icon"),
    }
}
