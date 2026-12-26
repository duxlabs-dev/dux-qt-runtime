//! Decodes a sound effect whole. Long recordings, videos and more than two channels are refused.
use std::{path::Path, sync::Arc};
use symphonia::core::{
    audio::AudioSpec,
    formats::{TrackType, probe::Hint},
    io::MediaSourceStream,
};

#[cfg_attr(
    not(any(test, target_os = "linux", target_os = "macos")),
    expect(dead_code, reason = "nothing plays it there")
)]
pub struct Clip {
    pub rate: u32,
    pub channels: usize,
    pub samples: Vec<i16>,
}
impl Clip {
    #[cfg(any(test, target_os = "linux", target_os = "macos"))]
    pub fn duration(&self) -> i64 {
        (self.samples.len() as i64 * 1000) / (self.rate as i64 * self.channels as i64)
    }
}
pub fn decode(path: &Path) -> Option<Arc<Clip>> {
    let file = std::fs::File::open(path).ok()?;
    let input = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }
    let mut format =
        symphonia::default::get_probe().probe(&hint, input, Default::default(), Default::default()).ok()?;
    if format.default_track(TrackType::Video).is_some() {
        return None;
    }
    let track = format.default_track(TrackType::Audio)?;
    let id = track.id;
    let params = track.codec_params.as_ref()?.audio()?;
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(params, &Default::default()).ok()?;
    let mut spec: Option<AudioSpec> = None;
    let mut samples = Vec::new();
    while let Some(packet) = format.next_packet().ok()? {
        if packet.track_id != id {
            continue;
        }
        let buf = decoder.decode(&packet).ok()?;
        if spec.get_or_insert_with(|| buf.spec().clone()) != buf.spec() {
            return None;
        }
        let start = samples.len();
        let end = start.checked_add(buf.samples_interleaved())?;
        if end > 8 * 1024 * 1024 {
            return None;
        }
        samples.resize(end, 0i16);
        buf.copy_to_slice_interleaved(&mut samples[start..]);
    }
    let spec = spec?;
    let (rate, channels) = (spec.rate(), spec.channels().count());
    if samples.is_empty() || rate == 0 || !(1..=2).contains(&channels) {
        return None;
    }
    Some(Arc::new(Clip { rate, channels, samples }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn pcm() {
        let clip = super::decode(&crate::fixture("silence.wav")).unwrap();
        assert_eq!((clip.channels, clip.rate, clip.duration()), (1, 8000, 200));
        assert_eq!(clip.samples, vec![0; 1600]);
        assert!(super::decode(&crate::fixture("red.webm")).is_none());
    }
}
