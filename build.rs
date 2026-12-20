fn main() {
    println!("cargo:rerun-if-changed=native/display.c");
    let mut build = cc::Build::new();
    let libs = ["sdl3", "sdl3-image", "freetype2", "harfbuzz", "libhangul"];
    for lib in libs {
        let info = pkg_config::Config::new()
            .cargo_metadata(false)
            .probe(lib)
            .unwrap_or_else(|e| panic!("{lib}: {e}"));
        build.includes(info.include_paths);
    }
    build.file("native/display.c").compile("display");
    for lib in libs {
        pkg_config::probe_library(lib).unwrap();
    }
}
