//! The music of a map that is an Ogg Vorbis file, decoded with symphonia directly so that a seek lands on the sample asked for.
//! rodio's seek in these files lands up to 23 ms late: after a seek the Vorbis decoder gives nothing for the first packet, which
//! rodio still counts. Here each decoded packet is placed by its own timestamp instead.
use std::path::Path;
use std::time::Duration;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::TimeBase;

pub struct Ogg {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track: u32,
    channels: rodio::ChannelCount,
    rate: rodio::SampleRate,
    time_base: TimeBase,
    total: Option<Duration>,
    /// The decoded samples not yet handed out (from `at` on).
    buf: Vec<f32>,
    at: usize,
    scratch: Option<SampleBuffer<f32>>,
    /// After a seek: the first frame to play, by the track's timestamps (what is decoded before it is dropped).
    from_ts: Option<u64>,
    /// The timestamp of the song's first frame (the stream can start after 0, or have its first frames trimmed).
    lead: u64,
    path: std::path::PathBuf,
}

impl Ogg {
    pub fn open(path: &Path) -> Option<Ogg> {
        let file = std::fs::File::open(path).ok()?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("ogg");
        let opts = FormatOptions { enable_gapless: true, ..Default::default() };
        let format = symphonia::default::get_probe().format(&hint, mss, &opts, &MetadataOptions::default()).ok()?.format;
        let params = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?.codec_params.clone();
        let decoder = symphonia::default::get_codecs().make(&params, &DecoderOptions::default()).ok()?;
        let channels = rodio::ChannelCount::new(params.channels?.count() as u16)?;
        let rate = rodio::SampleRate::new(params.sample_rate?)?;
        let time_base = params.time_base?;
        let total = params.n_frames.map(|n| time_base.calc_time(n).into());
        let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?.id;
        let mut ogg = Ogg { format, decoder, track, channels, rate, time_base, total, buf: Vec::new(), at: 0, scratch: None, from_ts: None, lead: 0, path: path.to_path_buf() };
        ogg.lead = ogg.fill()?;
        Some(ogg)
    }
}

impl Ogg {
    /// Decodes the next packet with sound into `buf`; returns the timestamp of its first frame.
    fn fill(&mut self) -> Option<u64> {
        loop {
            let packet = self.format.next_packet().ok()?;
            if packet.track_id() != self.track {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(d) => d,
                Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
                Err(_) => return None,
            };
            let frames = decoded.frames();
            if frames == 0 {
                continue;
            }
            // (a trimmed packet's sound starts that many frames after its timestamp)
            let start = packet.ts() + packet.trim_start() as u64;
            let mut skip = 0;
            if let Some(t) = self.from_ts {
                if start + frames as u64 <= t {
                    continue;
                }
                skip = t.saturating_sub(start) as usize;
                self.from_ts = None;
            }
            if self.scratch.as_ref().is_none_or(|s| s.capacity() < decoded.capacity()) {
                self.scratch = Some(SampleBuffer::new(decoded.capacity() as u64, *decoded.spec()));
            }
            let sb = self.scratch.as_mut()?;
            sb.copy_interleaved_ref(decoded);
            let ch = self.channels.get() as usize;
            self.buf.clear();
            self.buf.extend_from_slice(&sb.samples()[skip * ch..frames * ch]);
            self.at = 0;
            return Some(start + skip as u64);
        }
    }
}

impl Iterator for Ogg {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.at >= self.buf.len() {
            self.fill()?;
        }
        self.at += 1;
        Some(self.buf[self.at - 1])
    }
}

impl rodio::Source for Ogg {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.total
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        let pos = self.total.map_or(pos, |t| pos.min(t));
        if pos < Duration::from_secs(1) {
            // near the start (where the stream may be trimmed) it is read again from the top
            *self = Ogg::open(&self.path).ok_or(rodio::source::SeekError::NotSupported { underlying_source: "ogg" })?;
            // the first packet is decoded already: start in it, or after it
            let skip = self.time_base.calc_timestamp(pos.into()) as usize * self.channels.get() as usize;
            if skip < self.buf.len() {
                self.at = skip;
                return Ok(());
            }
            self.buf.clear();
        } else {
            // the demuxer is asked for a little earlier, so the packet the decoder gives nothing for is before the target
            let ts = self.lead + self.time_base.calc_timestamp((pos - Duration::from_millis(100)).into());
            self.format
                .seek(SeekMode::Accurate, SeekTo::TimeStamp { ts, track_id: self.track })
                .map_err(|e| rodio::source::SeekError::Other(std::sync::Arc::new(e)))?;
            self.decoder.reset();
            self.buf.clear();
            self.at = 0;
        }
        self.from_ts = Some(self.lead + self.time_base.calc_timestamp(pos.into()));
        Ok(())
    }
}
