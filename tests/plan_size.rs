//! How many strokes an SVG takes to draw on the Paper Pro: `PLAN_SVG=page.svg cargo test --test plan_size -- --ignored --nocapture`
use ghostwriter::device::DeviceModel;
use ghostwriter::pen::DrawingPen;
use ghostwriter::stroke_plan::{plan_drawing, simulate};

#[test]
#[ignore]
fn strokes_for_an_svg() {
    let Ok(path) = std::env::var("PLAN_SVG") else { return };
    let svg = std::fs::read_to_string(path).unwrap();
    let pen = DrawingPen::from_name("ballpoint").unwrap().model();
    let started = std::time::Instant::now();
    let layers = plan_drawing(&svg, DeviceModel::RemarkablePaperPro.page_size(), &pen).unwrap();
    let strokes: usize = layers.iter().map(|layer| layer.1.len()).sum();
    if let Ok(out) = std::env::var("PLAN_PNG") {
        let strokes: Vec<_> = layers.iter().flat_map(|layer| layer.1.clone()).collect();
        let size = DeviceModel::RemarkablePaperPro.page_size();
        ghostwriter::util::write_bitmap_to_file(&simulate(&strokes, size, &pen), &out).unwrap();
    }
    println!("{} strokes in {} inks, planned in {:?}; about {:.0} s to draw", strokes, layers.len(), started.elapsed(), strokes as f32 / 1500.0);
}
