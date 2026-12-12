fn main() {
    // Re-embed additions and removals as well as changes to existing assets.
    println!("cargo::rerun-if-changed=../../client/dist");
}
