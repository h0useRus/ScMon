use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=SCMON_VERSION");
    let version = std::env::var("SCMON_VERSION")
        .unwrap_or_else(|_| std::env::var("CARGO_PKG_VERSION").unwrap_or_default());
    println!("cargo:rustc-env=SCMON_VERSION={version}");
    println!("cargo:rerun-if-changed=../../assets/icon/emblem.png");
    write_ships(&PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ships.rs"));
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ScCoPilot.ico");
        write_ico(&out);
        let mut res = winresource::WindowsResource::new();
        res.set_icon(out.to_str().unwrap());
        res.set("ProductName", "SC Co-Pilot")
            .set(
                "FileDescription",
                "SC Co-Pilot - telemetry dashboard for Star Citizen",
            )
            .set("InternalName", "ScCoPilot")
            .set("OriginalFilename", "ScCoPilot.exe")
            .set("ProductVersion", &version);
        res.compile().expect("failed to embed Windows resources");
    }
}

/// `SHIPS`: every top view in assets/ships as (name, PNG bytes), sorted by name.
fn write_ships(out: &std::path::Path) {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/ships");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("assets/ships")
        .filter_map(|e| {
            let name = e.ok()?.file_name().into_string().ok()?;
            name.strip_suffix(".png").map(str::to_string)
        })
        .collect();
    names.sort();
    let mut src = String::from("pub(crate) static SHIPS: &[(&str, &[u8])] = &[\n");
    for n in &names {
        let path = dir.join(format!("{n}.png"));
        println!("cargo:rerun-if-changed={}", path.display());
        src += &format!(
            "    ({n:?}, include_bytes!({:?})),\n",
            path.display().to_string()
        );
    }
    src += "];\n";
    std::fs::write(out, src).expect("writing ships.rs");
}

/// The emblem on the HUD-glow circle, at the usual icon sizes.
fn write_ico(path: &std::path::Path) {
    use image::ImageEncoder;
    let emblem = image::load_from_memory(include_bytes!("../../assets/icon/emblem.png"))
        .expect("emblem.png")
        .to_rgba8();
    let mut images = Vec::new();
    for size in [16u32, 24, 32, 48, 64, 256] {
        let img = compose(&emblem, size, [0x39, 0xa7, 0xff]);
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&img, size, size, image::ExtendedColorType::Rgba8)
            .expect("png");
        images.push((size, png));
    }
    let mut out = vec![0, 0, 1, 0];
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

include!("../scmon/src/icon_art.rs");
