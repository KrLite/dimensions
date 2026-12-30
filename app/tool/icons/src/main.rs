use ico::{IconDir, IconDirEntry, IconImage, ResourceType};
use image::{RgbaImage, imageops};
use resvg::{tiny_skia, usvg};
use std::{env, error::Error, fs, path::Path};

const SIZE: u32 = 1024;
// Minecraft Java 26.4.1, assets/minecraft/textures/block. The second value
// is the underlying grayscale color, not the application's theme.
const BLOCKS: [(&str, u8); 8] = [
    ("obsidian", 0),
    ("calcite", 255),
    ("andesite", 255),
    ("diorite", 255),
    ("blackstone", 0),
    ("bedrock", 0),
    ("white_wool", 255),
    ("black_wool", 0),
];

type Result<T, E = Box<dyn Error>> = std::result::Result<T, E>;

fn background(block: &str, base: u8) -> Result<RgbaImage> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("blocks/{block}.png"));
    let mut texture = image::open(source)?.into_rgba8();
    for pixel in texture.pixels_mut() {
        for channel in &mut pixel.0[..3] {
            *channel = channel.midpoint(base);
        }
    }
    Ok(imageops::resize(&texture, SIZE, SIZE, imageops::Nearest))
}

fn draw_mark(icon: &mut RgbaImage, logo: &usvg::Tree) {
    // The exported viewBox is already at the intended scale on a 1024 pt canvas.
    let offset = tiny_skia::Transform::from_translate(
        (SIZE as f32 - logo.size().width()) / 2.,
        (SIZE as f32 - logo.size().height()) / 2.,
    );
    let mut canvas = tiny_skia::PixmapMut::from_bytes(icon, SIZE, SIZE).unwrap();
    resvg::render(logo, offset, &mut canvas);
}

// Resize opaque artwork first, then antialias the platform mask at its final
// resolution. This keeps the edges of white tiles free of dark fringes.
fn frame(square: &RgbaImage, size: u32, inset: u32, radius: u32) -> RgbaImage {
    let inset = (inset * size + SIZE / 2) / SIZE;
    let radius = (radius * size + SIZE / 2) / SIZE;
    let side = size - 2 * inset;
    let mut framed = RgbaImage::new(size, size);
    let mut tile = imageops::resize(square, side, side, imageops::Triangle);
    for y in 0..radius {
        for x in 0..radius {
            let dx = (radius - x) as f32 - 0.5;
            let dy = (radius - y) as f32 - 0.5;
            let alpha = (255. * (radius as f32 + 0.5 - dx.hypot(dy))) as u8;
            for i in [x, side - 1 - x] {
                for j in [y, side - 1 - y] {
                    let pixel = tile.get_pixel_mut(i, j);
                    pixel[3] = pixel[3].min(alpha);
                }
            }
        }
    }
    imageops::replace(&mut framed, &tile, inset.into(), inset.into());
    framed
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let platform = args.next().ok_or("expected platform")?;
    let out = args.next().ok_or("expected output directory")?;
    let out = Path::new(&out);
    let icons = out.join("icons");
    fs::create_dir_all(&icons)?;
    let (inset, radius, preview) = match platform.to_str() {
        Some("macos") => (100, 185, 1024),
        Some("windows") => (64, 112, 128),
        Some("linux") => (64, 176, 512),
        _ => return Err("expected macos, windows or linux".into()),
    };
    let logo = usvg::Tree::from_str(
        include_str!("../Dimensions.svg"),
        &usvg::Options::default(),
        &usvg::Resolvers::default(),
    )?;
    // Runtime tinting uses only the mark's alpha, never the block texture.
    let mut mark = RgbaImage::new(SIZE, SIZE);
    draw_mark(&mut mark, &logo);
    for pixel in mark.pixels_mut() {
        pixel.0[..3].fill(255);
    }
    let runtime = preview.max(256);
    frame(&mark, runtime, inset, radius).save(icons.join("mark.png"))?;
    for (block, base) in BLOCKS {
        let mut square = background(block, base)?;
        frame(&square, runtime, inset, radius).save(icons.join(format!("{block}-base.png")))?;
        draw_mark(&mut square, &logo);
        let render = |size| frame(&square, size, inset, radius);
        let png = icons.join(format!("{block}.png"));
        let preview_image = render(preview);
        preview_image.save(&png)?;
        if platform == "macos" && block == "obsidian" {
            let catalog = out.join("AppIcon.appiconset");
            fs::create_dir_all(&catalog)?;
            fs::copy(png, catalog.join("app_icon_1024.png"))?;
            for size in [16, 32, 64, 128, 256, 512] {
                render(size).save(catalog.join(format!("app_icon_{size}.png")))?;
            }
        } else if platform == "windows" {
            let mut ico = IconDir::new(ResourceType::Icon);
            let sizes = [16, 20, 24, 32, 40, 48, 64, 96, 256];
            for image in sizes.into_iter().map(render).chain([preview_image]) {
                let size = image.width();
                ico.add_entry(IconDirEntry::encode(&IconImage::from_rgba_data(
                    size,
                    size,
                    image.into_raw(),
                ))?);
            }
            ico.write(fs::File::create(icons.join(format!("{block}.ico")))?)?;
        } else if platform == "linux" && block == "obsidian" {
            for size in [16, 24, 32, 48, 64, 128, 256, 512] {
                let dir = out.join(format!("hicolor/{size}x{size}/apps"));
                fs::create_dir_all(&dir)?;
                let dest = dir.join("dev.krlite.dimensions.png");
                if size == preview {
                    fs::copy(&png, dest)?;
                } else {
                    render(size).save(dest)?;
                }
            }
        }
    }
    Ok(())
}
