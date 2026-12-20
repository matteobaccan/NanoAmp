// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use flate2::write::DeflateEncoder;
use flate2::Compression;
use std::env;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/nanoamp.rc");
    println!("cargo:rerun-if-changed=assets/nanoamp.ico");
    println!("cargo:rerun-if-changed=assets/recommended-radio-streams.m3u");
    println!("cargo:rerun-if-changed=assets/fonts/Ubuntu-Light.ttf");
    println!("cargo:rerun-if-changed=assets/fonts/Hack-Regular.ttf");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("MANIFEST_DIR not set"));

    // Compress bundled static assets (CC0 radio directory + subsetted UI fonts) with raw deflate
    // so the binary stays tiny while keeping readable/standard source files in the repository.
    for (rel_src, out_name) in [
        (
            "assets/recommended-radio-streams.m3u",
            "recommended-radio-streams.m3u.deflate",
        ),
        ("assets/fonts/Ubuntu-Light.ttf", "Ubuntu-Light.ttf.deflate"),
        ("assets/fonts/Hack-Regular.ttf", "Hack-Regular.ttf.deflate"),
    ] {
        let src_path = manifest_dir.join(rel_src);
        let raw = std::fs::read(&src_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", src_path.display()));
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
        encoder
            .write_all(&raw)
            .unwrap_or_else(|e| panic!("failed to deflate {rel_src}: {e}"));
        let deflated = encoder
            .finish()
            .unwrap_or_else(|e| panic!("failed to finish deflate for {rel_src}: {e}"));
        std::fs::write(out_dir.join(out_name), &deflated)
            .unwrap_or_else(|e| panic!("failed to write {out_name}: {e}"));
    }

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let rc_file = manifest_dir.join("assets").join("nanoamp.rc");
    let res_file = out_dir.join("nanoamp.res");

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        let rc_exe = find_windows_rc_exe().unwrap_or_else(|| PathBuf::from("rc.exe"));
        let status = Command::new(&rc_exe)
            .arg("/nologo")
            .arg("/fo")
            .arg(&res_file)
            .arg(&rc_file)
            .status();

        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg-bins={}", res_file.display());
            }
            Ok(s) => {
                println!(
                    "cargo:warning=rc.exe ({}) exited with status {}; building without embedded PE icon",
                    rc_exe.display(),
                    s
                );
            }
            Err(e) => {
                println!(
                    "cargo:warning=Could not run rc.exe ({}): {}; building without embedded PE icon",
                    rc_exe.display(),
                    e
                );
            }
        }
    } else {
        // MinGW / GNU toolchain fallback via windres
        let status = Command::new("windres")
            .arg(&rc_file)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&res_file)
            .status();
        if let Ok(s) = status {
            if s.success() {
                println!("cargo:rustc-link-arg-bins={}", res_file.display());
            }
        }
    }
}

fn find_windows_rc_exe() -> Option<PathBuf> {
    // 1. Prefer rc.exe already on PATH
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    // 2. Probe standard Windows Kits 10 bin directories
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        let arch_dirs: &[&str] = if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") {
            &["arm64", "x64"]
        } else {
            &["x64", "arm64"]
        };
        for v in versions {
            for arch in arch_dirs {
                let cand = v.join(arch).join("rc.exe");
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    None
}
