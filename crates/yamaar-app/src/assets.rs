//! Loading a project's audio assets from disk (WAV and AIFF only in this build).

use std::path::{Path, PathBuf};
use yamaar_engine::MemorySources;
use yamaar_model::Project;

#[derive(Debug, Default)]
pub struct AssetReport {
    pub loaded: usize,
    pub problems: Vec<String>,
}

fn candidates(
    project_dir: &Path,
    assets_dir: Option<&Path>,
    a: &yamaar_model::Asset,
) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if !a.relative_path.is_empty() {
        v.push(project_dir.join(&a.relative_path));
    }
    if !a.path.is_empty() {
        v.push(PathBuf::from(&a.path));
    }
    if let Some(dir) = assets_dir {
        for p in [&a.path, &a.relative_path] {
            if let Some(name) = Path::new(p.as_str()).file_name() {
                v.push(dir.join(name));
            }
        }
    }
    v
}

/// Read every asset the project's clips use. Missing / unsupported files are reported, never silently skipped.
pub fn load_assets(
    project: &Project,
    project_dir: &Path,
    assets_dir: Option<&Path>,
) -> (MemorySources, AssetReport) {
    let mut srcs = MemorySources::new();
    let mut rep = AssetReport::default();
    let sample_assets = yamaar_model::assets::sample_channel_assets(project);
    for a in &project.assets {
        // what the project plays: a clip's file, or a sample channel's (ADR-0016: no clip uses that one)
        if !project.clips.iter().any(|c| c.asset_id == a.id) && !sample_assets.contains(&a.id) {
            continue;
        }
        let mut done = false;
        for p in candidates(project_dir, assets_dir, a) {
            let Ok(bytes) = std::fs::read(&p) else {
                continue;
            };
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let r = match ext.as_str() {
                "wav" | "wave" => yamaar_media::wav::read(&bytes),
                "aif" | "aiff" => yamaar_media::aiff::read(&bytes),
                "flac" => yamaar_media::flac::read(&bytes),
                "ogg" | "oga" => yamaar_media::vorbis::read(&bytes),
                "mp3" => yamaar_media::mp3::read(&bytes),
                "aac" | "m4a" | "mp4" => yamaar_media::aac::read(&bytes),
                "au" | "snd" => yamaar_media::au::read(&bytes),
                "caf" => yamaar_media::caf::read(&bytes),
                other => {
                    rep.problems.push(format!(
                        "asset {}: .{other} files cannot be decoded yet (WAV, AIFF, FLAC, Ogg Vorbis, MP3, AAC, ALAC, AU and CAF only): {}",
                        a.id,
                        p.display()
                    ));
                    done = true;
                    break;
                }
            };
            match r {
                Ok(buf) => {
                    srcs.insert(&a.id, buf);
                    rep.loaded += 1;
                }
                Err(e) => rep
                    .problems
                    .push(format!("asset {}: {}: {e}", a.id, p.display())),
            }
            done = true;
            break;
        }
        if !done {
            rep.problems.push(format!(
                "asset {}: file not found (tried the project folder, the stored path and --assets)",
                a.id
            ));
        }
    }
    (srcs, rep)
}

/// What a project asset records about an audio file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioInfo {
    pub sample_rate: u32,
    pub frames: usize,
    pub channels: usize,
}

/// Identity of a file for the metadata cache: its canonical path, byte length and modification time. An edited or replaced
/// file therefore has a different key and is read again; a renamed copy of the same bytes is not.
type InfoKey = (PathBuf, u64, Option<std::time::SystemTime>);

fn info_key(path: &Path) -> Option<InfoKey> {
    let md = std::fs::metadata(path).ok()?;
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Some((full, md.len(), md.modified().ok()))
}

/// The answers [`audio_info`] has already worked out, and which files a background probe is busy with.
struct InfoCache {
    done: std::collections::HashMap<InfoKey, Result<AudioInfo, String>>,
    busy: std::collections::HashSet<InfoKey>,
}

fn info_cache() -> &'static std::sync::Mutex<InfoCache> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<InfoCache>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        std::sync::Mutex::new(InfoCache {
            done: std::collections::HashMap::new(),
            busy: std::collections::HashSet::new(),
        })
    })
}

/// How many answers the metadata cache keeps (a browsing session touches far fewer; the bound only stops a very long
/// session from growing without end).
const INFO_CACHE_MAX: usize = 4096;

/// The cached answer for `path`, when it has one.
fn cached_info(key: &InfoKey) -> Option<Result<AudioInfo, String>> {
    info_cache().lock().ok()?.done.get(key).cloned()
}

fn remember_info(key: InfoKey, r: &Result<AudioInfo, String>) {
    if let Ok(mut c) = info_cache().lock() {
        if c.done.len() >= INFO_CACHE_MAX {
            c.done.clear();
        }
        c.done.insert(key, r.clone());
    }
}

/// Works out the audio metadata of `path` on a background thread, so the answer is already cached when the interface
/// asks for it (a drag of a compressed file that must be decoded before its length is known). Does nothing when the
/// answer is cached or another probe is already running for the same file, so one file is never decoded twice at once.
/// Never blocks the caller and never reports anything: a failure is simply cached as the refusal the placement shows.
pub fn prewarm_audio_info(path: &Path) {
    let Some(key) = info_key(path) else {
        return;
    };
    {
        let Ok(mut c) = info_cache().lock() else {
            return;
        };
        if c.done.contains_key(&key) || !c.busy.insert(key.clone()) {
            return;
        }
    }
    let p = path.to_path_buf();
    let k = key.clone();
    std::thread::Builder::new()
        .name("yamaar-audio-probe".into())
        .spawn(move || {
            let r = audio_info_uncached(&p);
            remember_info(k.clone(), &r);
            if let Ok(mut c) = info_cache().lock() {
                c.busy.remove(&k);
            }
        })
        .map_or_else(
            |_| {
                if let Ok(mut c) = info_cache().lock() {
                    c.busy.remove(&key);
                }
            },
            |_| (),
        );
}

/// True while a background probe of `path` is running (the interface shows "preparing" for it).
pub fn audio_info_pending(path: &Path) -> bool {
    info_key(path).is_some_and(|k| {
        info_cache()
            .lock()
            .ok()
            .is_some_and(|c| c.busy.contains(&k) && !c.done.contains_key(&k))
    })
}

/// True when the metadata of `path` is already known, so asking for it costs nothing.
pub fn audio_info_ready(path: &Path) -> bool {
    info_key(path).is_some_and(|k| cached_info(&k).is_some())
}

/// Forgets every cached answer. Test support: a test that rewrites a file in place within the same second would
/// otherwise see the old answer.
#[doc(hidden)]
pub fn clear_audio_info_cache() {
    if let Ok(mut c) = info_cache().lock() {
        c.done.clear();
    }
}

/// Rate, length and channel count of `path`. A linear PCM file is not decoded (its header is read, so importing an hour of
/// audio costs nothing). A compressed or otherwise un-streamable file is decoded once: a long one is left as a decoded cache
/// file on disk (see [`decoded_cache`]), so asking again reads only that file's header.
///
/// The answer is remembered for the file's exact bytes (path, length, modification time), because one placement asks for it
/// several times (the refusal check, the clip's length, the project asset) and a file short enough to need no decoded cache
/// would otherwise be decoded again every time. [`prewarm_audio_info`] fills the same cache from a background thread.
pub fn audio_info(path: &Path) -> Result<AudioInfo, String> {
    let key = info_key(path);
    if let Some(k) = &key {
        if let Some(r) = cached_info(k) {
            return r;
        }
    }
    let r = audio_info_uncached(path);
    if let Some(k) = key {
        remember_info(k, &r);
    }
    r
}

fn audio_info_uncached(path: &Path) -> Result<AudioInfo, String> {
    if is_streamable_ext(path) {
        if let Ok(r) = yamaar_media::pcm_file::PcmFileReader::open(path) {
            return Ok(AudioInfo {
                sample_rate: r.sample_rate(),
                frames: r.frames(),
                channels: r.channels(),
            });
        }
        // an unusable header falls through to the full decoder, which reports the real reason
    }
    match decode_or_cache(path)? {
        Decoded::Cached(cache) => {
            let r =
                yamaar_media::pcm_file::PcmFileReader::open(&cache).map_err(|e| e.to_string())?;
            Ok(AudioInfo {
                sample_rate: r.sample_rate(),
                frames: r.frames(),
                channels: r.channels(),
            })
        }
        Decoded::Memory(b) => Ok(AudioInfo {
            sample_rate: b.sample_rate,
            frames: b.channels.first().map_or(0, |c| c.len()),
            channels: b.channels.len(),
        }),
    }
}

/// The result of decoding a file that cannot be streamed as it is.
enum Decoded {
    /// A short file: the decoded audio.
    Memory(yamaar_media::AudioBuffer),
    /// A long file: the decoded audio was written to this float WAV (the engine streams that).
    Cached(PathBuf),
}

/// Folder of the decoded caches of long compressed files.
fn cache_dir() -> PathBuf {
    std::env::temp_dir().join("yamaar-decoded-cache")
}

/// Cache file name of `path`: a hash of its full path, size and modification time, so a changed or replaced file never reads
/// a stale cache.
fn cache_file_of(path: &Path) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let md = std::fs::metadata(path).ok()?;
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut h = std::collections::hash_map::DefaultHasher::new();
    full.hash(&mut h);
    md.len().hash(&mut h);
    md.modified().ok()?.hash(&mut h);
    Some(cache_dir().join(format!("{:016x}.wav", h.finish())))
}

/// Drops caches that were not touched for two weeks (called when a new one is written).
fn trim_cache() {
    let Ok(rd) = std::fs::read_dir(cache_dir()) else {
        return;
    };
    let limit = std::time::Duration::from_secs(14 * 24 * 3600);
    for e in rd.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > limit);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Decodes `path` once. A file longer than [`yamaar_engine::STREAM_THRESHOLD_FRAMES`] frames is written to a float WAV in the
/// cache folder and dropped from memory, so playing it streams from disk like any long WAV and later loads of the same file
/// skip the decoder. The cache is written under a temporary name and renamed, so two processes never see a half-written one.
fn decode_or_cache(path: &Path) -> Result<Decoded, String> {
    let cache = cache_file_of(path);
    if let Some(c) = &cache {
        if yamaar_engine::StreamAsset::probe(c).is_ok() {
            // refresh its age so a cache in use is not trimmed
            let _ = std::fs::File::options()
                .append(true)
                .open(c)
                .and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(Decoded::Cached(c.clone()));
        }
    }
    let buf = read_audio(path)?;
    let frames = buf.channels.first().map_or(0, |c| c.len());
    if frames <= yamaar_engine::STREAM_THRESHOLD_FRAMES {
        return Ok(Decoded::Memory(buf));
    }
    let Some(cache) = cache else {
        return Ok(Decoded::Memory(buf));
    };
    let bytes = yamaar_media::wav::write(&buf, yamaar_media::SampleFormat::Float32, None)
        .map_err(|e| e.to_string())?;
    drop(buf);
    if std::fs::create_dir_all(cache_dir()).is_err() {
        // no place for a cache: decode into memory as before
        return read_audio(path).map(Decoded::Memory);
    }
    trim_cache();
    let tmp = cache.with_extension(format!("tmp{}", std::process::id()));
    let written = std::fs::write(&tmp, &bytes).and_then(|_| std::fs::rename(&tmp, &cache));
    drop(bytes);
    match written {
        Ok(()) => Ok(Decoded::Cached(cache)),
        Err(_) => {
            let _ = std::fs::remove_file(&tmp);
            read_audio(path).map(Decoded::Memory)
        }
    }
}

/// What the live engine keeps for one audio file: decoded audio, or (long WAV files only) just a handle on the file.
pub enum LiveAsset {
    Memory(yamaar_media::AudioBuffer),
    Stream(yamaar_engine::StreamAsset),
}

/// Containers the streaming reader can open (linear PCM only; the reader still checks the encoding).
fn is_streamable_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("wav" | "wave" | "aif" | "aiff" | "aifc" | "au" | "snd" | "caf")
    )
}

/// Open `path` for live playback. A WAV, AIFF, AU or CAF (linear PCM) file longer than [`yamaar_engine::STREAM_THRESHOLD_FRAMES`] is not decoded (only its
/// header is read; the engine streams it from disk). A long FLAC, MP3, Ogg Vorbis, AAC / ALAC, mu-law or other file that has
/// no random-access reader is decoded once into a float WAV cache on disk (see [`decode_or_cache`]) and streamed from there,
/// so it does not stay in memory either. Every shorter file is decoded into memory as before.
pub fn open_live(path: &Path) -> Result<LiveAsset, String> {
    if is_streamable_ext(path) {
        if let Ok(a) = yamaar_engine::StreamAsset::probe(path) {
            if a.frames() > yamaar_engine::STREAM_THRESHOLD_FRAMES {
                return Ok(LiveAsset::Stream(a));
            }
            if a.frames() > 0 {
                return read_audio(path).map(LiveAsset::Memory);
            }
        }
        // a header the streaming reader cannot use (mu-law, ALAC, a compressed AIFF-C, ...) goes through the decoder
    }
    match decode_or_cache(path)? {
        Decoded::Memory(b) => Ok(LiveAsset::Memory(b)),
        Decoded::Cached(c) => yamaar_engine::StreamAsset::probe(&c)
            .map(LiveAsset::Stream)
            .or_else(|_| read_audio(path).map(LiveAsset::Memory)),
    }
}

/// [`load_assets`] for the live engine: long WAV files stay on disk (see [`open_live`]). Export and freeze keep using
/// [`load_assets`], which decodes everything, so their output is unchanged.
pub fn load_assets_live(
    project: &Project,
    project_dir: &Path,
    assets_dir: Option<&Path>,
) -> (yamaar_engine::StreamingSources, AssetReport) {
    let mut srcs = yamaar_engine::StreamingSources::new();
    let mut rep = AssetReport::default();
    let sample_assets = yamaar_model::assets::sample_channel_assets(project);
    for a in &project.assets {
        // what the project plays: a clip's file, or a sample channel's (ADR-0016: no clip uses that one)
        if !project.clips.iter().any(|c| c.asset_id == a.id) && !sample_assets.contains(&a.id) {
            continue;
        }
        let mut found = false;
        for p in candidates(project_dir, assets_dir, a) {
            if !p.is_file() {
                continue;
            }
            found = true;
            match open_live(&p) {
                Ok(LiveAsset::Memory(buf)) => {
                    srcs.insert(&a.id, buf);
                    rep.loaded += 1;
                }
                Ok(LiveAsset::Stream(asset)) => {
                    srcs.insert_stream(&a.id, asset);
                    rep.loaded += 1;
                }
                Err(e) => rep
                    .problems
                    .push(format!("asset {}: {}: {e}", a.id, p.display())),
            }
            break;
        }
        if !found {
            rep.problems.push(format!(
                "asset {}: file not found (tried the project folder, the stored path and --assets)",
                a.id
            ));
        }
    }
    (srcs, rep)
}

/// The file of an asset: in the project folder, or at the stored path.
pub fn existing_file(a: &yamaar_model::Asset, project_dir: &Path) -> Option<PathBuf> {
    candidates(project_dir, None, a)
        .into_iter()
        .find(|p| p.is_file())
}

/// Decodes one project asset (the project folder, the stored path), for the Audio Editor's waveform.
pub fn read_asset(
    project: &Project,
    project_dir: &Path,
    asset_id: &str,
) -> Result<yamaar_media::AudioBuffer, String> {
    let a = project
        .asset(asset_id)
        .ok_or_else(|| "this clip has no audio file".to_string())?;
    let mut last = "audio file not found".to_string();
    for p in candidates(project_dir, None, a) {
        if p.exists() {
            check_editable_size(&p)?;
            match read_audio(&p) {
                Ok(b) => return Ok(b),
                Err(e) => last = e,
            }
        }
    }
    Err(last)
}

/// The most decoded audio (32-bit float samples) the Audio Editor holds in memory.
pub const AUDIO_EDITOR_MAX_BYTES: usize = 1 << 30;

/// The Audio Editor decodes the whole file and holds it as 32-bit float (and reads the file bytes once more while decoding).
/// A PCM file whose header says it would need more than [`AUDIO_EDITOR_MAX_BYTES`] (counted as stereo, the usual case) is
/// refused with a message instead of exhausting memory. Compressed files have no cheap length and are not checked.
pub fn check_editable_size(path: &Path) -> Result<(), String> {
    if let Ok(a) = yamaar_engine::StreamAsset::probe(path) {
        let bytes = a.frames().saturating_mul(2 * 4);
        if bytes > AUDIO_EDITOR_MAX_BYTES {
            let minutes = a.frames() as f64 / f64::from(a.sample_rate().max(1)) / 60.0;
            return Err(format!(
                "This file is too long to edit ({minutes:.0} min): the Audio Editor keeps the whole file in memory (limit {} MB). It still plays normally.",
                AUDIO_EDITOR_MAX_BYTES >> 20
            ));
        }
    }
    Ok(())
}

/// Decodes a WAV / AIFF / FLAC / Ogg Vorbis file (the formats this build reads; MP3 is not decoded).
pub fn read_audio(path: &Path) -> Result<yamaar_media::AudioBuffer, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "wav" | "wave" => yamaar_media::wav::read(&bytes).map_err(|e| e.to_string()),
        "aif" | "aiff" => yamaar_media::aiff::read(&bytes).map_err(|e| e.to_string()),
        "flac" => yamaar_media::flac::read(&bytes).map_err(|e| e.to_string()),
        "ogg" | "oga" => yamaar_media::vorbis::read(&bytes).map_err(|e| e.to_string()),
        "mp3" => yamaar_media::mp3::read(&bytes).map_err(|e| e.to_string()),
        "aac" | "m4a" | "mp4" => yamaar_media::aac::read(&bytes).map_err(|e| e.to_string()),
        "au" | "snd" => yamaar_media::au::read(&bytes).map_err(|e| e.to_string()),
        "caf" => yamaar_media::caf::read(&bytes).map_err(|e| e.to_string()),
        other => Err(format!(
            ".{other} files cannot be decoded yet (WAV, AIFF, FLAC, Ogg Vorbis, MP3, AAC, ALAC, AU and CAF only)"
        )),
    }
}

/// True for the audio extensions the Browser lists.
pub fn is_audio_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some(
            "wav"
                | "wave"
                | "aif"
                | "aiff"
                | "flac"
                | "ogg"
                | "mp3"
                | "m4a"
                | "aac"
                | "au"
                | "caf"
                | "wma"
        )
    )
}
