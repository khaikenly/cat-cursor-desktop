//! The cat's sounds. They play on their own thread, which sleeps while it's
//! quiet; the audio engine only exists while it's needed.

use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use symphonia::core::{
    codecs::audio::AudioDecoderOptions,
    formats::{FormatOptions, TrackType, probe::Hint},
    io::MediaSourceStream,
    meta::MetadataOptions,
};
use windows::{
    Win32::{
        Media::Audio::{
            AudioCategory_GameEffects, WAVE_FORMAT_PCM, WAVEFORMATEX,
            XAudio2::{
                IXAudio2, IXAudio2SourceVoice, XAUDIO2_BUFFER, XAUDIO2_COMMIT_NOW, XAUDIO2_DEFAULT_PROCESSOR,
                XAUDIO2_END_OF_STREAM, XAUDIO2_LOOP_INFINITE, XAudio2CreateWithVersionInfo,
            },
        },
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    },
    core::{Error, Result},
};

use crate::{
    cat::{Side, State},
    clips::Clip,
    coat::Fur,
    stage::Event,
};

pub enum Msg {
    Event(Event),
    Fur(Fur),
    On(bool),
    /// The cat is hidden, so it's silent
    Visible(bool),
}

/// Starts the sound thread, which ends when the sender is dropped
pub fn start(on: bool, fur: Fur) -> Sender<Msg> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || run(&rx, on, fur));
    tx
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Name {
    Pat,
    Pats,
    Rub,
    Drop,
    Fall,
    Roll,
    Purr,
    Sleep,
    Meow(u8),
    Mew(u8),
}

impl Name {
    fn file(self) -> &'static [u8] {
        match self {
            Self::Pat => include_bytes!("../assets/pat.mp3"),
            Self::Pats => include_bytes!("../assets/pats.mp3"),
            Self::Rub => include_bytes!("../assets/rub.mp3"),
            Self::Drop => include_bytes!("../assets/drop.mp3"),
            Self::Fall => include_bytes!("../assets/fall.mp3"),
            Self::Roll => include_bytes!("../assets/roll.mp3"),
            Self::Purr => include_bytes!("../assets/purr.mp3"),
            Self::Sleep => include_bytes!("../assets/sleep.mp3"),
            Self::Meow(0) => include_bytes!("../assets/meow1.mp3"),
            Self::Meow(1) => include_bytes!("../assets/meow2.mp3"),
            Self::Meow(2) => include_bytes!("../assets/meow3.mp3"),
            Self::Meow(_) => include_bytes!("../assets/meow4.mp3"),
            Self::Mew(0) => include_bytes!("../assets/mew1.mp3"),
            Self::Mew(_) => include_bytes!("../assets/mew2.mp3"),
        }
    }

    /// The part that repeats: start and length in seconds
    fn repeats(self) -> Option<(f64, f64)> {
        match self {
            Self::Roll => Some((0.1, 0.46)),
            Self::Purr => Some((0.1, 8.03263)),
            Self::Sleep => Some((0.1, 5.37363)),
            _ => None,
        }
    }
}

/// How long the cat breathes audibly after falling asleep
const SNORE_SECONDS: f64 = 14.0;

/// Decides what to play; knows nothing about audio
struct Director {
    state: State,
    asleep_since: f64,
    fur: Fur,
    /// The last meow
    meow: u8,
    random: u64,
    last: HashMap<Name, f64>,
    last_meow: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Shot {
    name: Name,
    rate: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Loop {
    name: Name,
    rate: f64,
    fade_in: f64,
    fade_out: f64,
}

impl Director {
    fn new(fur: Fur, seed: u64) -> Self {
        Self {
            state: State::Doing(Clip::Idle),
            asleep_since: f64::MIN,
            fur,
            meow: 0,
            random: seed | 1,
            last: HashMap::new(),
            last_meow: f64::MIN,
        }
    }

    /// 0 to 1
    fn random(&mut self) -> f64 {
        // xorshift
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Slightly different each time
    fn shot(&mut self, name: Name, vary: f64) -> Shot {
        Shot { name, rate: 1.0 + (self.random() - 0.5) * vary }
    }

    fn voice(&self) -> f64 {
        match self.fur {
            Fur::Black => 1.06,
            Fur::Orange => 0.88,
            Fur::Tabby => 0.97,
            Fur::Grey => 1.01,
            Fur::Calico => 1.12,
        }
    }

    fn on_event(&mut self, event: Event, now: f64) -> Vec<Shot> {
        let mut shots = Vec::new();
        match event {
            Event::Hit(side) => {
                let name = if side == Side::Both { Name::Pats } else { Name::Pat };
                shots.push(self.shot(name, 0.16));
            }
            // Like stretching, but shorter and higher
            Event::Scratch => {
                let shot = self.shot(Name::Rub, 0.3);
                shots.push(Shot { rate: 1.7 * shot.rate, ..shot });
            }
            // One dry bit in the bowl or between the teeth
            Event::Crunch => {
                let shot = self.shot(Name::Pat, 0.3);
                shots.push(Shot { rate: 1.65 * shot.rate, ..shot });
            }
            Event::Changed { from, to } => {
                self.state = to;
                let falls = to == State::Doing(Clip::SpinFall);
                if to == State::Stretch {
                    shots.push(self.shot(Name::Rub, 0.1));
                } else if from == State::Stretch && !falls {
                    shots.push(self.shot(Name::Drop, 0.1));
                }
                if falls {
                    shots.push(self.shot(Name::Fall, 0.0));
                }
                if to == State::Doing(Clip::Sleep) {
                    self.asleep_since = now;
                }
            }
            Event::Meow { loud } => {
                let gap = if loud > 0.5 { 0.7 } else { 0.35 };
                let name = if loud > 0.5 {
                    self.meow = (self.meow + 1 + u8::from(self.random() >= 0.5)) % 4;
                    Name::Meow(self.meow)
                } else {
                    Name::Mew(u8::from(self.random() >= 0.5))
                };
                if now - self.last_meow >= gap {
                    self.last_meow = now;
                    let mut shot = self.shot(name, 0.1);
                    shot.rate *= self.voice();
                    shots.push(shot);
                }
            }
        }
        shots.retain(|shot| {
            let last = self.last.insert(shot.name, now);
            last.is_none_or(|last| now - last >= 0.04)
        });
        shots
    }

    fn looping(&self, now: f64) -> Option<Loop> {
        let rate = self.voice();
        match self.state {
            State::Doing(Clip::Purr360) | State::Petted => {
                Some(Loop { name: Name::Purr, rate, fade_in: 0.35, fade_out: 0.6 })
            }
            State::Doing(Clip::Roll) => Some(Loop { name: Name::Roll, rate: 1.0, fade_in: 0.08, fade_out: 0.12 }),
            State::Doing(Clip::Sleep) if now - self.asleep_since < SNORE_SECONDS => {
                Some(Loop { name: Name::Sleep, rate, fade_in: 1.2, fade_out: 1.6 })
            }
            _ => None,
        }
    }
}

/// Decoded, 16 bits per sample
struct Recording {
    samples: Arc<[i16]>,
    channels: u16,
    rate: u32,
}

impl Recording {
    fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }

    fn decode(file: &'static [u8]) -> symphonia::core::errors::Result<Self> {
        let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(file)), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("mp3");
        let mut format = symphonia::default::get_probe().probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )?;
        let unsupported = || symphonia::core::errors::Error::Unsupported("no audio");
        let track = format.default_track(TrackType::Audio).ok_or_else(unsupported)?;
        let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or_else(unsupported)?;
        let mut decoder =
            symphonia::default::get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default())?;
        let (mut samples, mut part) = (Vec::new(), Vec::<i16>::new());
        let (mut channels, mut rate) = (1, 0);
        while let Some(packet) = format.next_packet()? {
            let audio = decoder.decode(&packet)?;
            (channels, rate) = (audio.spec().channels().count() as u16, audio.spec().rate());
            audio.copy_to_vec_interleaved(&mut part);
            samples.extend_from_slice(&part);
        }
        Ok(Self { samples: samples.into(), channels, rate })
    }
}

struct Engine {
    // Before `engine`, so it's dropped first
    playing: Vec<Playing>,
    engine: IXAudio2,
    running: bool,
}

struct Playing {
    name: Name,
    repeats: bool,
    voice: IXAudio2SourceVoice,
    /// The voice reads from this
    _samples: Arc<[i16]>,
    started: f64,
    fade_in: f64,
    /// When it started to fade and for how long
    fade_out: Option<(f64, f64)>,
    volume: f64,
    ends: f64,
}

impl Drop for Playing {
    fn drop(&mut self) {
        // Waits until the voice no longer reads the samples
        unsafe { self.voice.DestroyVoice() };
    }
}

impl Engine {
    fn new() -> Result<Self> {
        /// `NTDDI_WIN10`
        const VERSION: u32 = 0x0A00_0000;
        let mut engine = None;
        unsafe { XAudio2CreateWithVersionInfo(&mut engine, 0, XAUDIO2_DEFAULT_PROCESSOR, VERSION)? };
        let engine: IXAudio2 = engine.ok_or_else(Error::empty)?;
        // The engine owns it and frees it
        let mut master = None;
        unsafe { engine.CreateMasteringVoice(&mut master, 0, 0, 0, None, None, AudioCategory_GameEffects)? };
        Ok(Self { playing: Vec::new(), engine, running: true })
    }

    fn play(&mut self, name: Name, recording: &Recording, rate: f64, fade_in: f64, now: f64) -> Result<()> {
        let align = recording.channels * 2;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: recording.channels,
            nSamplesPerSec: recording.rate,
            nAvgBytesPerSec: recording.rate * u32::from(align),
            nBlockAlign: align,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let samples = recording.samples.clone();
        let mut buffer = XAUDIO2_BUFFER {
            Flags: XAUDIO2_END_OF_STREAM,
            AudioBytes: size_of_val(&*samples) as u32,
            pAudioData: samples.as_ptr().cast(),
            ..Default::default()
        };
        let mut ends = now + recording.frames() as f64 / f64::from(recording.rate) / rate + 0.25;
        let repeats = name.repeats();
        if let Some((start, length)) = repeats {
            let frames = |seconds: f64| (seconds * f64::from(recording.rate)) as u32;
            buffer.PlayBegin = frames(start);
            buffer.LoopBegin = frames(start);
            buffer.LoopLength = frames(length).min(recording.frames() as u32 - buffer.LoopBegin);
            buffer.LoopCount = XAUDIO2_LOOP_INFINITE;
            ends = f64::MAX;
        }
        if !self.running {
            unsafe { self.engine.StartEngine()? };
            self.running = true;
        }
        let mut voice = None;
        unsafe { self.engine.CreateSourceVoice(&mut voice, &format, 0, 2.0, None, None, None)? };
        let voice = voice.ok_or_else(Error::empty)?;
        let volume = if fade_in > 0.0 { 0.0 } else { 1.0 };
        let playing = Playing {
            name,
            repeats: repeats.is_some(),
            voice,
            _samples: samples,
            started: now,
            fade_in,
            fade_out: None,
            volume,
            ends,
        };
        unsafe {
            playing.voice.SubmitSourceBuffer(&buffer, None)?;
            playing.voice.SetFrequencyRatio(rate as f32, XAUDIO2_COMMIT_NOW)?;
            playing.voice.SetVolume(volume as f32, XAUDIO2_COMMIT_NOW)?;
            playing.voice.Start(0, XAUDIO2_COMMIT_NOW)?;
        }
        self.playing.push(playing);
        Ok(())
    }

    fn update(&mut self, now: f64) {
        self.playing.retain(|p| now < p.ends);
        for p in &mut self.playing {
            let mut volume = if p.fade_in > 0.0 { ((now - p.started) / p.fade_in).min(1.0) } else { 1.0 };
            if let Some((since, seconds)) = p.fade_out {
                volume *= (-(now - since) / (seconds / 3.0)).exp();
            }
            if volume != p.volume {
                p.volume = volume;
                let _ = unsafe { p.voice.SetVolume(volume as f32, XAUDIO2_COMMIT_NOW) };
            }
        }
        if self.playing.is_empty() && self.running {
            unsafe { self.engine.StopEngine() };
            self.running = false;
        }
    }

    fn is_fading(&self, now: f64) -> bool {
        self.playing.iter().any(|p| p.fade_out.is_some() || now - p.started < p.fade_in)
    }
}

impl Playing {
    fn stop(&mut self, seconds: f64, now: f64) {
        if self.fade_out.is_none() {
            self.fade_out = Some((now, seconds));
            self.ends = now + seconds * 2.0;
        }
    }
}

/// Without sound for this long, the audio engine is closed
const KEEP_ENGINE: Duration = Duration::from_secs(30);

fn run(messages: &Receiver<Msg>, mut on: bool, fur: Fur) {
    // Never uninitialized: the thread lives as long as the app
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let start = Instant::now();
    let seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    let mut director = Director::new(fur, seed);
    let mut recordings = HashMap::<Name, Recording>::new();
    let mut engine: Option<Engine> = None;
    let mut visible = true;
    loop {
        let now = start.elapsed().as_secs_f64();
        let wait = match &engine {
            Some(e) if e.is_fading(now) => Some(Duration::from_millis(12)),
            Some(e) if !e.playing.is_empty() => Some(Duration::from_millis(100)),
            Some(_) => Some(KEEP_ENGINE),
            None => None,
        };
        let message = match wait {
            Some(wait) => messages.recv_timeout(wait),
            None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let now = start.elapsed().as_secs_f64();
        let mut shots = Vec::new();
        match message {
            Ok(Msg::Event(event)) => shots = director.on_event(event, now),
            Ok(Msg::Fur(fur)) => director.fur = fur,
            Ok(Msg::On(value)) => on = value,
            Ok(Msg::Visible(value)) => visible = value,
            Err(RecvTimeoutError::Timeout) if wait == Some(KEEP_ENGINE) => {
                engine = None;
                recordings.clear();
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }

        let wanted = director.looping(now).filter(|_| on && visible);
        if let Some(engine) = &mut engine {
            for p in &mut engine.playing {
                if !(on && visible) {
                    p.stop(0.05, now);
                } else if p.repeats && wanted.is_none_or(|w| w.name != p.name || w.rate == 0.0) {
                    let fade_out = match p.name {
                        Name::Purr => 0.6,
                        Name::Roll => 0.12,
                        _ => 1.6,
                    };
                    p.stop(fade_out, now);
                }
            }
        }
        if !(on && visible) {
            shots.clear();
        }
        let is_looping = |e: &Engine, l: &Loop| e.playing.iter().any(|p| p.name == l.name && p.fade_out.is_none());
        let start_loop = wanted.filter(|l| !engine.as_ref().is_some_and(|e| is_looping(e, l)));
        let sounds = shots.iter().map(|s| (s.name, s.rate, 0.0)).chain(start_loop.map(|l| (l.name, l.rate, l.fade_in)));
        for (name, rate, fade_in) in sounds {
            if let Err(err) = play(&mut engine, &mut recordings, name, rate, fade_in, now) {
                eprintln!("Couldn't play a sound. {err}");
                engine = None; // e.g. no speakers; tried again with the next sound
            }
        }
        if let Some(engine) = &mut engine {
            engine.update(now);
        }
    }
}

fn play(
    engine: &mut Option<Engine>,
    recordings: &mut HashMap<Name, Recording>,
    name: Name,
    rate: f64,
    fade_in: f64,
    now: f64,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let recording = match recordings.entry(name) {
        Entry::Occupied(known) => known.into_mut(),
        Entry::Vacant(new) => new.insert(Recording::decode(name.file())?),
    };
    let engine = match engine {
        Some(engine) => engine,
        None => engine.insert(Engine::new()?),
    };
    Ok(engine.play(name, recording, rate, fade_in, now)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Name; 14] = [
        Name::Pat,
        Name::Pats,
        Name::Rub,
        Name::Drop,
        Name::Fall,
        Name::Roll,
        Name::Purr,
        Name::Sleep,
        Name::Meow(0),
        Name::Meow(1),
        Name::Meow(2),
        Name::Meow(3),
        Name::Mew(0),
        Name::Mew(1),
    ];

    #[test]
    fn every_sound_decodes_and_loops_fit() {
        for name in ALL {
            let r = Recording::decode(name.file()).unwrap();
            let seconds = r.frames() as f64 / f64::from(r.rate);
            assert!(seconds > 0.05, "{name:?}: {seconds}");
            assert!(r.samples.iter().any(|s| s.unsigned_abs() > 1000), "{name:?} is silent");
            if let Some((start, length)) = name.repeats() {
                assert!(start + length <= seconds, "{name:?}: {seconds}");
            }
        }
    }

    fn change(from: State, to: State) -> Event {
        Event::Changed { from, to }
    }

    #[test]
    fn scratching_sounds_quick_but_not_too_fast_to_play() {
        let mut d = Director::new(Fur::Black, 5);
        for i in 0..200 {
            let shots = d.on_event(Event::Scratch, f64::from(i) * 0.17);
            // XAudio2 plays at most twice as fast
            assert!(matches!(shots[..], [Shot { name: Name::Rub, rate: 1.4..2.0 }]), "{shots:?}");
        }
    }

    #[test]
    fn picks_the_sounds_of_the_original() {
        let mut d = Director::new(Fur::Black, 7);
        let idle = State::Doing(Clip::Idle);
        let fall = State::Doing(Clip::SpinFall);
        let names = |shots: Vec<Shot>| shots.iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names(d.on_event(Event::Hit(Side::Both), 1.0)), [Name::Pats]);
        assert_eq!(names(d.on_event(Event::Hit(Side::Left), 1.0)), [Name::Pat]);
        assert_eq!(names(d.on_event(Event::Hit(Side::Right), 1.02)), []); // too soon
        assert_eq!(names(d.on_event(change(idle, State::Stretch), 2.0)), [Name::Rub]);
        assert_eq!(names(d.on_event(change(State::Stretch, idle), 3.0)), [Name::Drop]);
        assert_eq!(names(d.on_event(change(State::Stretch, fall), 4.0)), [Name::Fall]);
        for i in 0..200 {
            for shot in d.on_event(Event::Hit(Side::Left), 5.0 + f64::from(i)) {
                assert!((shot.rate - 1.0).abs() <= 0.08);
            }
        }
    }

    #[test]
    fn meows_keep_apart_and_never_repeat() {
        let mut d = Director::new(Fur::Orange, 99);
        let mut last = None;
        for i in 0..50 {
            let at = f64::from(i);
            let shots = d.on_event(Event::Meow { loud: 1.0 }, at);
            assert!(shots.len() == 1 && Some(shots[0].name) != last && (shots[0].rate / 0.88 - 1.0).abs() <= 0.05);
            last = Some(shots[0].name);
        }
        assert!(d.on_event(Event::Meow { loud: 1.0 }, 49.5).is_empty());
        assert!(matches!(d.on_event(Event::Meow { loud: 0.0 }, 60.0)[0].name, Name::Mew(_)));
    }

    #[test]
    fn breathes_only_at_the_start_of_a_nap() {
        let mut d = Director::new(Fur::Black, 1);
        assert_eq!(d.looping(0.0), None);
        d.on_event(change(State::Doing(Clip::LieDown), State::Doing(Clip::Sleep)), 10.0);
        assert_eq!(d.looping(12.0).unwrap().name, Name::Sleep);
        assert_eq!(d.looping(25.0), None);
        d.on_event(change(State::Doing(Clip::Idle), State::Doing(Clip::Purr360)), 30.0);
        assert_eq!(d.looping(60.0).unwrap().name, Name::Purr);
    }

    /// Run with `cargo test -- --ignored`: uses the speakers, very quietly
    #[test]
    #[ignore = "needs an audio device"]
    fn plays_on_this_computer() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut engine = Engine::new().unwrap();
        let recording = Recording::decode(Name::Purr.file()).unwrap();
        engine.play(Name::Purr, &recording, 1.06, 100.0, 0.0).unwrap();
        engine.update(0.5);
        thread::sleep(Duration::from_millis(300));
        engine.playing[0].stop(0.05, 0.5);
        engine.update(1.0);
        assert!(engine.playing.is_empty() && !engine.running);
    }
}
