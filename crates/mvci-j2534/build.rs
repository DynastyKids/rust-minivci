fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    println!("cargo:rerun-if-changed=src/mvci_j2534.def");
    if os == "windows" && arch == "x86" {
        // 32-bit stdcall exports are decorated (_PassThruOpen@8 / PassThruOpen@8).
        // J2534 hosts look up undecorated names, so strip the decoration.
        if env == "msvc" {
            let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
            println!("cargo:rustc-cdylib-link-arg=/DEF:{dir}/src/mvci_j2534.def");
        } else {
            println!("cargo:rustc-cdylib-link-arg=-Wl,--kill-at,--enable-stdcall-fixup");
        }
    }
    if os == "windows" && env == "gnu" {
        // No libgcc_s_dw2-1.dll / libwinpthread-1.dll runtime dependencies.
        println!("cargo:rustc-cdylib-link-arg=-static");
        println!("cargo:rustc-cdylib-link-arg=-static-libgcc");
    }
}
