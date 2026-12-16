use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/hearthledger.rc");
    println!("cargo:rerun-if-changed=assets/hearthledger.ico");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let script = "assets/hearthledger.rc";
    let (mut compiler, resource) = if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc" {
        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
        let rc = find_msvc_tools::find_windows_sdk(&arch)
            .and_then(|sdk| {
                sdk.path()
                    .map(|dir| dir.join("rc.exe"))
                    .find(|p| p.is_file())
            })
            .unwrap_or_else(|| "rc.exe".into());
        let resource = out.join("hearthledger.res");
        let mut cmd = Command::new(rc);
        cmd.args(["/nologo", "/fo"]).arg(&resource).arg(script);
        (cmd, resource)
    } else {
        let resource = out.join("hearthledger.o");
        let mut cmd = Command::new("windres");
        cmd.args(["-i", script, "-O", "coff", "-o"]).arg(&resource);
        (cmd, resource)
    };
    let status = compiler
        .status()
        .expect("Windows resource compiler unavailable");
    assert!(status.success(), "Failed to compile HearthLedger icon");
    println!("cargo:rustc-link-arg={}", resource.display());
}
