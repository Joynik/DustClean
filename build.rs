// Compile a small, standalone mover. It never links the GUI or the command catalog.
use std::{env, path::PathBuf, process::Command};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=src/cleanup/mover.c");
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("Missing Cargo output path")?)
        .join("dustclean-mover");
    let status = Command::new("/usr/bin/clang")
        .args([
            "-std=c11",
            "-D_DARWIN_C_SOURCE",
            "-Os",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-arch",
            if env::var("CARGO_CFG_TARGET_ARCH")? == "aarch64" {
                "arm64"
            } else {
                "x86_64"
            },
            "src/cleanup/mover.c",
            "-o",
        ])
        .arg(&out)
        .status()?;
    assert!(status.success(), "Could not build DustClean file mover");
    let digest = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(out)
        .output()?;
    assert!(digest.status.success());
    let sum = std::str::from_utf8(&digest.stdout)?
        .split_whitespace()
        .next()
        .ok_or("Missing file mover digest")?;
    assert!(sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()));
    println!("cargo:rustc-env=DUSTCLEAN_MOVER_SHA256={sum}");
    Ok(())
}
