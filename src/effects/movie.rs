use gpui::{Bounds, Pixels, RenderImage, Window, point, size};
use image::{Frame, RgbaImage};
use image_webp::WebPDecoder;
use serde_json::Value;
use std::{cell::RefCell, io::Cursor, sync::Arc};

pub(crate) fn builtin(id: &str) -> Option<&'static [u8]> {
    #[cfg(any(windows, target_os = "linux", test))]
    match id {
        "builtin:speed" => return Some(include_bytes!("../../assets/effects/speed.webp")),
        "builtin:dragon" => return Some(include_bytes!("../../assets/effects/dragon.webp")),
        "builtin:portal" => return Some(include_bytes!("../../assets/effects/portal.webp")),
        "builtin:royal" => return Some(include_bytes!("../../assets/effects/royal.webp")),
        _ => {}
    }
    let _ = id;
    None
}

fn frames(bytes: &'static [u8], alpha: f32) -> Option<impl Iterator<Item = RgbaImage>> {
    let mut decoder = WebPDecoder::new(Cursor::new(bytes)).ok()?;
    if decoder.dimensions() != (600, 500) || decoder.num_frames() != 80 || !decoder.has_alpha() {
        return None;
    }
    decoder.set_background_color([0; 4]).ok()?;
    Some((0..80).map_while(move |_| {
        let mut buf = RgbaImage::new(600, 500);
        if decoder.read_frame(&mut buf).ok()? != 50 {
            return None;
        }
        // GPUI uploads straight BGRA.
        for p in buf.pixels_mut() {
            p.0.swap(0, 2);
            p[3] = (p[3] as f32 * alpha).round() as u8;
        }
        Some(buf)
    }))
}

#[cfg(any(windows, target_os = "linux", test))]
pub(crate) fn preview(
    id: &str,
    owner: std::sync::Weak<str>,
    poster: bool,
) -> Option<(Vec<Frame>, f64)> {
    let mut out = Vec::new();
    for (i, img) in frames(builtin(id)?, 1.)?.enumerate() {
        if owner.strong_count() == 0 {
            return None;
        }
        let selected = if poster { i == 40 } else { i % 2 == 0 };
        if selected {
            out.push(Frame::new(image::imageops::resize(
                &img,
                216,
                180,
                image::imageops::FilterType::Nearest,
            )));
            if poster {
                break;
            }
        }
    }
    Some((out, 4.))
}

type Sample = (usize, Arc<RenderImage>);
pub(super) struct Movie {
    rx: async_channel::Receiver<Sample>,
    current: RefCell<Option<Sample>>,
    x: f32,
    y: f32,
    height: f32,
}
impl Movie {
    pub fn new(data: &Value) -> Result<Self, String> {
        let bytes = data["animation"]
            .as_str()
            .and_then(builtin)
            .ok_or("动画不存在")?;
        let percent = |k: &str, d: f64| data[k].as_f64().unwrap_or(d).clamp(0., 100.) as f32 / 100.;
        let alpha = percent("animationOpacity", 100.);
        let (x, y) = match data["animationPosition"].as_str() {
            Some("bottomLeft") => (0., 1.),
            Some("bottomRight") => (1., 1.),
            Some("center") => (0.5, 0.5),
            Some("custom") => (percent("animationX", 50.), percent("animationY", 50.)),
            _ => (0.5, 1.),
        };
        let count = data["animationRepeat"].as_u64().unwrap_or(1).clamp(1, 10) as usize;
        let (tx, rx) = async_channel::bounded(2);
        std::thread::Builder::new()
            .name("animation".into())
            .spawn(move || {
                for pass in 0..count {
                    let Some(frames) = frames(bytes, alpha) else {
                        return;
                    };
                    for (i, img) in frames.enumerate() {
                        if tx
                            .send_blocking((
                                pass * 80 + i,
                                Arc::new(RenderImage::new(vec![Frame::new(img)])),
                            ))
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            rx,
            current: RefCell::new(None),
            x,
            y,
            height: percent("animationSize", 42.).max(0.1),
        })
    }
    pub fn release(&self, w: &mut Window) {
        self.rx.close();
        if let Some((_, img)) = self.current.take() {
            let _ = w.drop_image(img);
        }
    }
    pub fn paint(&self, target: usize, b: Bounds<Pixels>, w: &mut Window) {
        let mut current = self.current.borrow_mut();
        while current.as_ref().is_none_or(|(i, _)| *i < target) {
            let Ok(next) = self.rx.try_recv() else { break };
            if let Some((_, img)) = current.replace(next) {
                let _ = w.drop_image(img);
            }
        }
        let Some((i, img)) = current.as_ref() else {
            return;
        };
        if i / 80 != target / 80 {
            return;
        }
        let h = (b.size.height * self.height).min(b.size.width / 1.2);
        let sz = size(h * 1.2, h);
        let origin = b.origin
            + point(
                (b.size.width - sz.width) * self.x,
                (b.size.height - h) * self.y,
            );
        let _ = w.paint_image(
            Bounds::new(origin, sz),
            Default::default(),
            img.clone(),
            0,
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builtin_alpha_and_timing() {
        for (id, _) in crate::hooks::ANIMATIONS {
            let mut iter = frames(builtin(id).unwrap(), 1.).unwrap();
            let img = iter.nth(40).unwrap();
            assert!(img.pixels().any(|p| p[3] == 0));
            assert!(img.pixels().any(|p| p[3] > 0));
            assert_eq!(iter.count(), 39);
        }
        let owner: Arc<str> = "builtin:speed".into();
        assert_eq!(
            preview(&owner, Arc::downgrade(&owner), true)
                .unwrap()
                .0
                .len(),
            1
        );
    }
}
