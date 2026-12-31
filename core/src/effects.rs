//! Display-independent timing. All durations here are seconds, not milliseconds.
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Fill,
    Edge,
    Barrage,
    Movie,
}

#[derive(Clone, Copy, Debug)]
pub struct Timeline {
    pub channel: Channel,
    pub reduced: bool,
    pub lifetime: f64,
    cycle: f64,
    offset: f64,
    movie_duration: f64,
}

impl Timeline {
    pub fn new(data: &Value, distance: f64, reduced: bool) -> Option<Self> {
        let channel = match data["category"].as_str()? {
            "flash_full" => Channel::Fill,
            "flash_edge" => Channel::Edge,
            "barrage" => Channel::Barrage,
            "animation" => Channel::Movie,
            _ => return None,
        };
        if channel == Channel::Movie {
            let repeat = data["animationRepeat"].as_u64().unwrap_or(1).clamp(1, 10) as f64;
            let pass = 400.
                / data["animationSpeed"]
                    .as_f64()
                    .unwrap_or(100.)
                    .clamp(50., 200.);
            let gap = data["animationInterval"]
                .as_f64()
                .unwrap_or(0.)
                .clamp(0., 10.);
            let lifetime = if reduced {
                4.
            } else {
                pass * repeat + gap * (repeat - 1.)
            };
            return Some(Self {
                channel,
                reduced,
                lifetime,
                cycle: pass + gap,
                offset: 0.,
                movie_duration: pass,
            });
        }
        let key = if channel == Channel::Barrage {
            "barrageDuration"
        } else {
            "flashDuration"
        };
        let seconds = (data[key].as_f64()? / 1000.).clamp(0.001, 300.);
        let mut lifetime = seconds;
        let mut offset = 0.;
        let cycle = if reduced {
            lifetime = if channel == Channel::Barrage {
                seconds.clamp(4., 8.)
            } else {
                seconds.clamp(1., 5.)
            };
            lifetime
        } else {
            match channel {
                Channel::Movie => unreachable!(),
                Channel::Fill => data["fillFrequency"]
                    .as_f64()
                    .map(|hz| 1. / hz.clamp(0.5, 2.5))
                    .unwrap_or_else(|| seconds / (seconds * 1.5).round().max(1.)),
                Channel::Edge => {
                    let base = seconds.max(0.5);
                    lifetime = (base
                        * data["edgeRepeat"].as_u64().unwrap_or(2).clamp(1, 100) as f64)
                        .min(300.);
                    data["edgeSpeed"]
                        .as_f64()
                        .map_or(base, |speed| 200. / speed.clamp(25., 400.))
                }
                Channel::Barrage => {
                    if let Some(travel) = data["travelSeconds"].as_f64() {
                        offset = ((travel - seconds) / 2.).max(0.);
                        travel
                    } else {
                        let speed = data["barrageSpeed"].as_f64().unwrap_or(f64::INFINITY);
                        lifetime = seconds.max(distance / speed).min(300.);
                        lifetime
                    }
                }
            }
        };
        (cycle > 0. && cycle.is_finite()).then_some(Self {
            channel,
            reduced,
            lifetime,
            cycle,
            offset,
            movie_duration: 0.,
        })
    }

    pub fn movie_frame(&self, elapsed: f64) -> Option<usize> {
        if self.channel != Channel::Movie
            || self.reduced
            || !(0.0..self.lifetime).contains(&elapsed)
        {
            return None;
        }
        let pass = self.movie_duration;
        let t = elapsed % self.cycle;
        (t < pass).then(|| {
            (elapsed / self.cycle).floor() as usize * 80 + ((t / pass * 80.) as usize).min(79)
        })
    }

    pub fn phase(&self, elapsed: f64) -> Option<f32> {
        if !(0.0..self.lifetime).contains(&elapsed) {
            return None;
        }
        if self.reduced {
            return Some(0.5);
        }
        Some(((elapsed + self.offset) / self.cycle).fract() as f32)
    }
}

pub fn pulse(phase: f32) -> f32 {
    let t = if phase < 0.3 {
        phase / 0.3
    } else {
        (0.85 - phase) / 0.55
    }
    .clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn movie_gap_and_end() {
        let t=Timeline::new(&json!({"category":"animation","animationSpeed":200,"animationRepeat":2,"animationInterval":1}),0.,false).unwrap();
        assert_eq!(t.movie_frame(1.), Some(40));
        assert_eq!(t.movie_frame(2.), None);
        assert_eq!(t.movie_frame(3.), Some(80));
        assert_eq!(t.movie_frame(5.), None);
    }
    #[test]
    fn edge_duration_and_cycle_are_independent() {
        let data =
            json!({"category":"flash_edge","edgeRepeat":3,"edgeSpeed":200,"flashDuration":1500});
        let t = Timeline::new(&data, 0., false).unwrap();
        assert_eq!(t.phase(4.25), Some(0.25));
        assert_eq!(t.phase(4.5), None);
        assert_eq!(Timeline::new(&data, 0., true).unwrap().lifetime, 1.5);
    }
    #[test]
    fn short_barrage_is_centered_and_direct_speed_extends_lifetime() {
        let mut data = json!({"category":"barrage","barrageDuration":1000,"travelSeconds":6});
        let t = Timeline::new(&data, 800., false).unwrap();
        assert_eq!(t.phase(0.5), Some(0.5));
        assert_eq!(t.phase(1.), None);
        data["travelSeconds"] = Value::Null;
        data["barrageSpeed"] = json!(100);
        assert_eq!(Timeline::new(&data, 800., false).unwrap().lifetime, 8.);
        let static_text = Timeline::new(&data, 800., true).unwrap();
        assert_eq!(static_text.phase(0.), static_text.phase(3.9));
        assert_eq!(static_text.phase(4.), None);
    }
    #[test]
    fn flash_has_dark_interval_and_a_hard_deadline() {
        let data = json!({"category":"flash_full","flashDuration":2000,"fillFrequency":2});
        let t = Timeline::new(&data, 0., false).unwrap();
        assert_eq!(pulse(t.phase(0.15).unwrap()), 1.);
        assert_eq!(pulse(t.phase(0.45).unwrap()), 0.);
        assert_eq!(t.phase(2.), None);
    }
}
