use std::path::PathBuf;

use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer, write_png};

use super::{Findings, Order, replay};
use alfonso_desktop::test_support::startup::{SIZE, places};

#[test]
#[ignore = "needs an off-screen GPU and writes a picture series"]
fn document_opening_frames() {
    super::super::set_areas();
    let out =
        PathBuf::from(std::env::var_os("ALFONSO_OPENING_PICTURES").expect("set the output folder"));
    std::fs::create_dir_all(&out).unwrap();
    let (width, height) = (SIZE.0 as u32, SIZE.1 as u32);
    let gpu = Gpu::headless();
    let mut draw = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, width, height);

    for (name, place) in [
        ("fleet", places::FLEET),
        ("catalog", places::CATALOG),
        ("analytics", places::ANALYTICS),
        ("backup", places::BACKUP),
        ("computers", places::COMPUTERS),
    ] {
        if std::env::var("ALFONSO_OPENING_PLACES")
            .is_ok_and(|wanted| !wanted.split(',').any(|place| place == name))
        {
            continue;
        }
        let mut frames = Vec::new();
        replay(
            &place,
            false,
            Order::AsAsked,
            true,
            &mut Findings::new(),
            |rt, ms| {
                if !matches!(ms, 0 | 200 | 1000) {
                    return;
                }
                draw.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
                frames.push((ms, target.read(&gpu.device)));
            },
        );
        let (w, h) = (width as usize, height as usize);
        let mut sheet = Vec::with_capacity(w * h * 4 * frames.len());
        for y in 0..h {
            for (_, pixels) in &frames {
                sheet.extend_from_slice(&pixels[y * w * 4..(y + 1) * w * 4]);
            }
        }
        let times = frames
            .iter()
            .map(|(ms, _)| ms.to_string())
            .collect::<Vec<_>>();
        println!("{name}: frames at {} ms", times.join(", "));
        write_png(
            &out.join(format!("{name}.png")),
            width * frames.len() as u32,
            height,
            &sheet,
        )
        .unwrap();
    }
}
