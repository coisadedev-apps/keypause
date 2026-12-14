fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=keypause.exe.manifest");
    embed_resource::compile("keypause.rc", embed_resource::NONE).manifest_optional().unwrap();
}
