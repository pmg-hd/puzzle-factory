//! Renders the widgets to PNG files with a small software rasteriser.
//!
//! ```text
//! cargo run -p pf-ui --example showcase -- <output directory> [name filter]
//! ```

#[path = "showcase/raster.rs"]
mod raster;
#[path = "showcase/scenes.rs"]
mod scenes;

use pf_scene::assets::DirAssets;
use pf_ui::{Fonts, Input, Insets, Ui};
use raster::Raster;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().unwrap_or_else(|| "target/ui-showcase".into()));
    let filter = args.next().unwrap_or_default();
    std::fs::create_dir_all(&out)?;
    let assets = DirAssets::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"));

    let phone = Insets {
        left: 96.0,
        top: 0.0,
        right: 40.0,
        bottom: 44.0,
    };
    let none = Insets::default();
    let shots: [(&str, [u32; 2], f32, Insets, scenes::Scene); 11] = [
        ("widgets_720p", [1280, 720], 1.0, none, scenes::widgets),
        ("widgets_4k", [3840, 2160], 3.0, none, scenes::widgets),
        ("icons", [1280, 720], 1.0, none, scenes::icons),
        ("menu_1080p", [1920, 1080], 1.5, none, scenes::menu),
        ("editor_720p", [1280, 720], 1.0, none, scenes::editor),
        ("editor_phone", [2400, 1080], 2.5, phone, scenes::editor),
        ("drag_phone", [2400, 1080], 2.5, phone, scenes::dragging),
        ("settings_1080p", [1920, 1080], 1.25, none, scenes::settings),
        ("settings_phone", [2400, 1080], 2.5, phone, scenes::settings),
        ("result_720p", [1280, 720], 1.0, none, scenes::result),
        ("text_720p", [1280, 720], 1.0, none, scenes::text),
    ];
    for (name, size, scale, safe_area, scene) in shots {
        if !name.contains(&filter) {
            continue;
        }
        let mut ui = Ui::new(Fonts::load(&assets)?);
        let mut raster = Raster::new(size[0], size[1]);
        let mut state = scenes::State::default();
        // Let the animations settle.
        for step in 0..90 {
            let mut input = Input {
                screen: glam::vec2(size[0] as f32, size[1] as f32),
                scale,
                safe_area,
                is_touch: name.contains("phone"),
                ..Input::default()
            };
            state.step = step;
            scenes::script(name, step, &mut input);
            ui.begin(&input);
            scene(&mut ui, &mut state);
            let collisions = ui.id_collisions();
            anyhow::ensure!(collisions == 0, "{name}: {collisions} widgets share an id");
            let frame = ui.end();
            raster.upload(frame);
            if step == 89 {
                println!(
                    "{name}: {} quads, {} batches",
                    frame.quads.len(),
                    frame.batches.len()
                );
                raster.background();
                raster.draw(frame);
            }
        }
        raster.save(&out.join(format!("{name}.png")))?;
    }
    Ok(())
}
