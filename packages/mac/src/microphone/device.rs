//! The default input through cpal. cpal sets the device's physical format whenever the device offers
//! one that fits the request, and the first that fits may not be the one in use; so the sound is asked
//! for in a sample type the device does not offer, which leaves the device as it is while the system
//! converts. Rate and channels are the device's own, and the buffer size is left to the device.

use std::fmt;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use coreaudio::audio_unit::audio_format::LinearPcmFlags;
use coreaudio::audio_unit::macos_helpers::{find_matching_physical_format, get_default_device_id};
use coreaudio::audio_unit::{SampleFormat as Bits, StreamFormat};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, FromSample, SizedSample, StreamConfig};
use dove_agent::ports::{Captured, Microphone, MicrophoneError, SoundFormat};
use dove_runtime::ear::{self, Capture, MicrophoneFault, RATE_HZ, Sound};

use super::convert::{Converter, Pieces, Silence, Verdict};

/// Pieces waiting for conversion; cpal hands about 10 ms at a time, so this is a few seconds.
const WAITING: usize = 256;
const STOP_POLL: Duration = Duration::from_millis(20);
/// The most `stop` waits for the last sound; past it, what was left is dropped.
const LAST_WAIT: Duration = Duration::from_millis(250);

type Hear = Box<dyn Fn(Captured) + Send + Sync>;

/// Says what is heard until closed, and never after `close` returns.
struct Gate(Mutex<Option<Hear>>);

impl Gate {
    fn tell(&self, captured: Captured) {
        let hear = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(hear) = hear.as_ref() {
            hear(captured);
        }
    }

    fn close(&self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
    }
}

enum Piece<T> {
    Sound(Vec<T>),
    Trouble(ErrorKind),
}

struct Running {
    gate: Arc<Gate>,
    stop: mpsc::Sender<()>,
    done: Receiver<()>,
}

#[derive(Default)]
pub struct MacMicrophone {
    running: Option<Running>,
}

impl fmt::Debug for MacMicrophone {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MacMicrophone")
            .field("open", &self.running.is_some())
            .finish()
    }
}

impl Microphone for MacMicrophone {
    fn start(&mut self, format: SoundFormat, hear: Hear) -> Result<(), MicrophoneError> {
        self.stop();
        let gate = Arc::new(Gate(Mutex::new(Some(hear))));
        let (stop, stopped) = mpsc::channel();
        let (finished, done) = mpsc::channel();
        let shared = Arc::clone(&gate);
        // Opening may wait while the system asks the person, so it happens on this thread too.
        thread::Builder::new()
            .name("dove-microphone".to_owned())
            .spawn(move || {
                let asked_to_stop = || !matches!(stopped.try_recv(), Err(TryRecvError::Empty));
                serve(format, &|captured| shared.tell(captured), &asked_to_stop);
                // `stop` may have stopped waiting.
                match finished.send(()) {
                    Ok(()) | Err(_) => {}
                }
            })
            .map_err(|_| MicrophoneError::Unavailable)?;
        self.running = Some(Running { gate, stop, done });
        Ok(())
    }

    /// The thread closes the device, hands over the last sound, however short, then ends; after that,
    /// or after `LAST_WAIT`, nothing more is heard.
    fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            // A thread that already ended has closed the microphone itself.
            match running.stop.send(()) {
                Ok(()) | Err(_) => {}
            }
            match running.done.recv_timeout(LAST_WAIT) {
                Ok(()) | Err(_) => {}
            }
            running.gate.close();
        }
    }
}

impl Drop for MacMicrophone {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The same device for the new engine's ear: on until the `Capture` is dropped, each piece timed by
/// when its last sample came.
#[derive(Clone, Copy, Debug, Default)]
pub struct MacCapture;

impl ear::Microphone for MacCapture {
    fn capture(&self) -> Capture {
        let (capture, tap) = ear::capture();
        let spawned = thread::Builder::new()
            .name("dove-microphone".to_owned())
            .spawn(move || {
                let format = SoundFormat { rate_hz: RATE_HZ };
                let tell = |captured| {
                    tap.tell(timed(captured));
                };
                serve(format, &tell, &|| tap.closed());
            });
        // With no thread the tap is dropped, which the listener hears as an unavailable microphone.
        match spawned {
            Ok(_) | Err(_) => {}
        }
        capture
    }
}

fn timed(captured: Captured) -> ear::Captured {
    match captured {
        Captured::Sound(bytes) => {
            let now = Instant::now();
            let samples = bytes.len() / 2;
            let at = now.checked_sub(ear::lasting(samples)).unwrap_or(now);
            Sound::new(bytes, at).map_or(
                ear::Captured::Failed(MicrophoneFault::Unavailable),
                ear::Captured::Sound,
            )
        }
        Captured::Failed(error) => ear::Captured::Failed(match error {
            MicrophoneError::NotAllowed => MicrophoneFault::NotAllowed,
            MicrophoneError::Silent => MicrophoneFault::Silent,
            MicrophoneError::NoDevice => MicrophoneFault::NoDevice,
            MicrophoneError::Unavailable => MicrophoneFault::Unavailable,
        }),
    }
}

type Tell<'a> = &'a dyn Fn(Captured);
type Stopped<'a> = &'a dyn Fn() -> bool;

fn serve(format: SoundFormat, tell: Tell<'_>, stopped: Stopped<'_>) {
    let ended = open().and_then(|(device, config, kind)| match kind {
        Kind::F32 => listen::<f32>(&device, &config, format, tell, stopped),
        Kind::I32 => listen::<i32>(&device, &config, format, tell, stopped),
        Kind::I16 => listen::<i16>(&device, &config, format, tell, stopped),
    });
    if let Err(error) = ended {
        tell(Captured::Failed(error));
    }
}

enum Kind {
    F32,
    I32,
    I16,
}

fn open() -> Result<(cpal::Device, StreamConfig, Kind), MicrophoneError> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or(MicrophoneError::NoDevice)?;
    let own = device.default_input_config().map_err(|e| failure(&e))?;
    let config = StreamConfig {
        channels: own.channels(),
        sample_rate: own.sample_rate(),
        buffer_size: BufferSize::Default,
    };
    let id = get_default_device_id(true).ok_or(MicrophoneError::NoDevice)?;
    let offered = |bits| {
        let wanted = StreamFormat {
            sample_rate: f64::from(config.sample_rate),
            sample_format: bits,
            flags: LinearPcmFlags::empty(),
            channels: u32::from(config.channels),
        };
        find_matching_physical_format(id, wanted).is_some()
    };
    let kind = if !offered(Bits::F32) {
        Kind::F32
    } else if !offered(Bits::I32) {
        Kind::I32
    } else if !offered(Bits::I16) {
        Kind::I16
    } else {
        // Every type would let cpal change a device other apps are using.
        return Err(MicrophoneError::Unavailable);
    };
    Ok((device, config, kind))
}

fn listen<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    format: SoundFormat,
    tell: Tell<'_>,
    stopped: Stopped<'_>,
) -> Result<(), MicrophoneError>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let (pieces, inbox) = mpsc::sync_channel::<Piece<T>>(WAITING);
    let broken = pieces.clone();
    let stream = device
        .build_input_stream::<T, _, _>(
            *config,
            move |samples: &[T], _| hand_on(&pieces, Piece::Sound(samples.to_vec())),
            move |error: cpal::Error| hand_on(&broken, Piece::Trouble(error.kind())),
            None,
        )
        .map_err(|e| failure(&e))?;
    // A stop while the device was opening: it is never started.
    if stopped() {
        return Ok(());
    }
    stream.play().map_err(|e| failure(&e))?;
    let mut line = Line {
        converter: Converter::new(config.sample_rate, config.channels, format.rate_hz),
        silence: Silence::new(config.sample_rate, config.channels),
        pieces: Pieces::new(format.rate_hz),
    };
    while !stopped() {
        match inbox.recv_timeout(STOP_POLL) {
            Ok(piece) => line.take(piece, tell)?,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(MicrophoneError::Unavailable),
        }
    }
    drop(stream);
    for piece in inbox.try_iter() {
        line.take(piece, tell)?;
    }
    line.finish(tell);
    Ok(())
}

struct Line {
    converter: Converter,
    silence: Silence,
    pieces: Pieces,
}

impl Line {
    fn take<T>(&mut self, piece: Piece<T>, tell: Tell<'_>) -> Result<(), MicrophoneError>
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        let samples: Vec<f32> = match piece {
            Piece::Sound(samples) => samples.into_iter().map(f32::from_sample_).collect(),
            Piece::Trouble(kind) => {
                return trouble(kind).map_or(Ok(()), Err);
            }
        };
        if self.silence.watch(&samples) == Verdict::Zeros {
            return Err(MicrophoneError::Silent);
        }
        if let Some(sound) = self.pieces.push(&self.converter.push(&samples)) {
            tell(Captured::Sound(sound));
        }
        Ok(())
    }

    fn finish(&mut self, tell: Tell<'_>) {
        if !self.silence.heard() {
            tell(Captured::Failed(MicrophoneError::Silent));
            return;
        }
        let tail = self.converter.finish();
        let last = self
            .pieces
            .push(&tail)
            .into_iter()
            .chain(self.pieces.finish());
        for sound in last {
            tell(Captured::Sound(sound));
        }
    }
}

/// The only work the sound callback does: a full queue drops the piece rather than make it wait.
fn hand_on<T>(pieces: &SyncSender<Piece<T>>, piece: Piece<T>) {
    match pieces.try_send(piece) {
        Ok(()) | Err(_) => {}
    }
}

/// What a problem the running stream reports means: `None` for one it goes on through.
pub fn trouble(kind: ErrorKind) -> Option<MicrophoneError> {
    let goes_on = matches!(
        kind,
        ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied
    );
    (!goes_on).then(|| failure_kind(kind))
}

fn failure(error: &cpal::Error) -> MicrophoneError {
    failure_kind(error.kind())
}

/// cpal may add kinds; one not named here ends the sound rather than pass unseen.
fn failure_kind(kind: ErrorKind) -> MicrophoneError {
    if matches!(kind, ErrorKind::PermissionDenied) {
        MicrophoneError::NotAllowed
    } else if matches!(kind, ErrorKind::DeviceNotAvailable) {
        MicrophoneError::NoDevice
    } else {
        MicrophoneError::Unavailable
    }
}
