use super::*;
use rodio::Source;
use std::time::Duration;

// One second of stereo PCM; the right channel alone carries the peak.
fn fixture(path: &Path, level: i16) {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend(32036u32.to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    bytes.extend(8000u32.to_le_bytes());
    bytes.extend(32000u32.to_le_bytes());
    bytes.extend(b"\x04\0\x10\0data");
    bytes.extend(32000u32.to_le_bytes());
    for i in 0..8000 {
        bytes.extend(0i16.to_le_bytes());
        bytes.extend(if i < 4000 { level } else { -level }.to_le_bytes());
    }
    fs::write(path, bytes).unwrap();
}

#[test]
fn waveform_and_clip_are_frame_aligned() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("test.wav");
    fixture(&path, 16384);
    assert_eq!(audio::duration(&path).unwrap(), 1.);
    let peaks = audio::waveform(&path).unwrap();
    assert_eq!(peaks.len(), 8000);
    assert!(peaks.iter().all(|x| (*x - 0.5).abs() < 0.001));
    let mut clip = audio::Clip::new(audio::open(&path).unwrap(), [0.25, 0.75], 1.).unwrap();
    assert_eq!(clip.total_duration(), Some(Duration::from_millis(500)));
    assert!(clip.nth(1).unwrap() > 0.);
    clip.try_seek(Duration::from_millis(300)).unwrap();
    assert!(clip.nth(1).unwrap() < 0.);
    assert_eq!(clip.count(), 3198);
}

#[test]
fn import_deduplicates_without_overwriting() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("test.wav");
    let dir = tmp.path().join("sounds");
    fixture(&source, 1024);
    assert_eq!(import_into(&source, &dir).unwrap(), "test.wav");
    assert_eq!(import_into(&source, &dir).unwrap(), "test.wav");
    fixture(&source, 2048);
    assert_eq!(import_into(&source, &dir).unwrap(), "test 2.wav");
    fs::write(&source, b"bad file").unwrap();
    assert!(import_into(&source, &dir).is_err());
    assert_eq!(sounds(&dir).unwrap().len(), 2);
    for invalid in [
        "../x.wav",
        r"..\x.wav",
        "C:x.wav",
        "x.wav:stream.wav",
        ".x.wav",
        "a.txt",
    ] {
        assert!(!sound_name(invalid));
    }
}

#[test]
fn metadata_survives_reopen_and_preserves_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let files = vec!["a.wav".into(), "b.wav".into()];
    for f in &files {
        fixture(&dir.join(f), 128);
    }
    let mut catalog = Catalog::open(dir, &files).unwrap();
    catalog.rename(&files, "a.wav", "完成").unwrap();
    assert!(catalog.rename(&files, "b.wav", "完成").is_err());
    for times in [[1., 1.], [-1., 0.5], [0.5, 1.01], [f64::NAN, 1.]] {
        assert!(catalog.trim("a.wav", times, 1.).is_err());
    }
    catalog.trim("a.wav", [0.25, 0.5], 1.).unwrap();
    assert_eq!(
        Catalog::playback(dir, "a.wav", 1.).unwrap(),
        Some([0.25, 0.5])
    );
    let mut reopened = Catalog::open(dir, &files).unwrap();
    assert_eq!(reopened.name("a.wav"), "完成");
    reopened.trim("a.wav", [0., 1.], 1.).unwrap();
    assert_eq!(Catalog::playback(dir, "a.wav", 1.).unwrap(), None);
    reopened.remove("a.wav").unwrap();
    assert_eq!(Catalog::open(dir, &files).unwrap().name("a.wav"), "a.wav");
    assert_eq!(sounds(dir).unwrap(), files);
}

#[cfg(target_os = "macos")]
#[test]
fn migrates_attributes_once_and_respects_reset() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("a.wav");
    fixture(&path, 128);
    xattr::set(&path, "net.zouri.snotice.displayName", "旧名字".as_bytes()).unwrap();
    xattr::set(&path, "net.zouri.snotice.clip", b"[0.1,0.8]").unwrap();
    assert_eq!(
        Catalog::playback(dir, "a.wav", 1.).unwrap(),
        Some([0.1, 0.8])
    );
    assert!(!dir.join(".snotice.json").exists());
    let mut catalog = Catalog::open(dir, &["a.wav".into()]).unwrap();
    assert_eq!(catalog.name("a.wav"), "旧名字");
    catalog.trim("a.wav", [0., 1.], 1.).unwrap();
    assert_eq!(Catalog::playback(dir, "a.wav", 1.).unwrap(), None);
}

#[cfg(target_os = "macos")]
#[test]
fn decodes_default_system_aiff_without_opening_device() {
    let file = platform::DEFAULT_TONE.strip_prefix("system:").unwrap();
    let path = platform::system_sounds().unwrap().join(file);
    assert!(audio::duration(&path).unwrap() > 0.);
    assert!(audio::waveform(&path).unwrap().iter().any(|v| *v > 0.));
}
#[test]
fn corrupt_catalog_is_not_overwritten() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join(".snotice.json");
    fs::write(&path, b"{").unwrap();
    assert!(Catalog::open(tmp.path(), &[]).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"{");
}

#[test]
fn oversized_file_never_enters_library() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("huge.wav");
    fs::File::create(&source)
        .unwrap()
        .set_len(LIMIT + 1)
        .unwrap();
    let dest = tmp.path().join("sounds");
    assert!(import_into(&source, &dest).is_err());
    assert!(!dest.exists());
}
