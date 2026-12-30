use std::path::PathBuf;

fn main() {
    write_ships(&PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ships.rs"));
    // gRPC client and server (the server is for scmon-mock) from the game's schema.
    println!("cargo:rerun-if-changed=proto");
    let protoc = protoc_bin_vendored::protoc_bin_path().expect("vendored protoc");
    // SAFETY: build scripts are single-threaded.
    unsafe { std::env::set_var("PROTOC", protoc) };
    tonic_prost_build::configure()
        .build_server(true)
        .build_client(true)
        .type_attribute(".", "#[derive(serde::Serialize)]")
        .compile_protos(
            &[
                "proto/sc/game/telemetry/v1/api.proto",
                "proto/sc/game/telemetry/v1/types.proto",
            ],
            &["proto"],
        )
        .expect("compiling the telemetry schema");

    println!("cargo:rerun-if-env-changed=SCMON_VERSION");
    let version = std::env::var("SCMON_VERSION")
        .unwrap_or_else(|_| std::env::var("CARGO_PKG_VERSION").unwrap_or_default());
    println!("cargo:rustc-env=SCMON_VERSION={version}");

    // The exe icon: the emblem on the accent-blue circle (the same drawing as the tray).
    println!("cargo:rerun-if-changed=../../assets/icon/emblem.png");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ScMon.ico");
        write_ico(&out, [0x4f, 0xa3, 0xe0]);
        let mut res = winresource::WindowsResource::new();
        res.set_icon(out.to_str().unwrap());
        res.set("ProductName", "SC Monitor")
            .set(
                "FileDescription",
                "SC Monitor - telemetry gateway for Star Citizen",
            )
            .set("InternalName", "ScMon")
            .set("OriginalFilename", "ScMon.exe")
            .set("ProductVersion", &version);
        res.compile().expect("failed to embed Windows resources");
    }
}

/// The views of the ships in assets/ships as (name, WebP bytes), sorted by name: `SHIPS` from the
/// top, `SIDES` and `FRONTS`.
fn write_ships(out: &std::path::Path) {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/ships");
    let mut src = String::new();
    for (name, dir) in [
        ("SHIPS", dir.clone()),
        ("SIDES", dir.join("side")),
        ("FRONTS", dir.join("front")),
    ] {
        println!("cargo:rerun-if-changed={}", dir.display());
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .expect("assets/ships")
            .filter_map(|e| {
                let name = e.ok()?.file_name().into_string().ok()?;
                name.strip_suffix(".webp").map(str::to_string)
            })
            .collect();
        names.sort();
        src += &format!("static {name}: &[(&str, &[u8])] = &[\n");
        for n in &names {
            let path = dir.join(format!("{n}.webp"));
            println!("cargo:rerun-if-changed={}", path.display());
            src += &format!(
                "    ({n:?}, include_bytes!({:?})),\n",
                path.display().to_string()
            );
        }
        src += "];\n";
    }
    std::fs::write(out, src).expect("writing ships.rs");
}

/// Multi-size .ico of the emblem on a filled circle of `rgb`.
fn write_ico(path: &std::path::Path, rgb: [u8; 3]) {
    let emblem = image::load_from_memory(include_bytes!("../../assets/icon/emblem.png"))
        .expect("emblem.png")
        .to_rgba8();
    let mut images = Vec::new();
    for size in [16u32, 24, 32, 48, 64, 256] {
        let img = compose(&emblem, size, rgb);
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image_rgba(&img, size)
            .expect("png");
        images.push((size, png));
    }
    // ICONDIR + ICONDIRENTRY[] + PNG payloads.
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, png) in &images {
        let s = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[s, s, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in &images {
        out.extend_from_slice(png);
    }
    std::fs::write(path, out).expect("writing the icon");
}

trait WriteRgba {
    fn write_image_rgba(self, img: &[u8], size: u32) -> image::ImageResult<()>;
}

impl<W: std::io::Write> WriteRgba for image::codecs::png::PngEncoder<W> {
    fn write_image_rgba(self, img: &[u8], size: u32) -> image::ImageResult<()> {
        use image::ImageEncoder;
        self.write_image(img, size, size, image::ExtendedColorType::Rgba8)
    }
}

// The drawing itself is shared with the tray (src/icon_art.rs).
include!("src/icon_art.rs");
