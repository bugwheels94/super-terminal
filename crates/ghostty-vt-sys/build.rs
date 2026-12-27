//! Builds libghostty-vt as a static library with Zig and links it.
//!
//! The source and dependency tarballs of a pinned release are downloaded from
//! release.files.ghostty.org and checked against pinned SHA-256 sums, then built offline
//! (see PACKAGING-LIBGHOSTTY.md in the tarball). Requires `zig` (the version the release
//! names, see `ZIG_VERSION`) and `curl` and `tar` on PATH.
//!
//! `GHOSTTY_VT_SRC`: an unpacked source tarball to build instead of downloading one
//! (`GHOSTTY_VT_DEPS`: its unpacked dependency tarball, defaults to `<src>-deps`).
//! `ZIG`: the zig binary to use.

use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// libghostty-vt release. Keep it equal to the version of the ghostty-web build the UI
/// uses (vendor/ghostty-web): snapshots only restore on the same version.
pub const VERSION: &str = "1.1.0";
const SOURCE_SHA256: &str = "e6bc7f1299b57c74c61fbf8d8a05cc102974d0a848731dae568bb7a362eee570";
const DEPS_SHA256: &str = "a4165a3ad16193a0740eb77d1b1379d43cfd90f42d42a89bf74ce21794eb5ac8";
/// Major.minor of the Zig release this libghostty-vt version builds with.
const ZIG_VERSION: &str = "0.17";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    for var in ["GHOSTTY_VT_SRC", "GHOSTTY_VT_DEPS", "ZIG", "MACOSX_DEPLOYMENT_TARGET"] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let zig = env::var("ZIG").unwrap_or_else(|_| "zig".into());
    check_zig(&zig);

    let (src, deps) = match env::var("GHOSTTY_VT_SRC") {
        Ok(src) => {
            let deps = env::var("GHOSTTY_VT_DEPS").unwrap_or_else(|_| format!("{src}-deps"));
            (PathBuf::from(src), PathBuf::from(deps))
        }
        Err(_) => download(&out),
    };

    let target = zig_target();
    // Per target: a changed target must not reuse an old build.
    let prefix = out.join(format!("pkg-{}", target.as_deref().unwrap_or("native")));
    let lib_dir = prefix.join("lib");
    let built = lib_dir.join("libghostty-vt.a");
    if !built.exists() {
        let mut cmd = Command::new(&zig);
        cmd.current_dir(&src)
            .arg("build")
            .arg("--prefix")
            .arg(&prefix)
            .arg("--system")
            .arg(&deps)
            .args(["-Doptimize=ReleaseFast", "-Dcpu=baseline", "-Dstrip=true"])
            .arg(format!("-Dlib-version-string={VERSION}"))
            // Ghostty's build reads its version from git when it's in a repository. The
            // unpacked source sits in this repository's target/, so it would find our
            // release tags (v4.0.0-beta.1) and panic; keep git from looking above it.
            .env("GIT_CEILING_DIRECTORIES", src.parent().unwrap_or(&src))
            // A cache of its own: Zig 0.17's `--system` can crash on archives other
            // builds leave in the global cache (see PACKAGING-LIBGHOSTTY.md).
            .env("ZIG_GLOBAL_CACHE_DIR", out.join("zig-global-cache"))
            .env("ZIG_LOCAL_CACHE_DIR", out.join("zig-local-cache"));
        if let Some(target) = &target {
            cmd.arg(format!("-Dtarget={target}"));
        }
        run(&mut cmd, "building libghostty-vt with zig");
    }
    assert!(built.exists(), "zig build did not produce {}", built.display());

    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=static=ghostty-vt");
    println!("cargo:include={}", prefix.join("include").display());
    println!("cargo:rustc-env=GHOSTTY_VT_VERSION={VERSION}");
}

fn check_zig(zig: &str) {
    let version = Command::new(zig)
        .arg("version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    match version {
        Some(v) if v == ZIG_VERSION || v.starts_with(&format!("{ZIG_VERSION}.")) => {}
        Some(v) => panic!("libghostty-vt {VERSION} needs Zig {ZIG_VERSION}.x, found {v} ({zig})"),
        None => panic!(
            "libghostty-vt {VERSION} needs Zig {ZIG_VERSION}.x to build: install it (https://ziglang.org/download/, \
             or `brew install zig`) or point ZIG at it"
        ),
    }
}

/// Download and unpack the pinned source and dependency tarballs (once per OUT_DIR).
fn download(out: &Path) -> (PathBuf, PathBuf) {
    let base = format!("https://release.files.ghostty.org/libghostty-vt/{VERSION}");
    let src = out.join(format!("libghostty-vt-{VERSION}"));
    let deps = out.join(format!("libghostty-vt-{VERSION}-deps"));
    for (dir, name, sha) in [
        (&src, format!("libghostty-vt-{VERSION}.tar.gz"), SOURCE_SHA256),
        (&deps, format!("libghostty-vt-{VERSION}-deps.tar.gz"), DEPS_SHA256),
    ] {
        if dir.exists() {
            continue;
        }
        let archive = out.join(&name);
        if !archive.exists() || sha256(&archive) != sha {
            let partial = out.join(format!("{name}.part"));
            run(
                Command::new("curl").args(["-fsSL", "--retry", "3", "-o"]).arg(&partial).arg(format!("{base}/{name}")),
                &format!("downloading {name}"),
            );
            let got = sha256(&partial);
            assert_eq!(got, sha, "{name}: SHA-256 mismatch (expected {sha}, got {got})");
            fs::rename(&partial, &archive).unwrap();
        }
        run(Command::new("tar").arg("-xzf").arg(&archive).arg("-C").arg(out), &format!("unpacking {name}"));
        assert!(dir.exists(), "{name} did not unpack to {}", dir.display());
    }
    (src, deps)
}

fn sha256(path: &Path) -> String {
    let bytes = fs::read(path).unwrap();
    Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Zig's name for the Rust target, or None to build for the host.
fn zig_target() -> Option<String> {
    let target = env::var("TARGET").unwrap();
    let arch = target.split('-').next().unwrap();
    if target.ends_with("-apple-darwin") {
        // Always explicit: Zig otherwise builds for the host's macOS version, which
        // can be newer than the one the binary supports.
        let min = env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "11.0".into());
        return Some(format!("{arch}-macos.{min}"));
    }
    if target == env::var("HOST").unwrap() {
        return None;
    }
    let zig = if target.ends_with("-linux-musl") {
        format!("{arch}-linux-musl")
    } else if target.ends_with("-linux-gnu") {
        format!("{arch}-linux-gnu")
    } else {
        panic!("libghostty-vt: no Zig target known for {target}");
    };
    Some(zig)
}

fn run(cmd: &mut Command, what: &str) {
    let status = cmd.status().unwrap_or_else(|e| panic!("{what}: could not run {:?}: {e}", cmd.get_program()));
    assert!(status.success(), "{what} failed ({status})");
}
