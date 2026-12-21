use std::process::Command;

fn main() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let rc = format!("{manifest_dir}/assets/quickshot.rc");
    let ico = format!("{manifest_dir}/assets/quickshot.ico");
    let res = format!("{out_dir}/quickshot.res");
    let status = Command::new("rc.exe")
        .args(["/fo", &res, &rc])
        .current_dir(&format!("{manifest_dir}/assets"))
        .status();
    match status {
        Ok(s) if s.success() => {}
        _ => {
            let status = Command::new("llvm-rc")
                .args(["/fo", &res, &rc])
                .current_dir(&format!("{manifest_dir}/assets"))
                .status()
                .expect("rc.exe and llvm-rc both failed");
            assert!(status.success(), "resource compile failed");
        }
    }
    println!("cargo:rustc-link-arg={res}");
    println!("cargo:rerun-if-changed={rc}");
    println!("cargo:rerun-if-changed={ico}");
}
