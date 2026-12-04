use std::{env, fs, path::PathBuf};

fn main() {
    for style in ["Regular", "Semibold"] {
        let source = format!("fonts/{style}.woff2");
        println!("cargo:rerun-if-changed={source}");
        let font = wuff::decompress_woff2(&fs::read(source).expect("read bundled font"))
            .expect("decode interface font");
        fs::write(
            PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("{style}.ttf")),
            font,
        )
        .unwrap();
    }
}
