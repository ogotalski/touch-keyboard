fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(feature = "uiaccess")]
    embed_manifest::embed_manifest(embed_manifest::new_manifest("TouchKeyboard").ui_access(true)).expect("манифест не встроился");
}
