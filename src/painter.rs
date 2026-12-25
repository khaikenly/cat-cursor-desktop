//! Paints the yarn on a thread of its own while the cat is being painted, so
//! that both are ready before the next screen refresh, even on a processor
//! that's saving power.

use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use tiny_skia::PixmapMut;

use crate::{
    display::Display,
    draw::{self, Place},
    yarn::Yarn,
};

/// Painted pixels and where they go on the display
#[derive(Default)]
pub struct Picture {
    pub left: i32,
    pub top: i32,
    /// Zero when there's nothing to see
    pub width: i32,
    pub height: i32,
    /// Rows without gaps, see `draw::paint`
    pub pixels: Vec<u8>,
}

/// The thread ends when this is dropped
pub struct Painter {
    orders: Sender<(Yarn, Display, Picture)>,
    done: Receiver<Picture>,
    /// The last picture, to use its memory again
    spare: Picture,
}

impl Painter {
    pub fn new() -> Self {
        let (orders, waiting) = mpsc::channel::<(Yarn, Display, Picture)>();
        let (finished, done) = mpsc::channel();
        thread::spawn(move || {
            for (yarn, display, mut picture) in waiting {
                picture.paint(&yarn, &display);
                if finished.send(picture).is_err() {
                    return;
                }
            }
        });
        Self { orders, done, spare: Picture::default() }
    }

    /// Every start needs a `finish`
    pub fn start(&mut self, yarn: &Yarn, display: &Display) {
        let _ = self.orders.send((yarn.clone(), *display, std::mem::take(&mut self.spare)));
    }

    /// Waits for the picture
    pub fn finish(&mut self) -> &Picture {
        self.spare = self.done.recv().unwrap_or_default();
        &self.spare
    }
}

impl Picture {
    fn paint(&mut self, yarn: &Yarn, display: &Display) {
        let ops = yarn.draw().list;
        let place = Place { x: 0.0, y: 0.0, scale: display.scale };
        let [left, top, right, bottom] = draw::area(&ops, place, display).unwrap_or_default();
        (self.left, self.top, self.width, self.height) = (left, top, right - left, bottom - top);
        self.pixels.resize(self.width as usize * self.height as usize * 4, 0);
        if let Some(mut out) = PixmapMut::from_bytes(&mut self.pixels, self.width as u32, self.height as u32) {
            draw::paint(&mut out, &ops, Place { x: -f64::from(left), y: -f64::from(top), ..place });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paints_the_yarn_where_it_lies() {
        let display = Display::new([0, 0, 1000, 860], [0, 0, 1000, 800], 1.25);
        let mut painter = Painter::new();
        let mut yarn = Yarn::new(800.0, 90.0, 600.0, 1.0);
        for _ in 0..2 {
            painter.start(&yarn, &display);
            let picture = painter.finish();
            let (x, y) = yarn.center();
            let (x, y) = ((x * 1.25) as i32 - picture.left, (y * 1.25) as i32 - picture.top);
            let middle = ((y * picture.width + x) * 4) as usize;
            // Blue comes first; the wool and its threads have little of it
            let [blue, _, red, alpha] = picture.pixels[middle..middle + 4] else { panic!() };
            assert!(blue < 0x50 && red > 0xA0 && alpha == 255, "{blue} {red} {alpha}");
            assert_eq!(picture.pixels.len(), (picture.width * picture.height * 4) as usize);
            yarn.push(900.0, 0.0, 0.0);
            yarn.step(0.05, false);
        }
    }
}
