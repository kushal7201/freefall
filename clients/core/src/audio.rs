//! The microphone and the player, as the session sees them, and the sound
//! arithmetic a client needs behind them: chunks, the level for the rings,
//! conversion for a sound card that will not deliver our format, and soft
//! edges for played sound. The audio format is the protocol's: PCM16 little
//! endian, 24 kHz, mono.

use std::collections::VecDeque;
use std::f64::consts::PI;
use std::sync::mpsc::Sender;

pub const RATE: u32 = 24_000;
/// 40 ms, as the Mac app sends.
pub const CHUNK_BYTES: usize = 1_920;
const BYTES_PER_MS: usize = RATE as usize * 2 / 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicDevice {
    /// What `start` takes; stable across restarts.
    pub id: String,
    pub name: String,
    pub default: bool,
}

/// What an open microphone reports, from its own thread.
#[derive(Debug, Clone, PartialEq)]
pub enum MicEvent {
    /// `CHUNK_BYTES` of audio; the last one before a stop may be shorter.
    Chunk(Vec<u8>),
    /// Loudness for the rings, 0 to 1, about 20 times a second.
    Level(f32),
    /// The microphone is open but delivers silence: it is muted, its volume is
    /// 0, or a switch on it is off. Says which and what to do, once for each
    /// start, so nobody reads "I heard nothing" instead. Audio goes on.
    Muted(String),
    /// The device is gone or refused. Nothing more comes.
    Failed(String),
}

pub trait Microphone {
    fn devices(&mut self) -> Vec<MicDevice>;
    /// Get ready to open `device` fast, and stay ready. Records nothing and
    /// shows no microphone in use. Call it when the app starts and when the
    /// setting changes: opening a device can take most of a second, and what
    /// is said meanwhile is lost.
    fn prepare(&mut self, _device: &str) {}
    /// Open `device` ("" is the system default; one that is gone falls back
    /// to it) and send events until `stop`. Replaces an open one. Does not
    /// wait for a slow device: what goes wrong later comes as `Failed`.
    fn start(&mut self, device: &str, events: Sender<MicEvent>) -> Result<(), String>;
    /// Close it. The tail shorter than a chunk is sent before this returns.
    fn stop(&mut self);
}

/// Plays the voice of a hosted Live model.
pub trait Player {
    fn play(&mut self, pcm: &[u8]);
    /// Silence at once: what was queued is dropped.
    fn stop(&mut self);
    /// Something is still to be heard: hands-free must not listen to it.
    fn playing(&self) -> bool {
        false
    }
}

/// Turns the samples of an open microphone into events. A backend's thread
/// fills it; the one who stops the microphone can always [`Recording::finish`]
/// it, also when that thread hangs in a driver.
#[derive(Debug)]
pub struct Recording {
    /// None once it is over: nothing is sent any more.
    events: Option<Sender<MicEvent>>,
    rest: Vec<u8>,
    meter: Meter,
    /// How much came while every sample was exactly 0, which no working
    /// microphone delivers. None: there was sound.
    zero_bytes: Option<usize>,
    told: bool,
    began: bool,
}

impl Recording {
    pub fn new(events: Sender<MicEvent>) -> Recording {
        Recording {
            events: Some(events),
            rest: Vec::with_capacity(CHUNK_BYTES * 2),
            meter: Meter::default(),
            zero_bytes: Some(0),
            told: false,
            began: false,
        }
    }

    /// Samples in the protocol's format, any number of them.
    pub fn push(&mut self, pcm: &[u8]) {
        if self.over() || pcm.is_empty() {
            return;
        }
        self.began = true;
        self.zero_bytes = self
            .zero_bytes
            .filter(|_| pcm.iter().all(|b| *b == 0))
            .map(|n| n + pcm.len());
        self.rest.extend_from_slice(pcm);
        let whole = self.rest.len() - self.rest.len() % CHUNK_BYTES;
        for chunk in self.rest.drain(..whole).collect::<Vec<u8>>().chunks(CHUNK_BYTES) {
            self.send(MicEvent::Chunk(chunk.to_vec()));
        }
        if let Some(level) = self.meter.push(pcm) {
            self.send(MicEvent::Level(level));
        }
    }

    /// The microphone has delivered something.
    pub fn began(&self) -> bool {
        self.began
    }

    /// For how long there has been nothing but zeros, from the start on.
    pub fn silent_ms(&self) -> usize {
        self.zero_bytes.unwrap_or(0) / BYTES_PER_MS
    }

    /// Say once why there is only silence.
    pub fn muted(&mut self, why: &str) {
        if !std::mem::replace(&mut self.told, true) {
            self.send(MicEvent::Muted(why.to_string()));
        }
    }

    /// The end: the tail goes out, then nothing more.
    pub fn finish(&mut self) {
        if !self.rest.is_empty() {
            let tail = std::mem::take(&mut self.rest);
            self.send(MicEvent::Chunk(tail));
        }
        self.events = None;
    }

    /// The end, because the device is gone or refused.
    pub fn fail(&mut self, why: &str) {
        if let Some(events) = self.events.clone() {
            self.finish();
            let _ = events.send(MicEvent::Failed(why.to_string()));
        }
    }

    /// It was finished, or nobody listens any more. A microphone nobody
    /// listens to must be closed.
    pub fn over(&self) -> bool {
        self.events.is_none()
    }

    fn send(&mut self, event: MicEvent) {
        if self.events.as_ref().is_some_and(|tx| tx.send(event).is_err()) {
            self.events = None;
        }
    }
}

/// Loudness for the rings, in decibels because ears hear that way: 0 is a
/// quiet room, 1 is a loud voice close to the microphone, speech at a laptop
/// moves between a third and three quarters.
#[derive(Debug, Default)]
pub struct Meter {
    squares: f64,
    samples: usize,
    level: f32,
}

impl Meter {
    const QUIET_DB: f64 = -55.0;
    const LOUD_DB: f64 = -15.0;
    /// 50 ms: 20 levels a second.
    const WINDOW: usize = RATE as usize / 20;
    /// Up almost at once, down slowly, so syllables show and gaps do not
    /// flicker: the part of the way covered in one window.
    const RISE: f32 = 0.75;
    const FALL: f32 = 0.30;

    /// The newest level, when a window is complete.
    pub fn push(&mut self, pcm: &[u8]) -> Option<f32> {
        let mut newest = None;
        for s in samples(pcm) {
            self.squares += (s as f64 / 32_768.0).powi(2);
            self.samples += 1;
            if self.samples == Self::WINDOW {
                let power = self.squares / self.samples as f64;
                (self.squares, self.samples) = (0.0, 0);
                let target = Self::scale(power);
                let step = if target > self.level { Self::RISE } else { Self::FALL };
                self.level += (target - self.level) * step;
                newest = Some(self.level);
            }
        }
        newest
    }

    fn scale(power: f64) -> f32 {
        let db = 10.0 * power.max(1e-12).log10();
        ((db - Self::QUIET_DB) / (Self::LOUD_DB - Self::QUIET_DB)).clamp(0.0, 1.0) as f32
    }
}

fn samples(pcm: &[u8]) -> impl Iterator<Item = i16> {
    pcm.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]))
}

/// How a sound card stores one sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sample {
    F32,
    I16,
    I24,
    /// Also 24 bits in 32, which are the upper ones.
    I32,
}

impl Sample {
    pub fn bytes(self) -> usize {
        match self {
            Sample::F32 | Sample::I32 => 4,
            Sample::I24 => 3,
            Sample::I16 => 2,
        }
    }

    fn read(self, b: &[u8]) -> f32 {
        match self {
            Sample::F32 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            Sample::I16 => i16::from_le_bytes([b[0], b[1]]) as f32 / 32_768.0,
            Sample::I24 => i32::from_le_bytes([0, b[0], b[1], b[2]]) as f32 / 2_147_483_648.0,
            Sample::I32 => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
        }
    }
}

/// Interleaved samples to one channel: the average. A frame cut off at the
/// end is left out.
pub fn mono(bytes: &[u8], sample: Sample, channels: usize) -> Vec<f32> {
    let channels = channels.max(1);
    bytes
        .chunks_exact(sample.bytes() * channels)
        .map(|frame| {
            let sum: f32 = frame.chunks_exact(sample.bytes()).map(|b| sample.read(b)).sum();
            sum / channels as f32
        })
        .collect()
}

pub fn pcm16(samples: &[f32]) -> Vec<u8> {
    // `as` keeps a value that is too loud at the limit and makes 0 of a NaN.
    let one = |s: &f32| (s * 32_767.0).round() as i16;
    samples.iter().flat_map(|s| one(s).to_le_bytes()).collect()
}

/// Any sample rate to [`RATE`], piece by piece. A windowed sinc filter takes
/// out what the lower rate cannot carry before samples are dropped: without
/// it, hiss above 12 kHz would fold down into the speech.
pub struct Resampler {
    /// Input samples for each output sample, as a fraction.
    step: u64,
    of: u64,
    /// Where the next output sample lies, in `1 / of` of an input sample from
    /// the start of `input`.
    at: u64,
    input: Vec<f32>,
    /// One filter for each place between two input samples.
    filters: Vec<Vec<f32>>,
    /// Input samples the filter needs on each side.
    reach: usize,
}

impl Resampler {
    /// Zero crossings of the sinc on each side: steep enough for speech.
    const CROSSINGS: f64 = 16.0;
    /// Odd rates would need thousands of filters: the nearest of this many.
    const MAX_FILTERS: u64 = 512;
    /// The filter ends a little below half the lower rate, as it is not a wall.
    const PASS: f64 = 0.92;

    pub fn new(from: u32) -> Resampler {
        let (from, to) = (from.max(1) as u64, RATE as u64);
        let shared = gcd(from, to);
        let (step, of) = (from / shared, to / shared);
        let slower = (from as f64 / to as f64).max(1.0);
        let cutoff = Self::PASS / slower;
        let reach = (Self::CROSSINGS * slower).ceil() as usize;
        let count = of.min(Self::MAX_FILTERS);
        let filters = (0..count)
            .map(|i| Self::filter(i as f64 / count as f64, cutoff, reach))
            .collect();
        Resampler {
            step,
            of,
            at: reach as u64 * of,
            // Silence before the first sample, so it comes out first.
            input: vec![0.0; reach],
            filters,
            reach,
        }
    }

    /// The weights of the `2 * reach` samples around a point that lies
    /// `between` (0 to 1) after the middle one.
    fn filter(between: f64, cutoff: f64, reach: usize) -> Vec<f32> {
        let weights: Vec<f64> = (0..2 * reach)
            .map(|i| {
                let x = i as f64 + 1.0 - reach as f64 - between;
                let sinc = match PI * x * cutoff {
                    a if a.abs() < 1e-9 => 1.0,
                    a => a.sin() / a,
                };
                // Blackman: what it lets through by mistake is 74 dB down.
                let w = PI * x / reach as f64;
                let window = 0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos();
                if x.abs() >= reach as f64 { 0.0 } else { sinc * window }
            })
            .collect();
        let sum: f64 = weights.iter().sum();
        weights.iter().map(|w| (w / sum) as f32).collect()
    }

    pub fn push(&mut self, input: &[f32]) -> Vec<f32> {
        self.input.extend_from_slice(input);
        let mut out = Vec::with_capacity((input.len() as u64 * self.of / self.step) as usize + 1);
        loop {
            let first = (self.at / self.of) as usize + 1 - self.reach;
            let Some(around) = self.input.get(first..first + 2 * self.reach) else {
                break;
            };
            let place = (self.at % self.of) * self.filters.len() as u64 / self.of;
            let filter = &self.filters[place as usize];
            out.push(around.iter().zip(filter).map(|(s, w)| s * w).sum());
            self.at += self.step;
        }
        let used = ((self.at / self.of) as usize + 1 - self.reach).min(self.input.len());
        self.input.drain(..used);
        self.at -= used as u64 * self.of;
        out
    }

    /// What is still inside the filter at the end.
    pub fn finish(&mut self) -> Vec<f32> {
        self.push(&vec![0.0; self.reach])
    }
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// What a sound card delivers, to the protocol's format. For a driver that
/// refuses to have Windows convert.
pub struct Converter {
    sample: Sample,
    channels: usize,
    resampler: Resampler,
}

impl Converter {
    pub fn new(sample: Sample, channels: usize, rate: u32) -> Converter {
        Converter {
            sample,
            channels,
            resampler: Resampler::new(rate),
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<u8> {
        pcm16(&self.resampler.push(&mono(bytes, self.sample, self.channels)))
    }

    pub fn finish(&mut self) -> Vec<u8> {
        pcm16(&self.resampler.finish())
    }
}

/// What a player still has to play, with soft edges. Sound that starts or
/// stops at full height clicks, so it swells and fades within a few
/// milliseconds, also where the network was too slow and the sound ran out.
#[derive(Debug, Default)]
pub struct Voice {
    queue: VecDeque<i16>,
    /// The first half of a sample that was cut between two pieces.
    half: Option<u8>,
    /// How far it has swelled, 0 to 1.
    gain: f32,
    /// The last sample played, and what is left of the one it broke off at.
    last: f32,
    fading: f32,
}

impl Voice {
    /// Swells within 5 ms.
    const SWELL: f32 = 1.0 / (RATE as f32 * 0.005);
    /// Fades to nothing within 10 ms, most of it in the first two.
    const FADE: f32 = 0.95;
    /// Ten minutes. A model sends faster than it speaks, but not that much.
    const MAX: usize = RATE as usize * 600;

    /// Samples in the protocol's format, cut anywhere.
    pub fn push(&mut self, pcm: &[u8]) {
        let mut bytes = self.half.take().into_iter().chain(pcm.iter().copied());
        while self.queue.len() < Self::MAX
            && let Some(low) = bytes.next()
        {
            match bytes.next() {
                Some(high) => self.queue.push_back(i16::from_le_bytes([low, high])),
                None => self.half = Some(low),
            }
        }
    }

    /// Drop what was not played. The next samples fade out from where it is.
    pub fn clear(&mut self) {
        self.queue.clear();
        self.half = None;
    }

    /// Milliseconds still to play.
    pub fn queued_ms(&self) -> usize {
        self.queue.len() * 1000 / RATE as usize
    }

    /// Nothing to play and nothing fading: `fill` gives zeros.
    pub fn silent(&self) -> bool {
        self.queue.is_empty() && self.gain == 0.0 && self.fading == 0.0
    }

    /// The next samples for the loudspeaker, always all of them.
    pub fn fill(&mut self, out: &mut [i16]) {
        for o in out {
            self.fading *= Self::FADE;
            if self.fading.abs() < 1.0 {
                self.fading = 0.0;
            }
            let sound = match self.queue.pop_front() {
                Some(s) => {
                    self.gain = (self.gain + Self::SWELL).min(1.0);
                    s as f32 * self.gain
                }
                None => {
                    if self.gain > 0.0 {
                        self.fading = self.last * Self::FADE;
                        self.gain = 0.0;
                    }
                    0.0
                }
            };
            self.last = (sound + self.fading).clamp(-32_768.0, 32_767.0);
            *o = self.last.round() as i16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    fn bytes(samples: &[i16]) -> Vec<u8> {
        samples.iter().flat_map(|s| s.to_le_bytes()).collect()
    }

    /// A tone of `hz` at `rate`, at half height.
    fn tone(hz: f64, rate: u32, samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| (2.0 * PI * hz * i as f64 / rate as f64).sin() as f32 * 0.5)
            .collect()
    }

    fn rms(s: &[f32]) -> f64 {
        (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt()
    }

    fn db(a: f64, b: f64) -> f64 {
        20.0 * (a / b).log10()
    }

    #[test]
    fn samples_leave_in_chunks_and_the_tail_at_the_end() {
        let (tx, rx) = channel();
        let mut r = Recording::new(tx);
        let sound: Vec<i16> = (0..2500).map(|i| i as i16 + 1).collect();
        for piece in bytes(&sound).chunks(418) {
            r.push(piece);
        }
        r.finish();
        r.push(&bytes(&sound));
        r.finish();
        let events: Vec<MicEvent> = rx.iter().collect();
        let chunks: Vec<&Vec<u8>> = events
            .iter()
            .filter_map(|e| match e {
                MicEvent::Chunk(c) => Some(c),
                _ => None,
            })
            .collect();
        assert_eq!(chunks.iter().map(|c| c.len()).collect::<Vec<_>>(), [1920, 1920, 1160]);
        assert_eq!(
            chunks.concat_bytes(),
            bytes(&sound),
            "in order, nothing lost, nothing twice"
        );
        assert_eq!(events.iter().filter(|e| matches!(e, MicEvent::Level(_))).count(), 2);
    }

    trait ConcatBytes {
        fn concat_bytes(&self) -> Vec<u8>;
    }
    impl ConcatBytes for Vec<&Vec<u8>> {
        fn concat_bytes(&self) -> Vec<u8> {
            self.iter().flat_map(|c| c.iter().copied()).collect()
        }
    }

    #[test]
    fn a_failure_keeps_what_was_said_and_is_the_last_word() {
        let (tx, rx) = channel();
        let mut r = Recording::new(tx);
        r.push(&bytes(&[7; 100]));
        r.fail("gone");
        r.fail("again");
        r.push(&bytes(&[7; 5000]));
        r.muted("muted");
        assert_eq!(
            rx.iter().collect::<Vec<_>>(),
            [MicEvent::Chunk(bytes(&[7; 100])), MicEvent::Failed("gone".into())]
        );
        assert!(r.over());
        // Nobody listens: the backend sees it and closes the microphone.
        let (tx, rx) = channel();
        let mut r = Recording::new(tx);
        drop(rx);
        assert!(!r.over());
        r.push(&bytes(&[7; 2000]));
        assert!(r.over());
    }

    #[test]
    fn only_exact_silence_counts_as_muted_and_is_said_once() {
        let (tx, rx) = channel();
        let mut r = Recording::new(tx);
        r.push(&bytes(&[0; 24_000]));
        assert_eq!(r.silent_ms(), 1000);
        r.muted("muted");
        r.muted("muted");
        // The faintest hiss is a microphone that works.
        r.push(&bytes(&[0, 0, 1, 0]));
        assert_eq!(r.silent_ms(), 0);
        r.push(&bytes(&[0; 48_000]));
        assert_eq!(r.silent_ms(), 0, "a pause is no mute switch");
        drop(r);
        assert_eq!(rx.iter().filter(|e| matches!(e, MicEvent::Muted(_))).count(), 1);
    }

    #[test]
    fn the_level_is_alive_for_speech_and_still_in_a_quiet_room() {
        let settle = |height: f64| {
            let mut m = Meter::default();
            let pcm = pcm16(
                &tone(200.0, RATE, 24_000)
                    .iter()
                    .map(|s| s * 2.0 * height as f32)
                    .collect::<Vec<_>>(),
            );
            let levels: Vec<f32> = pcm.chunks(480).filter_map(|p| m.push(p)).collect();
            assert_eq!(levels.len(), 20, "20 a second");
            *levels.last().unwrap()
        };
        let at = |db: f64| settle(10f64.powf(db / 20.0) * 2f64.sqrt());
        assert_eq!(at(-70.0), 0.0);
        assert!(at(-52.0) < 0.1);
        assert!((0.3..0.45).contains(&at(-40.0)), "soft speech: {}", at(-40.0));
        assert!((0.6..0.8).contains(&at(-27.0)), "normal speech: {}", at(-27.0));
        assert!(at(-12.0) > 0.98);
        assert_eq!(Meter::default().push(&[0; 2400]), Some(0.0));
        // It rises with a syllable and sinks after it.
        let mut m = Meter::default();
        let loud = pcm16(&tone(200.0, RATE, 1200));
        assert!(m.push(&loud).unwrap() > 0.7);
        let after: Vec<f32> = (0..6).filter_map(|_| m.push(&[0; 2400])).collect();
        assert!(after[0] > 0.45 && after[5] < 0.15, "{after:?}");
    }

    #[test]
    fn every_sample_format_reads_the_same() {
        let half = [
            (Sample::F32, 0.5f32.to_le_bytes().to_vec()),
            (Sample::I16, 16_384i16.to_le_bytes().to_vec()),
            (Sample::I24, vec![0x00, 0x00, 0x40]),
            (Sample::I32, (1i32 << 30).to_le_bytes().to_vec()),
        ];
        for (sample, one) in half {
            assert_eq!(one.len(), sample.bytes());
            assert_eq!(mono(&one, sample, 1), [0.5], "{sample:?}");
            // Two channels, the second silent, and a frame that is cut off.
            let mut frames = one.clone();
            frames.extend(vec![0; sample.bytes()]);
            frames.extend(&one);
            assert_eq!(mono(&frames, sample, 2), [0.25], "{sample:?}");
        }
        assert_eq!(mono(&[0x00, 0x00, 0xC0], Sample::I24, 1), [-0.5]);
        assert_eq!(
            pcm16(&[0.0, 1.0, -1.0, 7.0, -7.0, f32::NAN]),
            bytes(&[0, 32767, -32767, 32767, -32768, 0])
        );
    }

    #[test]
    fn speech_survives_any_sample_rate() {
        for rate in [
            8_000, 11_025, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 88_200, 96_000, 192_000, 47_999,
        ] {
            for hz in [300.0, 1_000.0, 3_000.0] {
                let mut r = Resampler::new(rate);
                let mut out = r.push(&tone(hz, rate, rate as usize));
                out.extend(r.finish());
                assert!(
                    (out.len() as i64 - RATE as i64).abs() <= 2,
                    "{rate}: {} samples",
                    out.len()
                );
                // The same tone, at the same time: compared sample by sample.
                let same = tone(hz, RATE, RATE as usize);
                let off: Vec<f32> = (500..23_500).map(|i| out[i] - same[i]).collect();
                let error = db(rms(&off), rms(&same));
                assert!(error < -45.0, "{rate} Hz, tone {hz}: {error:.1} dB");
            }
        }
    }

    #[test]
    fn what_24_khz_cannot_carry_is_gone_instead_of_folded_down() {
        for (rate, hz) in [
            (48_000, 14_000.0),
            (48_000, 20_000.0),
            (44_100, 15_000.0),
            (96_000, 30_000.0),
        ] {
            let mut r = Resampler::new(rate);
            let out = r.push(&tone(hz, rate, rate as usize / 2));
            let left = db(rms(&out[200..]), 0.5 / 2f64.sqrt());
            assert!(left < -60.0, "{hz} Hz at {rate}: {left:.1} dB");
        }
    }

    #[test]
    fn pieces_of_any_size_give_the_same_sound() {
        let sound = tone(700.0, 44_100, 10_000);
        let mut whole = Resampler::new(44_100);
        let mut once = whole.push(&sound);
        once.extend(whole.finish());
        let mut r = Resampler::new(44_100);
        let mut pieces = vec![];
        for (i, piece) in sound.chunks(97).enumerate() {
            pieces.extend(r.push(piece));
            if i % 5 == 0 {
                pieces.extend(r.push(&[]));
            }
        }
        pieces.extend(r.finish());
        assert_eq!(once, pieces);
        assert!(r.input.len() < 200, "it does not grow");
        // Two channels of floats at 48 kHz, as most sound cards deliver.
        let stereo: Vec<u8> = tone(440.0, 48_000, 4_800)
            .iter()
            .flat_map(|s| [s.to_le_bytes(), s.to_le_bytes()].concat())
            .collect();
        let mut c = Converter::new(Sample::F32, 2, 48_000);
        let mut pcm = c.push(&stereo);
        pcm.extend(c.finish());
        assert!((pcm.len() as i64 - 4_800).abs() <= 4, "{}", pcm.len());
        let level = db(
            rms(&samples(&pcm).map(|s| s as f32 / 32_768.0).collect::<Vec<_>>()),
            0.5 / 2f64.sqrt(),
        );
        assert!(level.abs() < 0.2, "{level}");
    }

    /// The largest jump between two samples.
    fn jump(s: &[i16]) -> i32 {
        s.windows(2)
            .map(|w| (w[1] as i32 - w[0] as i32).abs())
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn sound_starts_stops_and_runs_dry_without_a_click() {
        // A constant height is the worst case: every hard edge is a full jump.
        let mut v = Voice::default();
        let mut heard = vec![0i16];
        let mut buf = [1i16; 480];
        assert!(v.silent());
        v.push(&bytes(&[20_000; 960]));
        assert_eq!(v.queued_ms(), 40);
        v.fill(&mut buf);
        heard.extend(buf);
        // Stopped in the middle: silence within 10 ms.
        v.clear();
        v.fill(&mut buf);
        heard.extend(buf);
        assert!(v.silent());
        assert!(buf[240..].iter().all(|s| *s == 0), "{:?}", &buf[230..250]);
        // The network is late, then goes on while the last sound still fades.
        v.push(&bytes(&[-20_000; 100]));
        v.fill(&mut buf[..150]);
        heard.extend(&buf[..150]);
        v.push(&bytes(&[20_000; 400]));
        v.fill(&mut buf);
        heard.extend(buf);
        v.fill(&mut buf);
        heard.extend(buf);
        assert_eq!(heard.last(), Some(&0));
        assert!(jump(&heard) <= 1_000, "a jump of {}", jump(&heard));
        assert!(heard.contains(&20_000), "in between it is untouched");
    }

    #[test]
    fn a_sample_cut_between_two_pieces_stays_whole() {
        let pcm = bytes(&(0..600).map(|i| i * 50).collect::<Vec<i16>>());
        let (mut a, mut b) = (Voice::default(), Voice::default());
        a.push(&pcm);
        for piece in pcm.chunks(7) {
            b.push(piece);
        }
        let (mut x, mut y) = ([0i16; 600], [0i16; 600]);
        a.fill(&mut x);
        b.fill(&mut y);
        assert_eq!(x, y);
        assert_eq!(x[300], 15_000);
        // A half that was left over does not turn the next sound into noise.
        b.push(&[1, 2, 3]);
        b.clear();
        b.push(&bytes(&[5]));
        assert_eq!(b.queue, [5]);
        b.push(&vec![0; Voice::MAX * 2 + 10]);
        assert_eq!(b.queue.len(), Voice::MAX, "there is an end to it");
    }
}
