fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=keypause.exe.manifest");
    // O build.rs roda no Fedora mesmo no cross-compile, então #[cfg(windows)] não serve aqui:
    // o que vale é o sistema de destino.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("keypause.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
