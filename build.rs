use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_precompiled_liquid_glass)");
    println!("cargo:rustc-check-cfg=cfg(has_precompiled_alt_tab_3d)");
    println!("cargo:rerun-if-changed=assets/chalzdock.ico");
    println!("cargo:rerun-if-changed=assets/chalzdock.rc");
    println!("cargo:rerun-if-changed=src/gfx/shaders/liquid_glass.hlsl");
    println!("cargo:rerun-if-changed=src/gfx/shaders/alt_tab_3d.hlsl");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let res_path = out_dir.join("chalzdock.res");

    if let Some(rc) = find_rc_exe() {
        let status = Command::new(rc)
            .args([
                "/nologo",
                "/fo",
                res_path.to_str().unwrap(),
                "assets/chalzdock.rc",
            ])
            .status();
        if matches!(status, Ok(s) if s.success()) && res_path.exists() {
            println!("cargo:rustc-link-arg-bin=ChalzDock={}", res_path.display());
        }
    }

    let require_precompiled =
        env::var_os("CI").is_some() || env::var("PROFILE").as_deref() == Ok("release");

    if let Some(fxc) = find_fxc_exe() {
        if compile_hlsl_pair(
            &fxc,
            "src/gfx/shaders/liquid_glass.hlsl",
            &out_dir.join("liquid_glass_vs.cso"),
            &out_dir.join("liquid_glass_ps.cso"),
        ) {
            println!("cargo:rustc-cfg=has_precompiled_liquid_glass");
        } else if require_precompiled {
            panic!(
                "fxc.exe failed to precompile src/gfx/shaders/liquid_glass.hlsl in CI/release build"
            );
        }
        if compile_hlsl_pair(
            &fxc,
            "src/gfx/shaders/alt_tab_3d.hlsl",
            &out_dir.join("alt_tab_3d_vs.cso"),
            &out_dir.join("alt_tab_3d_ps.cso"),
        ) {
            println!("cargo:rustc-cfg=has_precompiled_alt_tab_3d");
        } else if require_precompiled {
            panic!(
                "fxc.exe failed to precompile src/gfx/shaders/alt_tab_3d.hlsl in CI/release build"
            );
        }
    } else if require_precompiled {
        panic!("fxc.exe not found in PATH or Windows Kits; shader precompilation is required in CI/release builds");
    }
}

fn compile_hlsl_pair(
    fxc: &PathBuf,
    hlsl_path: &str,
    vs_out: &PathBuf,
    ps_out: &PathBuf,
) -> bool {
    let vs_status = Command::new(fxc)
        .args([
            "/nologo",
            "/T",
            "vs_5_0",
            "/E",
            "VSMain",
            "/O3",
            "/Fo",
            vs_out.to_str().unwrap(),
            hlsl_path,
        ])
        .status();
    let ps_status = Command::new(fxc)
        .args([
            "/nologo",
            "/T",
            "ps_5_0",
            "/E",
            "PSMain",
            "/O3",
            "/Fo",
            ps_out.to_str().unwrap(),
            hlsl_path,
        ])
        .status();
    matches!(vs_status, Ok(s) if s.success())
        && matches!(ps_status, Ok(s) if s.success())
        && vs_out.exists()
        && ps_out.exists()
}

fn find_rc_exe() -> Option<PathBuf> {
    find_sdk_tool("rc.exe")
}

fn find_fxc_exe() -> Option<PathBuf> {
    find_sdk_tool("fxc.exe")
}

fn find_sdk_tool(exe_name: &str) -> Option<PathBuf> {
    if let Ok(path) = env::var("PATH") {
        for dir in env::split_paths(&path) {
            let cand = dir.join(exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(&kits) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path().join("x64").join(exe_name))
            .filter(|p| p.is_file())
            .collect();
        versions.sort();
        if let Some(latest) = versions.pop() {
            return Some(latest);
        }
    }
    None
}
