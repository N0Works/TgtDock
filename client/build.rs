fn main() {
    for path in ["src/client.rc", "src/icon.ico"] {
        println!("cargo:rerun-if-changed={path}");
    }
    embed_resource::compile_for("src/client.rc", ["tgtdock-client"], embed_resource::NONE)
        .manifest_required()
        .expect("The client requires its Windows icon");
}
