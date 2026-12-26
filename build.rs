use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    // 1. Check PATH directly
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }

    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    };

    // 2. Check WindowsSdkDir / WindowsSDKVersion environment variables
    if let Ok(sdk_dir) = env::var("WindowsSdkDir") {
        let bin = Path::new(&sdk_dir).join("bin");
        if let Ok(ver) = env::var("WindowsSDKVersion") {
            let candidate = bin.join(ver.trim_end_matches('\\')).join(arch).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if let Some(found) = scan_sdk_bin(&bin, arch) {
            return Some(found);
        }
    }

    // 3. Scan standard Windows Kits 10 bin directory (newest version first)
    for root in [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ] {
        if let Some(found) = scan_sdk_bin(Path::new(root), arch) {
            return Some(found);
        }
    }

    None
}

fn scan_sdk_bin(bin_dir: &Path, arch: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(bin_dir).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    versions.reverse();

    for ver_dir in versions {
        let candidate = ver_dir.join(arch).join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let direct = bin_dir.join(arch).join("rc.exe");
    if direct.is_file() {
        return Some(direct);
    }
    None
}

fn find_sdk_um_include(rc_path: &Path) -> Option<PathBuf> {
    // rc_path is typically ...\Windows Kits\10\bin\<ver>\<arch>\rc.exe
    let ver_dir = rc_path.parent()?.parent()?;
    let ver_name = ver_dir.file_name()?;
    let kit_root = ver_dir.parent()?.parent()?;
    let um = kit_root.join("Include").join(ver_name).join("um");
    if um.is_dir() {
        return Some(um);
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=res/clearterm.rc");
    println!("cargo:rerun-if-changed=res/clearterm.ico");
    println!("cargo:rerun-if-changed=res/clearterm.manifest");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let rc_exe = find_rc_exe().expect("Could not locate Windows SDK rc.exe to compile resources");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let res_out = out_dir.join("clearterm.res");
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));
    let rc_file = manifest_dir.join("res").join("clearterm.rc");

    let mut cmd = Command::new(&rc_exe);
    cmd.arg("/nologo").arg("/c65001");
    if let Some(um_inc) = find_sdk_um_include(&rc_exe) {
        cmd.arg(format!("/I{}", um_inc.display()));
        if let Some(shared_inc) = um_inc.parent().map(|p| p.join("shared")) {
            if shared_inc.is_dir() {
                cmd.arg(format!("/I{}", shared_inc.display()));
            }
        }
    }
    cmd.arg("/fo").arg(&res_out).arg(&rc_file);

    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("Failed to invoke {}: {}", rc_exe.display(), e));
    assert!(status.success(), "rc.exe failed with status {}", status);

    println!("cargo:rustc-link-arg-bin=clearterm={}", res_out.display());
}
