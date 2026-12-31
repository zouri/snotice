use gpui::*;
use serde_json::Value;
use snotice_core::effects::{Channel, Timeline, pulse};
use std::time::{Duration, Instant};

pub(super) struct Layer {
    pub start: Instant,
    pub timeline: Timeline,
    effect: Effect,
}
enum Effect {
    Movie(super::movie::Movie),
    Flash(Hsla),
    Edge(Edge),
    Barrage(Box<Barrage>),
}

fn number(data: &Value, key: &str, fallback: f32) -> f32 {
    data[key].as_f64().map_or(fallback, |n| n as f32)
}
fn color(value: &Value, default: u32) -> Hsla {
    let name = value.as_str().unwrap_or("").trim().to_lowercase();
    let hex = match name.as_str() {
        "" => default,
        "white" => 0xffffff,
        "black" => 0,
        "blue" => 0xff,
        "green" => 0x00ff00,
        "yellow" => 0xffff00,
        "grey" | "gray" => 0x808080,
        "orange" => 0xff8000,
        "purple" => 0x800080,
        "pink" => 0xff2d55,
        "cyan" => 0xffff,
        s => s
            .strip_prefix('#')
            .filter(|s| s.len() == 6)
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .unwrap_or(0xff0000),
    };
    rgb(hex).into()
}

impl Layer {
    pub fn new(
        data: &Value,
        size: Size<Pixels>,
        reduced: bool,
        w: &Window,
    ) -> std::result::Result<Self, String> {
        let mut distance = f32::from(size.width);
        let tint = color(&data["flashColor"], 0x19dfc0);
        let effect = match data["category"].as_str() {
            Some("flash_full") => {
                Effect::Flash(tint.opacity(number(data, "fillOpacity", 0.8).clamp(0., 1.)))
            }
            Some("flash_edge") => Effect::Edge(Edge {
                color: tint.opacity(number(data, "edgeOpacity", 1.).clamp(0., 1.)),
                style: data["edgeStyle"].as_str().unwrap_or("sweep").to_owned(),
                width: number(data, "edgeWidth", 6.).clamp(2., 48.),
                trail: number(data, "edgeTrail", 20.).clamp(5., 50.) / 100.,
            }),
            Some("animation") if !reduced => Effect::Movie(super::movie::Movie::new(data)?),
            Some("barrage" | "animation") => {
                let line = Barrage::new(data, size, reduced, w);
                distance += line.width;
                Effect::Barrage(Box::new(line))
            }
            _ => return Err("不支持的屏幕效果".into()),
        };
        let timeline = Timeline::new(data, distance as f64, reduced).ok_or("无效的显示时间")?;
        Ok(Self {
            effect,
            timeline,
            start: Instant::now(),
        })
    }
    pub fn release(&self, w: &mut Window) {
        if let Effect::Movie(m) = &self.effect {
            m.release(w)
        }
    }
    pub fn end(&self) -> Instant {
        self.start + Duration::from_secs_f64(self.timeline.lifetime)
    }
    pub fn paint(&self, b: Bounds<Pixels>, phase: f32, w: &mut Window, cx: &mut App) {
        if self.timeline.reduced && matches!(self.timeline.channel, Channel::Fill | Channel::Edge) {
            let mut c = match &self.effect {
                Effect::Edge(edge) => edge.color,
                Effect::Flash(c) => *c,
                _ => return,
            };
            c.a = 0.85;
            let area = if self.timeline.channel == Channel::Edge {
                b.inset(px(5.))
            } else {
                b
            };
            w.paint_quad(outline(area, c, BorderStyle::Solid).border_widths(px(4.)));
            return;
        }
        match &self.effect {
            Effect::Flash(tint) => w.paint_quad(fill(b, tint.opacity(pulse(phase)))),
            Effect::Edge(edge) => edge.paint(b, phase, w),
            Effect::Movie(movie) => {
                if let Some(i) = self
                    .timeline
                    .movie_frame(self.start.elapsed().as_secs_f64())
                {
                    movie.paint(i, b, w)
                }
            }
            Effect::Barrage(line) => line.paint(b, phase, w, cx),
        }
    }
}

struct Barrage {
    line: ShapedLine,
    stroke: Option<(ShapedLine, f32)>,
    background: Hsla,
    width: f32,
    height: f32,
    top: f32,
    spacing: f32,
    rows: u32,
}
impl Barrage {
    fn new(data: &Value, size: Size<Pixels>, reduced: bool, w: &Window) -> Self {
        let mut text = data["message"]
            .as_str()
            .unwrap_or_default()
            .lines()
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() {
            text = data["title"].as_str().unwrap_or("SNotice").into();
        }
        let mut font = w.text_style().font();
        let mut fs = number(data, "barrageFontSize", 30.).clamp(1., 180.);
        let mut ink = color(&data["barrageColor"], 0xffdd75);
        let mut bg = color(&data["barrageBackground"], 0x10212e);
        let opacity = number(data, "barrageOpacity", 1.).clamp(0., 1.);
        let mut stroke = number(data, "strokeWidth", 0.).clamp(0., 4.);
        let mut rows = data["barrageRepeat"].as_u64().unwrap_or(1).clamp(1, 8) as u32;
        let limit = if reduced {
            fs = 17.;
            rows = 1;
            stroke = 0.;
            ink = white();
            bg = hsla(0., 0., 0.1, 0.94);
            (f32::from(size.width) - 80.).clamp(40., 440.)
        } else {
            if let Some(family) = data["fontFamily"].as_str().filter(|s| !s.is_empty()) {
                font.family = family.to_owned().into();
            }
            ink = ink.opacity(opacity);
            let bg_alpha = number(data, "backgroundOpacity", 0.93).clamp(0., 1.);
            bg = bg.opacity(if data["backgroundOpacity"].is_null() {
                bg_alpha * opacity
            } else {
                bg_alpha
            });
            4096.
        };
        font.weight = FontWeight(if reduced {
            500.
        } else {
            match data["fontWeight"].as_str() {
                Some("ultraLight") => 200.,
                Some("light") => 300.,
                Some("regular") => 400.,
                Some("medium") => 500.,
                Some("semibold") => 600.,
                Some("black") => 900.,
                _ => 700.,
            }
        });
        let shape = |text: &str, color| {
            w.text_system().shape_line(
                text.to_owned().into(),
                px(fs),
                &[TextRun {
                    len: text.len(),
                    font: font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            )
        };
        let mut line = shape(&text, ink);
        if line.width > px(limit) {
            text.truncate(line.index_for_x(px((limit - fs).max(0.))).unwrap_or(0));
            text.push('…');
            line = shape(&text, ink);
        }
        let width = f32::from(line.width).max(40.) + 40. + 2. * stroke;
        let height = f32::from(line.ascent + line.descent).ceil() + 16. + 2. * stroke;
        let h = f32::from(size.height);
        let spacing = (fs * 1.5 + 24.).ceil().max(72.).min(h / rows as f32);
        let free = (h - spacing * rows as f32).max(0.);
        let top = if reduced {
            32.
        } else {
            match data["barrageLane"].as_str() {
                Some("middle") => free / 2.,
                Some("bottom") => (free - 40.).max(0.),
                _ => (number(data, "laneFraction", 0.19) * h).clamp(0., free),
            }
        };
        let stroke = (stroke > 0.).then(|| {
            (
                shape(&text, color(&data["strokeColor"], 0).opacity(opacity)),
                stroke,
            )
        });
        Self {
            line,
            stroke,
            background: bg,
            width,
            height,
            top,
            spacing,
            rows,
        }
    }
    fn paint(&self, b: Bounds<Pixels>, phase: f32, w: &mut Window, cx: &mut App) {
        let screen = f32::from(b.size.width);
        let x = screen - (screen + self.width) * phase;
        for row in 0..self.rows {
            let y = self.top + self.spacing * row as f32;
            let origin = b.origin + point(px(x), px(y));
            let bounds = Bounds::new(origin, size(px(self.width), px(self.height)));
            if self.background.a > 0. {
                w.paint_quad(quad(
                    bounds,
                    px(12.),
                    self.background,
                    px(1.),
                    white().opacity(self.background.a * 0.2),
                    BorderStyle::Solid,
                ));
            }
            let pos = origin + point((bounds.size.width - self.line.width) / 2., px(0.));
            if let Some((line, radius)) = &self.stroke {
                for step in 0..8 {
                    let a = std::f32::consts::TAU * step as f32 / 8.;
                    let offset = point(px(radius * a.cos()), px(radius * a.sin()));
                    let _ = line.paint(pos + offset, bounds.size.height, w, cx);
                }
            }
            let _ = self.line.paint(pos, bounds.size.height, w, cx);
        }
    }
}

struct Edge {
    color: Hsla,
    width: f32,
    trail: f32,
    style: String,
}

impl Edge {
    fn paint(&self, b: Bounds<Pixels>, t: f32, w: &mut Window) {
        let width = self.width;
        let bounds = b.inset(px(width / 2. + 3.));
        let radius = (width * 2.4)
            .max(16.)
            .min(f32::from(bounds.size.height.min(bounds.size.width)) / 2.);
        if radius <= 0. {
            return;
        }
        let rect = |alpha: f32, thickness: f32| {
            outline(bounds, self.color.opacity(alpha), BorderStyle::Solid)
                .corner_radii(px(radius))
                .border_widths(px(thickness))
        };
        if self.style == "pulse" {
            let p = 0.5 - 0.5 * (t * std::f32::consts::TAU).cos();
            w.paint_quad(rect(0.12, width * (1.5 + p)));
            w.paint_quad(rect(0.28 + 0.72 * p, width * (0.75 + 0.45 * p)));
            return;
        }
        let track = Track::new(bounds, radius);
        let mut segment = |start: f32, len: f32, tint: Hsla| {
            if len <= 0. {
                return;
            }
            let mut path = PathBuilder::stroke(px(width));
            path.move_to(track.at(start));
            let steps = ((len * track.length / 8.).ceil() as usize).max(1);
            for i in 1..=steps {
                path.line_to(track.at(start + len * i as f32 / steps as f32));
            }
            if let Ok(path) = path.build() {
                w.paint_path(path, tint);
            }
        };
        match self.style.as_str() {
            "rainbow" => {
                for i in 0..96 {
                    let pos = i as f32 / 96.;
                    segment(
                        pos,
                        1. / 96.,
                        hsla((pos + t).fract(), 0.94, 0.59, self.color.a),
                    );
                }
            }
            "dash" => {
                let n = (track.length / (width * 5.).max(28.))
                    .round()
                    .clamp(8., 160.);
                for i in 0..n as usize {
                    segment((i as f32 + t * 6.) / n, 0.58 / n, self.color);
                }
            }
            "corner" => {
                let span = (0.025 + 0.055 * (std::f32::consts::PI * t).sin())
                    .min(track.shortest / track.length * 0.45);
                for corner in track.corners() {
                    segment(corner - span, 2. * span, self.color);
                }
            }
            _ => {
                for reverse in [false, true] {
                    if reverse && self.style != "dual" {
                        break;
                    }
                    for i in 0..32 {
                        let d = self.trail / 32.;
                        let head = if reverse {
                            0.5 - t + i as f32 * d
                        } else {
                            t + self.trail - (i + 1) as f32 * d
                        };
                        let mut c = self.color.opacity(1. - i as f32 / 32.);
                        if reverse || i == 0 {
                            c.l += (1. - c.l) * 0.35;
                        }
                        segment(head, d, c);
                    }
                }
            }
        }
    }
}

// Clockwise arc-length parametrization keeps the sweep speed constant at corners.
struct Track {
    origin: Point<Pixels>,
    x: f32,
    y: f32,
    r: f32,
    arc: f32,
    length: f32,
    shortest: f32,
}
impl Track {
    fn new(b: Bounds<Pixels>, r: f32) -> Self {
        let x = f32::from(b.size.width) - 2. * r;
        let y = f32::from(b.size.height) - 2. * r;
        let arc = r * std::f32::consts::FRAC_PI_2;
        Self {
            origin: b.origin + point(px(r), px(r)),
            x,
            y,
            r,
            arc,
            length: 2. * (x + y + 2. * arc),
            shortest: x.min(y) + arc,
        }
    }
    fn corners(&self) -> [f32; 4] {
        let a = self.arc / 2. / self.length;
        let b = self.x / self.length + a;
        [1. - a, b, 0.5 - a, b + 0.5]
    }
    fn at(&self, phase: f32) -> Point<Pixels> {
        let mut d = phase.rem_euclid(1.) * self.length;
        let (x, y, r) = (self.x, self.y, self.r);
        for (i, (cx, cy, len, dx, dy)) in [
            (x, 0., x, 1., 0.),
            (x, y, y, 0., 1.),
            (0., y, x, -1., 0.),
            (0., 0., y, 0., -1.),
        ]
        .into_iter()
        .enumerate()
        {
            if d <= len {
                return self.origin
                    + point(
                        px(cx - (len - d) * dx + dy * r),
                        px(cy - (len - d) * dy - dx * r),
                    );
            }
            d -= len;
            if d <= self.arc {
                let theta = (i as f32 - 1.) * std::f32::consts::FRAC_PI_2 + d / r;
                return self.origin + point(px(cx + r * theta.cos()), px(cy + r * theta.sin()));
            }
            d -= self.arc;
        }
        self.origin - point(px(0.), px(r))
    }
}
