use std::{env, path::PathBuf, process::Command};

fn main() {
    const SOURCE: &str = "java/AuthenticatedLaunch.java";
    println!("cargo:rerun-if-changed={SOURCE}");
    println!("cargo:rerun-if-env-changed=JAVA_HOME");
    let compiler = env::var_os("JAVA_HOME").map_or_else(
        || PathBuf::from("javac"),
        |home| PathBuf::from(home).join("bin/javac"),
    );
    let status = Command::new(compiler)
        .args(["--release", "17", "-d"])
        .arg(env::var_os("OUT_DIR").unwrap())
        .arg(SOURCE)
        .status()
        .expect("Install a JDK 17 or newer to compile AuthenticatedLaunch");
    assert!(status.success(), "Could not compile AuthenticatedLaunch");
}
