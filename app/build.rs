//! Links the exe's icon (made by art/make_icons.py). Nothing else happens at build time.
fn main() {
    println!("cargo:rerun-if-changed=icon.o");
    println!("cargo:rustc-link-arg-bins={}/icon.o", std::env::var("CARGO_MANIFEST_DIR").unwrap());
}
