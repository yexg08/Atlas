//! pone el icono y el nombre que muestra Windows

fn main() {
    println!("cargo:rerun-if-changed=grabador.rc");
    println!("cargo:rerun-if-changed=../../../branding/atlas-clips.ico");
    #[cfg(windows)]
    embed_resource::compile_for("grabador.rc", ["atlas-clips-recorder"], embed_resource::NONE).manifest_optional().expect("recursos del grabador");
}
