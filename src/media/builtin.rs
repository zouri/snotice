use rodio::buffer::SamplesBuffer;
use snotice_core::tones::Builtin;
use std::{f32::consts::TAU, sync::LazyLock};

const RATE: u32 = 48_000;

// Cache PCM, not playback positions. Each clone gets an independent seek cursor.
pub(super) fn source(tone: Builtin) -> SamplesBuffer {
    static CHIME: LazyLock<SamplesBuffer> =
        LazyLock::new(|| synth(&[(0, 880.), (115, 1318.51)], 450));
    static DROP: LazyLock<SamplesBuffer> =
        LazyLock::new(|| synth(&[(0, 1046.5), (65, 698.46)], 230));
    static RISE: LazyLock<SamplesBuffer> =
        LazyLock::new(|| synth(&[(0, 523.25), (95, 659.25), (190, 783.99)], 320));
    match tone {
        Builtin::Chime => CHIME.clone(),
        Builtin::Drop => DROP.clone(),
        Builtin::Rise => RISE.clone(),
    }
}

fn synth(notes: &[(usize, f32)], decay_ms: usize) -> SamplesBuffer {
    let per_ms = RATE as usize / 1000;
    let frames = decay_ms * per_ms;
    let mut samples = vec![0.; notes.last().unwrap().0 * per_ms + frames];
    for &(start, hz) in notes {
        let offset = start * per_ms;
        for (i, sample) in samples[offset..offset + frames].iter_mut().enumerate() {
            let t = i as f32 / RATE as f32;
            let phase = TAU * hz * t;
            // A short attack and release keep each note click-free.
            let attack = (t / 0.006).min(1.);
            let release = ((frames - 1 - i) as f32 / (per_ms * 15) as f32).min(1.);
            let envelope = attack * release * (-5. * i as f32 / frames as f32).exp();
            *sample += 0.45 * envelope * (phase.sin() + 0.14 * (2. * phase).sin());
        }
    }
    SamplesBuffer::new(1, RATE, samples)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source;
    #[test]
    fn builtin_tones_are_bounded_and_independently_seekable() {
        for tone in Builtin::ALL {
            let mut a = source(tone);
            let length = a.total_duration().unwrap();
            let pcm: Vec<_> = a.clone().collect();
            assert_eq!(pcm[0], 0.);
            assert_eq!(pcm.last(), Some(&0.));
            assert!(pcm.iter().all(|s| s.abs() < 1.));
            assert!(pcm.iter().any(|s| s.abs() > 0.2));
            assert!((0.2..0.8).contains(&length.as_secs_f64()));
            a.try_seek(length / 2).unwrap();
            assert!(a.count() < pcm.len());
            assert_eq!(source(tone).count(), pcm.len());
        }
    }
}
