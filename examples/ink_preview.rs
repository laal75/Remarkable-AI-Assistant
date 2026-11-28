//! What the pen draws for an SVG on the Paper Pro, at the screen's own resolution: the strokes
//! planned as they would be sent, drawn as the fineliner draws them (two pixels wide).
//!   cargo run --release --example ink_preview -- drawing.svg out.png
use ghostwriter::stroke_plan::{plan_strokes, PenModel};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let svg = std::fs::read_to_string(&args[1])?;
    let (width, height) = (1620u32, 2160u32);
    let strokes = plan_strokes(&svg, (width, height), &PenModel::FINELINER_THIN)?;
    let scale = width as f32 / ghostwriter::device::VIRTUAL_WIDTH as f32;
    let mut image = image::GrayImage::from_pixel(width, height, image::Luma([255]));
    let mut ink = |x: f32, y: f32| {
        // A fineliner line, two pixels wide
        for dy in 0..2 {
            for dx in 0..2 {
                let (px, py) = ((x - 0.5) as i64 + dx, (y - 0.5) as i64 + dy);
                if px >= 0 && py >= 0 && (px as u32) < width && (py as u32) < height {
                    image.put_pixel(px as u32, py as u32, image::Luma([0]));
                }
            }
        }
    };
    for stroke in &strokes {
        let points: Vec<(f32, f32)> = stroke.points.iter().map(|&(x, y)| (x * scale, y * scale)).collect();
        if points.len() == 1 {
            ink(points[0].0, points[0].1);
        }
        for pair in points.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            let steps = ((x1 - x0).abs().max((y1 - y0).abs()) * 2.0).ceil().max(1.0) as usize;
            for step in 0..=steps {
                let along = step as f32 / steps as f32;
                ink(x0 + (x1 - x0) * along, y0 + (y1 - y0) * along);
            }
        }
    }
    image.save(&args[2])?;
    println!("{} strokes", strokes.len());
    Ok(())
}
