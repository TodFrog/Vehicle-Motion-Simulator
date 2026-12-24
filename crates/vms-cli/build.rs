//! wgpu links the OpenGL library of Windows, although VMS computes with Vulkan
//! or DirectX 12 only. Loading it took two thirds of the start time of `vms`.
//! A delayed library is loaded by the first call to it, which never comes.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:opengl32.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
}
