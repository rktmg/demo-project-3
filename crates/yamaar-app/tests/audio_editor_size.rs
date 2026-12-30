//! #3 (part): the Audio Editor refuses a file it could not hold in memory, with a message, before decoding anything.
use yamaar_app::assets::{check_editable_size, AUDIO_EDITOR_MAX_BYTES};
use yamaar_media::{wav, AudioBuffer, SampleFormat};

/// A WAV whose header declares `frames` stereo 16-bit frames; the file is sparse (no disk is used for the missing data).
fn sparse_wav(name: &str, frames: u64) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("yamaar-ae-size-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let one = wav::write(&AudioBuffer::new(48_000, 2, 1), SampleFormat::Pcm16, None).unwrap();
    let data_at = one.windows(4).position(|w| w == b"data").unwrap();
    let mut bytes = one[..data_at + 8].to_vec();
    let data_len = (frames * 4) as u32;
    bytes[data_at + 4..data_at + 8].copy_from_slice(&data_len.to_le_bytes());
    let riff = (bytes.len() as u32 - 8).saturating_add(data_len);
    bytes[4..8].copy_from_slice(&riff.to_le_bytes());
    std::fs::write(&path, &bytes).unwrap();
    let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    f.set_len(bytes.len() as u64 + u64::from(data_len)).unwrap();
    path
}

#[test]
fn a_file_too_long_for_memory_is_refused_with_a_message_and_a_normal_one_is_not() {
    let frames_limit = (AUDIO_EDITOR_MAX_BYTES / 8) as u64;
    let long = sparse_wav("long.wav", frames_limit + 48_000);
    let err = check_editable_size(&long).unwrap_err();
    assert!(err.contains("too long to edit"), "{err}");
    assert!(err.contains("still plays"), "{err}");
    let ok = sparse_wav("ok.wav", frames_limit / 2);
    assert!(check_editable_size(&ok).is_ok());
    let _ = std::fs::remove_dir_all(long.parent().unwrap());
}
