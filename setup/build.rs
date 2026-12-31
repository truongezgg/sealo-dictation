//! Links the exe's icon, the same as the app's.
fn main() {
    println!("cargo:rerun-if-changed=../app/icon.o");
    println!("cargo:rustc-link-arg-bins={}/../app/icon.o", std::env::var("CARGO_MANIFEST_DIR").unwrap());
}
