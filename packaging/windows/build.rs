fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=../../packaging/windows/rovar.rc");
    println!("cargo:rerun-if-changed=../../crates/rovar/icons/rovar.ico");
    embed_resource::compile_for(
        "../../packaging/windows/rovar.rc",
        [env!("CARGO_PKG_NAME")],
        embed_resource::NONE,
    )
    .manifest_required()
    .expect("Could not embed the Windows application icon");
}
