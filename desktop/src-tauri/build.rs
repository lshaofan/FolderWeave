fn main() {
    if std::env::var("TARGET").as_deref() == Ok("aarch64-apple-darwin") {
        let source = "macos/ExternalActions.m";
        println!("cargo:rerun-if-changed={source}");
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap())
            .join("ExternalActions.o");
        // 使用与目标架构匹配的系统 SDK，Intel 宿主交叉编译时不沿用主机架构。
        let status = std::process::Command::new("xcrun")
            .args([
                "--sdk",
                "macosx",
                "clang",
                "-arch",
                "arm64",
                "-mmacosx-version-min=11.0",
                "-fobjc-arc",
                "-fblocks",
                "-Wall",
                "-Werror",
                "-c",
                source,
                "-o",
            ])
            .arg(&out)
            .status()
            .expect("未找到 macOS SDK");
        assert!(status.success(), "原生文件交付组件编译失败");
        println!("cargo:rustc-link-arg={}", out.display());
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=CoreText");
    }
    tauri_build::build()
}
