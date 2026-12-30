use std::collections::HashMap;
use std::sync::Arc;
use yamaar_media::AudioBuffer;

/// Decoded audio keyed by project asset id.
pub trait SourceProvider {
    fn audio(&self, asset_id: &str) -> Option<&AudioBuffer>;
    /// Shared ownership of the same audio, for engines that outlive the provider (live playback). Default: not available.
    fn shared(&self, _asset_id: &str) -> Option<Arc<AudioBuffer>> {
        None
    }
    /// A long file kept on disk instead of in memory. The live renderer streams such an asset when a clip plays it unedited
    /// at the engine's sample rate; every other use goes through [`audio`](Self::audio) / [`shared`](Self::shared), which
    /// decode the whole file. Default: nothing is streamed.
    fn stream_asset(&self, _asset_id: &str) -> Option<crate::disk_stream::StreamAsset> {
        None
    }
}

#[derive(Default, Clone)]
pub struct MemorySources {
    map: HashMap<String, Arc<AudioBuffer>>,
}

impl MemorySources {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn insert(&mut self, asset_id: &str, audio: AudioBuffer) {
        self.map.insert(asset_id.to_string(), Arc::new(audio));
    }
}

impl SourceProvider for MemorySources {
    fn audio(&self, asset_id: &str) -> Option<&AudioBuffer> {
        self.map.get(asset_id).map(|a| a.as_ref())
    }
    fn shared(&self, asset_id: &str) -> Option<Arc<AudioBuffer>> {
        self.map.get(asset_id).cloned()
    }
}
