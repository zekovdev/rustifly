//! Renders the packaged icons from their SVG sources:
//! `cargo run --example icons -- <folder>` writes `icon-<size>.png` files.

fn main() {
    let folder = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder"));
    for size in [16, 20, 24, 32, 40, 48, 64, 128, 256, 512, 1024] {
        let rgba = rustifly::util::app_icon_rgba(size);
        image::RgbaImage::from_raw(size as u32, size as u32, rgba)
            .expect("a whole picture")
            .save(folder.join(format!("icon-{size}.png")))
            .expect("the folder takes files");
    }
}
