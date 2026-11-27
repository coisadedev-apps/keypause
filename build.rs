fn main() {
    println!("cargo:rerun-if-changed=assets");
    embed_resource::compile("keypause.rc", embed_resource::NONE).manifest_optional().unwrap();
}
