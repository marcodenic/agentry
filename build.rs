fn main() {
    println!("cargo:rerun-if-changed=src/presentation.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let file =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("presentation.o");
        assert!(
            std::process::Command::new("clang")
                .args(["-fobjc-arc", "-c", "src/presentation.m", "-o"])
                .arg(&file)
                .status()
                .unwrap()
                .success()
        );
        println!("cargo:rustc-link-arg={}", file.display());
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
}
