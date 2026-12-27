//! Paints drawing commands into a pixel buffer.

use std::rc::Rc;

use tiny_skia::{
    BlendMode, Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, PixmapMut, Rect, Stroke, Transform,
};

use crate::{display::Display, ops::Op, rig::SE};

/// Where commands go: their origin in pixels and the pixels per unit
#[derive(Clone, Copy)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
}

impl Place {
    fn transform(&self, op_on_floor: bool) -> Transform {
        let tall = if op_on_floor { SE } else { 1.0 };
        let scale = self.scale;
        Transform::from_row(scale as f32, 0.0, 0.0, (scale * tall) as f32, self.x as f32, self.y as f32)
    }
}

/// The pixels that painting may change: left, top, right, bottom
pub fn bounds(ops: &[Op], place: Place) -> Option<[f64; 4]> {
    let mut all: Option<[f64; 4]> = None;
    for op in ops.iter().filter(|op| !op.erase) {
        let edges = |path: &Path, tall: f64| {
            let b: Rect = path.bounds();
            [f64::from(b.left()), f64::from(b.top()) * tall, f64::from(b.right()), f64::from(b.bottom()) * tall]
        };
        let grow = op.stroke.unwrap_or(0.0) / 2.0;
        let [l, t, r, b] = edges(&op.path, if op.on_floor { SE } else { 1.0 });
        let mut area = [l - grow, t - grow, r + grow, b + grow];
        if let Some(clip) = &op.clip {
            let [l, t, r, b] = edges(clip, 1.0);
            area = [area[0].max(l), area[1].max(t), area[2].min(r), area[3].min(b)];
            if area[0] >= area[2] || area[1] >= area[3] {
                continue;
            }
        }
        let [l, t, r, b] = all.unwrap_or(area);
        all = Some([l.min(area[0]), t.min(area[1]), r.max(area[2]), b.max(area[3])]);
    }
    // One more pixel for soft edges
    all.map(|[l, t, r, b]| {
        [
            l * place.scale + place.x - 1.0,
            t * place.scale + place.y - 1.0,
            r * place.scale + place.x + 1.0,
            b * place.scale + place.y + 1.0,
        ]
    })
}

/// The same in whole pixels, as far as it's on the display
pub fn area(ops: &[Op], place: Place, display: &Display) -> Option<[i32; 4]> {
    let [l, t, r, b] = bounds(ops, place)?;
    let (right, bottom) = (f64::from(display.width), f64::from(display.height));
    let area = [l.max(0.0).floor(), t.max(0.0).floor(), r.min(right).ceil(), b.min(bottom).ceil()].map(|v| v as i32);
    (area[0] < area[2] && area[1] < area[3]).then_some(area)
}

/// The buffer gets blue first and red third, the order Windows wants
pub fn paint(out: &mut PixmapMut, ops: &[Op], place: Place) {
    out.fill(Color::TRANSPARENT);
    let mut mask: Option<(Rc<Path>, Mask)> = None;
    for op in ops {
        if let Some(clip) = &op.clip
            && !mask.as_ref().is_some_and(|(path, _)| Rc::ptr_eq(path, clip))
        {
            mask = Mask::new(out.width(), out.height()).map(|mut new| {
                new.fill_path(clip, FillRule::Winding, true, place.transform(false));
                (clip.clone(), new)
            });
        }
        let inside = op.clip.as_ref().and(mask.as_ref()).map(|(_, mask)| mask);
        let transform = place.transform(op.on_floor);
        let mut paint = color(op.color, op.alpha as f32);
        // The shadow is made of many layers so faint that hard edges don't
        // show, and they take far less time
        paint.anti_alias = !op.on_floor;
        if op.erase {
            paint.blend_mode = BlendMode::DestinationOut;
            out.fill_path(&op.path, &paint, FillRule::EvenOdd, transform, inside);
            continue;
        }
        match op.stroke {
            None => out.fill_path(&op.path, &paint, FillRule::Winding, transform, inside),
            Some(width) => {
                let stroke = Stroke {
                    width: width as f32,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                };
                out.stroke_path(&op.path, &paint, &stroke, transform, inside);
            }
        }
    }
}

fn color(rgb: u32, alpha: f32) -> Paint<'static> {
    let [_, r, g, b] = rgb.to_be_bytes();
    let channel = |c: u8| f32::from(c) / 255.0;
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    // Red and blue swapped on purpose, see `paint`
    if let Some(color) = Color::from_rgba(channel(b), channel(g), channel(r), alpha.clamp(0.0, 1.0)) {
        paint.set_color(color);
    }
    paint
}

/// A path from an outline that `add` draws
pub fn path(add: impl FnOnce(&mut PathBuilder)) -> Option<Path> {
    let mut builder = PathBuilder::new();
    add(&mut builder);
    builder.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cat::Side,
        coat,
        mouse::Button,
        ops::{Line, Ops},
        shape::Shaper,
        stage::Stage,
    };

    #[test]
    fn paints_inside_its_bounds_and_the_clip() {
        let mut ops = Ops::default();
        let square = |x: f64, size: f64| {
            let mut line = Line::default();
            line.polygon([(x, 0.0), (x + size, 0.0), (x + size, size), (x, size)]);
            line
        };
        ops.fill(square(0.0, 4.0), 0xFF8000, 1.0);
        ops.clip = Some(ops.list[0].path.clone());
        ops.fill(square(2.0, 10.0), 0x0000FF, 1.0);
        let place = Place { x: 5.0, y: 5.0, scale: 2.0 };
        assert_eq!(bounds(&ops.list, place), Some([4.0, 4.0, 14.0, 14.0]));
        let mut pixels = vec![0; 20 * 20 * 4];
        let mut out = PixmapMut::from_bytes(&mut pixels, 20, 20).unwrap();
        paint(&mut out, &ops.list, place);
        let at = |x: usize, y: usize| &pixels[(y * 20 + x) * 4..][..4];
        assert_eq!(at(6, 6), [0x00, 0x80, 0xFF, 0xFF]); // blue, green, red, alpha
        assert_eq!(at(11, 6), [0xFF, 0x00, 0x00, 0xFF]);
        assert_eq!(at(14, 6), [0; 4]);
    }

    /// Everything on the page in one picture, to look at. Run with
    /// `cargo test --release -- --ignored picture` and see target/picture-*.png
    #[test]
    #[ignore = "makes pictures for people to check"]
    fn picture() {
        for (name, coat) in [
            ("black", &coat::BLACK),
            ("orange", &coat::ORANGE),
            ("tabby", &coat::TABBY),
            ("grey", &coat::GREY),
            ("calico", &coat::CALICO),
        ] {
            let mut stage = Stage::new(900.0, 600.0, 1.0, false);
            let mut now = 0.0;
            stage.mouse_moved(450.0, 300.0, now);
            let mut frame = |stage: &mut Stage| {
                now += 1.0 / 60.0;
                stage.update(1.0 / 60.0, now);
                now
            };
            for _ in 0..260 {
                frame(&mut stage);
            }
            let now = frame(&mut stage);
            stage.pressed(Button::Middle, false, 450.0, 300.0, now);
            stage.volume_key(crate::volume::Key::Up, false, now);
            for _ in 0..20 {
                frame(&mut stage);
            }
            assert_ne!(stage.placed.as_ref().unwrap().hit, Some(Side::Left));
            let cat = stage.placed.as_ref().unwrap();
            let zoom = 1.5;
            let (w, h) = (1350u32, 900u32);
            let mut page = tiny_skia::Pixmap::new(w, h).unwrap();
            page.fill(Color::from_rgba8(200, 215, 225, 255));
            let on_page = Place { x: 0.0, y: 0.0, scale: zoom };
            let mut layers = vec![(stage.marks().list, on_page), (stage.yarn.draw().list, on_page)];
            layers.push((
                Shaper::default().draw(&cat.pose, cat.scale, coat, None),
                Place { x: cat.x * zoom, y: cat.y * zoom, scale: cat.scale * zoom },
            ));
            layers.push((stage.volume.draw(600.0).list, on_page));
            for (ops, place) in layers {
                let mut layer = tiny_skia::Pixmap::new(w, h).unwrap();
                paint(&mut layer.as_mut(), &ops, place);
                for pixel in layer.data_mut().as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
                page.draw_pixmap(0, 0, layer.as_ref(), &Default::default(), Transform::identity(), None);
            }
            page.save_png(format!("target/picture-{name}.png")).unwrap();
        }
    }

    /// Where the time goes in one frame. Run with
    /// `cargo test --release -- --ignored --nocapture time_per_frame`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn time_per_frame() {
        use crate::{clips::Clip, pose::Pose};
        use std::time::{Duration, Instant};
        let mut shaper = Shaper::default();
        for clip in [Clip::Idle, Clip::Walk, Clip::Run, Clip::Sleep, Clip::Purr360] {
            for (name, coat) in [
                ("black", &coat::BLACK),
                ("orange", &coat::ORANGE),
                ("tabby", &coat::TABBY),
                ("grey", &coat::GREY),
                ("calico", &coat::CALICO),
            ] {
                let (mut shaping, mut painting, mut area, mut count) = (Duration::ZERO, Duration::ZERO, 0.0, 0);
                for i in 0..300 {
                    let mut pose: Pose = clip.pose(f64::from(i % 100) / 100.0, 1.0);
                    pose.root.yaw = f64::from(i) * 0.05;
                    let start = Instant::now();
                    let ops = shaper.draw(&pose, 1.16, coat, None);
                    let middle = Instant::now();
                    let place = Place { x: 0.0, y: 0.0, scale: 1.45 };
                    let [l, t, r, b] = bounds(&ops, place).unwrap();
                    let (w, h) = ((r - l) as u32 + 1, (b - t) as u32 + 1);
                    let mut pixels = vec![0; (w * h * 4) as usize];
                    let mut out = PixmapMut::from_bytes(&mut pixels, w, h).unwrap();
                    paint(&mut out, &ops, Place { x: -l, y: -t, scale: 1.45 });
                    painting += middle.elapsed();
                    shaping += middle - start;
                    area += f64::from(w * h) / 300.0;
                    count += ops.len();
                }
                println!(
                    "{clip:?} {name}: shape {:?}, paint {:?}, {area:.0} pixels, {} commands",
                    shaping / 300,
                    painting / 300,
                    count / 300
                );
            }
        }
    }
}
