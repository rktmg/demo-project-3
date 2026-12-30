# Audio file formats (`yamaar-media`)

**Crate:** `crates/yamaar-media` (about 10,800 lines, standard library only; no codec library is linked). Everything below was last measured on headless Linux in earlier campaigns by comparing decoded samples with the user's ffmpeg output; the figures are **historical records, not re-run for this documentation**. Windows and macOS code paths for these decoders are plain Rust and were never executed there.

## Import (decoders)

| Format | Source | Coverage recorded earlier | Recorded difference to ffmpeg |
|---|---|---|---|
| WAV | `wav.rs`, `wav_file.rs`, `wav_stream.rs` | PCM 8/16/24/32, float 32/64, WAVE_FORMAT_EXTENSIBLE, mono to multichannel | ≤ 1e-7 |
| AIFF / AIFF-C | `aiff.rs` | PCM 8-32, `sowt`, `raw `, `fl32`/`fl64`, `ulaw`/`alaw` | ≤ 1e-7 |
| FLAC | `flac_read.rs`, `flac.rs` | 8-32 bit | bit exact |
| MP3 | `mp3.rs`, `mp3_tables.rs` | MPEG-1/2/2.5 Layer III, mono/stereo/joint, M/S, intensity stereo, VBR, gapless header | about 1e-6 |
| AAC-LC / Main | `aac.rs`, `aac_tables.rs` | ADTS and M4A, M/S, intensity, PNS, TNS, short blocks, Main prediction, LTP (single channel) | about 2e-7 |
| Ogg Vorbis I | `vorbis.rs` | floor 1, residue 0-2 | about 3e-7 |
| ALAC | `alac.rs` | M4A and CAF, 1-8 channels, 16/24-bit compressed, 20/32-bit uncompressed | exact |
| CAF | `caf.rs` | linear PCM (both byte orders), mu/A-law, ALAC | exact |
| AU | `au.rs` | mu/A-law, 8-32-bit PCM, float | about 1e-6 |

## Export (writers)

WAV, AIFF, FLAC, CAF and AU are written by this crate (`wav`, `aiff`, `flac`, `caf::write`, `au::write`); MP3 and Ogg Vorbis go through the user's own `ffmpeg` (`yamaar-engine/src/export/lossy.rs`, `YAMAAR_FFMPEG`). FLAC export offers 16 and 24 bit. The earlier codec note said CAF export was deliberately not offered; the current source lists `Caf` and `Au` in `FileFormat::ALL`, so that sentence was dropped.

## Not supported or unverified (from the earlier record)

* HE-AAC SBR/PS: not implemented (no encoder or reference stream was available to verify a decoder). An HE-AAC file plays its core layer only.
* AAC: LTP in channel pairs with `common_window` (written, unverified), SSR, coupling channels, 960-sample frames, multi-block ADTS frames, fragmented MP4.
* MP3: free-format, CRC checking, mixed blocks (unverified).
* ALAC: compressed 20/32-bit and 32-bit stereo unverified.
* Vorbis: floor 0 and chained streams; other compressed CAF codecs (AAC, IMA4).

## Tests

`crates/yamaar-media/tests/` (11 files), `crates/yamaar-tests/tests/export.rs`, `stem_export.rs`, `export_foreign_decoder.rs`, `crates/yamaar-app/tests/decode_formats.rs`. Run: `cargo test -p yamaar-media`.

See [AUDIO-ENGINE.md](AUDIO-ENGINE.md), [../status/KNOWN-LIMITATIONS.md](../status/KNOWN-LIMITATIONS.md).
