use std::{env, path::PathBuf, process::Command};
fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("app.res");
    for s in ["app.rc", "app.manifest", "dragon.ico"] {
        println!("cargo:rerun-if-changed={s}");
    }
    let rc = env::var_os("RC").unwrap_or_else(|| "rc.exe".into());
    let result = Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&out)
        .arg("app.rc")
        .status()
        .expect("rc.exe missing, run build.ps1");
    assert!(result.success());
    println!("cargo:rustc-link-arg={}", out.display());
    println!("cargo:rustc-link-arg=/MANIFEST:NO");
}
