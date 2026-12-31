use super::{Catalog, root, sound_name};
use rodio::{Decoder, OutputStreamBuilder, Sink, Source, source::SeekError};
use std::{
    fs::File,
    io::BufReader,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

type Audio = Decoder<BufReader<File>>;
pub(super) fn open(path: &Path) -> Result<Audio, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    Decoder::try_from(file).map_err(|_| "无法解码此音频文件".into())
}

pub(super) fn duration(path: &Path) -> Result<f64, String> {
    let audio = open(path)?;
    let rate = audio.sample_rate() as f64 * audio.channels() as f64;
    let duration = audio
        .total_duration()
        .map(|d| d.as_secs_f64())
        .unwrap_or_else(|| audio.count() as f64 / rate);
    if !duration.is_finite() || duration <= 0. || rate == 0. || duration * rate >= u64::MAX as f64 {
        return Err("无法读取音频时长".into());
    }
    Ok(duration)
}

pub(super) fn waveform(path: &Path) -> Result<Vec<f32>, String> {
    let seconds = duration(path)?;
    let audio = open(path)?;
    let channels = audio.channels() as usize;
    let frames = (seconds * audio.sample_rate() as f64).round() as usize;
    // 512 peaks per viewport at maximum 32x zoom; no full PCM buffer.
    let bins = frames.clamp(1, 512 * 32);
    let mut peaks = vec![0f32; bins];
    for (i, sample) in audio.enumerate() {
        let bin = (i / channels * bins / frames.max(1)).min(bins - 1);
        if sample.is_finite() {
            peaks[bin] = peaks[bin].max(sample.abs().min(1.));
        }
    }
    Ok(peaks)
}

// Rodio's skip_duration/take_duration forward absolute seeks to the file.
// The editor seeks relative to the selected interval, including after scrubbing.
pub(super) struct Clip {
    source: Audio,
    start: Duration,
    length: Duration,
    remaining: u64,
}
impl Clip {
    pub(super) fn new(
        source: Audio,
        [start, end]: [f64; 2],
        duration: f64,
    ) -> Result<Self, String> {
        if !(0. <= start && start < end && end <= duration) {
            return Err("请检查裁剪起止时间".into());
        }
        let mut clip = Self {
            source,
            start: Duration::from_secs_f64(start),
            length: Duration::from_secs_f64(end - start),
            remaining: 0,
        };
        if start > 0. {
            clip.source
                .try_seek(clip.start)
                .map_err(|e| e.to_string())?;
        }
        clip.remaining = clip.samples(clip.length);
        Ok(clip)
    }
    fn samples(&self, d: Duration) -> u64 {
        (d.as_secs_f64() * self.sample_rate() as f64).round() as u64 * self.channels() as u64
    }
}
impl Iterator for Clip {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        self.remaining = self.remaining.checked_sub(1)?;
        self.source.next()
    }
}
impl Source for Clip {
    fn current_span_len(&self) -> Option<usize> {
        self.source
            .current_span_len()
            .map(|n| n.min(self.remaining as usize))
    }
    fn channels(&self) -> u16 {
        self.source.channels()
    }
    fn sample_rate(&self) -> u32 {
        self.source.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        Some(self.length)
    }
    fn try_seek(&mut self, offset: Duration) -> Result<(), SeekError> {
        let offset = offset.min(self.length);
        self.source.try_seek(self.start + offset)?;
        self.remaining = self.samples(self.length - offset);
        Ok(())
    }
}

static PREVIEW: Mutex<Option<Arc<Sink>>> = Mutex::new(None);
static NOTICE: Mutex<Option<Arc<Sink>>> = Mutex::new(None);
pub fn stop_tone() {
    if let Some(sink) = PREVIEW.lock().unwrap().take() {
        sink.stop();
    }
}
pub fn stop_all() {
    stop_tone();
    if let Some(sink) = NOTICE.lock().unwrap().take() {
        sink.stop();
    }
}
pub fn tone_position(seconds: f64) -> f64 {
    let Some(sink) = PREVIEW.lock().unwrap().clone() else {
        return -1.;
    };
    if sink.empty() {
        return -1.;
    }
    if seconds >= 0.
        && let Ok(pos) = Duration::try_from_secs_f64(seconds)
        && sink.try_seek(pos).is_err()
    {
        return -1.;
    }
    sink.get_pos().as_secs_f64()
}

pub fn play(
    id: &str,
    volume: f64,
    preview: bool,
    selection: Option<[f64; 2]>,
) -> Result<f64, String> {
    let (kind, file) = id.split_once(':').ok_or("提示音无效")?;
    let dir = match kind {
        "system" => crate::platform::system_sounds()?,
        "custom" => root("Sounds")?,
        _ => return Err("提示音无效".into()),
    };
    let path = dir.join(file);
    if !sound_name(file) || !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("提示音不存在".into());
    }
    let channel = if preview { &PREVIEW } else { &NOTICE };
    let mut active = channel.lock().unwrap();
    let duration = duration(&path)?;
    let range = match selection {
        Some(times) => times,
        None if kind == "custom" => {
            Catalog::playback(&dir, file, duration)?.unwrap_or([0., duration])
        }
        None => [0., duration],
    };
    let clip = Clip::new(open(&path)?, range, duration)?;
    let length = clip.length.as_secs_f64();
    let (tx, rx) = std::sync::mpsc::sync_channel(0);
    // Keep the device stream on its owning thread. Only one sink per channel.
    std::thread::spawn(move || {
        let Ok(mut stream) = OutputStreamBuilder::open_default_stream() else {
            return;
        };
        stream.log_on_drop(false);
        let sink = Sink::connect_new(stream.mixer());
        sink.pause();
        sink.set_volume(volume.clamp(0., 1.) as f32);
        sink.append(clip);
        let sink = Arc::new(sink);
        if tx.send(sink.clone()).is_ok() {
            sink.sleep_until_end();
        }
    });
    let sink = rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "无法打开音频设备")?;
    if let Some(old) = active.replace(sink.clone()) {
        old.stop();
    }
    sink.play();
    Ok(length)
}
