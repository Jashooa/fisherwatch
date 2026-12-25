fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // libspa 0.9 uses the spa_video_info_raw layout introduced in 0.3.65.
    pkg_config::Config::new()
        .cargo_metadata(false)
        .atleast_version("0.3.65")
        .probe("libpipewire-0.3")
        .expect("Install PipeWire development headers version 0.3.65 or newer");
}
