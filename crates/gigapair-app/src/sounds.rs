//! Short sounds for what needs the user's attention: a finished transfer, a
//! request and an error. Marimba-like notes generated in code, so there are
//! no audio files or licenses. Only the app plays them (also from the tray);
//! the service and the CLI are silent.

use std::f32::consts::PI;
use std::time::{Duration, Instant};

use gigapair_core::api::Event;
use gigapair_core::types::{Direction, TransferInfo, TransferStatus};

const RATE: u32 = 44_100;
/// Volume of one note; the last two can overlap.
const LEVEL: f32 = 0.3;
const NOTE_SECS: f32 = 0.22;
const ATTACK_SECS: f32 = 0.008;
/// Sounds closer together than this count as one burst.
const BURST: Duration = Duration::from_secs(2);

/// In order of importance: within a burst, only a more important one plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sound {
    Sent,
    Received,
    Request,
    Error,
}

impl Sound {
    /// What to play for `ev`. `before` is the transfer as it was, if it was
    /// known and unfinished: only changes seen live make a sound.
    pub fn for_event(ev: &Event, before: Option<&TransferInfo>) -> Option<Self> {
        match ev {
            Event::IncomingRequest(_) | Event::PairRequest(_) => Some(Self::Request),
            Event::Transfer(t) => {
                let before = before?;
                match (t.status, t.direction) {
                    (TransferStatus::Completed, Direction::Send) => Some(Self::Sent),
                    (TransferStatus::Completed, Direction::Receive) => Some(Self::Received),
                    (TransferStatus::Failed, _) | (TransferStatus::Rejected, Direction::Send) => {
                        Some(Self::Error)
                    }
                    // Waiting for the user to allow a relay.
                    _ if t.relay_question.is_some() && before.relay_question.is_none() => {
                        Some(Self::Request)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Notes as (frequency in Hz, start in seconds).
    fn notes(self) -> &'static [(f32, f32)] {
        match self {
            Self::Sent => &[(523., 0.), (784., 0.1)],
            Self::Received => &[(523., 0.), (659., 0.09), (784., 0.18)],
            Self::Request => &[(659., 0.), (880., 0.13), (659., 0.36), (880., 0.49)],
            Self::Error => &[(349., 0.), (262., 0.15)],
        }
    }

    #[cfg(any(not(windows), test))]
    fn name(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Received => "received",
            Self::Request => "request",
            Self::Error => "error",
        }
    }

    /// The sound as a 16-bit mono WAV file.
    fn wav(self) -> Vec<u8> {
        let notes = self.notes();
        let last = notes.iter().map(|n| n.1).fold(0., f32::max);
        let count = ((last + NOTE_SECS + 0.05) * RATE as f32) as usize;
        let data_len = (count * 2) as u32;
        let mut out = Vec::with_capacity(44 + count * 2);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&RATE.to_le_bytes());
        out.extend_from_slice(&(RATE * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..count {
            let t = i as f32 / RATE as f32;
            let v: f32 = notes
                .iter()
                .map(|&(hz, start)| {
                    // The body of the note and the faint high tone of a bar
                    // being struck.
                    tone(hz, t - start, NOTE_SECS)
                        + 0.12 * tone(hz * 2.76, t - start, NOTE_SECS / 2.)
                })
                .sum();
            let sample = (v * LEVEL).clamp(-1., 1.) * f32::from(i16::MAX);
            out.extend_from_slice(&(sample as i16).to_le_bytes());
        }
        out
    }
}

/// A triangle wave that rises quickly and dies away within `secs`.
fn tone(hz: f32, t: f32, secs: f32) -> f32 {
    if t < 0. || t >= secs {
        return 0.;
    }
    let envelope = if t < ATTACK_SECS {
        t / ATTACK_SECS
    } else {
        // To -70 dB at the end, so it stops without a click.
        10f32.powf(-3.5 * (t - ATTACK_SECS) / (secs - ATTACK_SECS))
    };
    (2. * PI * hz * t).sin().asin() * 2. / PI * envelope
}

/// Joins bursts: several transfers finishing together sound once.
#[derive(Default)]
pub struct Player {
    last: Option<(Instant, Sound)>,
}

impl Player {
    pub fn play(&mut self, sound: Sound) {
        if self.should_play(sound, Instant::now()) {
            tracing::debug!(?sound, "playing a sound");
            // Off the UI thread: generating and starting it takes a moment.
            std::thread::spawn(move || {
                if let Err(e) = output(sound) {
                    tracing::debug!("sound not played: {e}");
                }
            });
        }
    }

    fn should_play(&mut self, sound: Sound, now: Instant) -> bool {
        if let Some((at, last)) = self.last
            && now.duration_since(at) < BURST
            && sound <= last
        {
            return false;
        }
        self.last = Some((now, sound));
        true
    }
}

#[cfg(windows)]
fn output(sound: Sound) -> std::io::Result<()> {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYSTEM};
    let wav = sound.wav();
    // SAFETY: with SND_MEMORY the pointer is a WAV image, not a name. The
    // call is synchronous, so `wav` outlives the playback.
    let ok = unsafe {
        PlaySoundW(
            wav.as_ptr().cast(),
            std::ptr::null_mut(),
            SND_MEMORY | SND_NODEFAULT | SND_SYSTEM,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::other("Windows could not play it"));
    }
    Ok(())
}

/// macOS and Linux: the system's own player, which needs a file.
#[cfg(not(windows))]
fn output(sound: Sound) -> std::io::Result<()> {
    use std::process::{Command, Stdio};

    #[cfg(target_os = "macos")]
    const PLAYERS: &[&str] = &["afplay"];
    // PipeWire, PulseAudio, plain ALSA.
    #[cfg(not(target_os = "macos"))]
    const PLAYERS: &[&str] = &["pw-play", "paplay", "aplay"];

    let dir = gigapair_core::dirs::AppDirs::from_env()
        .map_err(std::io::Error::other)?
        .data
        .join("sounds");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(format!("{}.wav", sound.name()));
    let wav = sound.wav();
    if std::fs::read(&file).ok().as_ref() != Some(&wav) {
        std::fs::write(&file, &wav)?;
    }
    for player in PLAYERS {
        let done = Command::new(player)
            .arg(&file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if done.is_ok_and(|s| s.success()) {
            return Ok(());
        }
    }
    Err(std::io::Error::other(format!(
        "none of these worked: {}",
        PLAYERS.join(", ")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transfer(direction: Direction, status: TransferStatus) -> TransferInfo {
        TransferInfo {
            id: "1".into(),
            direction,
            peer_id: String::new(),
            peer_name: "bob".into(),
            status,
            label: "a.bin".into(),
            total_bytes: 1,
            done_bytes: 0,
            file_count: 1,
            speed_bps: 0,
            eta_secs: None,
            stats: None,
            speed_samples: Vec::new(),
            conn: None,
            relay_question: None,
            error: None,
            note: None,
            dest_dir: None,
            created_at: 0,
            finished_at: None,
        }
    }

    #[test]
    fn sounds_for_transfers() {
        use {Direction::*, TransferStatus::*};
        let sound = |direction, status| {
            Sound::for_event(
                &Event::Transfer(transfer(direction, status)),
                Some(&transfer(direction, Transferring)),
            )
        };
        assert_eq!(sound(Send, Completed), Some(Sound::Sent));
        assert_eq!(sound(Receive, Completed), Some(Sound::Received));
        assert_eq!(sound(Send, Failed), Some(Sound::Error));
        assert_eq!(sound(Receive, Failed), Some(Sound::Error));
        assert_eq!(sound(Send, Rejected), Some(Sound::Error));
        // What the user did, or what isn't over, is silent.
        assert_eq!(sound(Receive, Rejected), None);
        assert_eq!(sound(Send, Cancelled), None);
        assert_eq!(sound(Send, Paused), None);
        assert_eq!(sound(Send, Transferring), None);
        // Finished before the app was looking.
        let done = Event::Transfer(transfer(Send, Completed));
        assert_eq!(Sound::for_event(&done, None), None);
        let request = Event::IncomingRequest(transfer(Receive, PendingAccept));
        assert_eq!(Sound::for_event(&request, None), Some(Sound::Request));
    }

    #[test]
    fn a_burst_sounds_once_unless_more_important() {
        let mut p = Player::default();
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        assert!(p.should_play(Sound::Sent, ms(0)));
        assert!(!p.should_play(Sound::Sent, ms(500)));
        assert!(p.should_play(Sound::Error, ms(600)));
        assert!(!p.should_play(Sound::Sent, ms(700)));
        assert!(p.should_play(Sound::Sent, ms(2700)));
    }

    #[test]
    fn wav_files_are_valid_and_do_not_clip() {
        for s in [Sound::Sent, Sound::Received, Sound::Request, Sound::Error] {
            let w = s.wav();
            let le = |at: usize| u32::from_le_bytes([w[at], w[at + 1], w[at + 2], w[at + 3]]);
            assert_eq!(le(4) as usize, w.len() - 8, "{}", s.name());
            assert_eq!(le(40) as usize, w.len() - 44, "{}", s.name());
            let peak = w[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b).unsigned_abs())
                .max()
                .unwrap();
            assert!((5_000..25_000).contains(&peak), "{}: {peak}", s.name());
            assert_eq!(w[w.len() - 2..], [0, 0], "ends in silence");
        }
    }

    /// Plays every sound, to listen to them:
    /// `cargo test -p gigapair-app hear -- --ignored`
    #[test]
    #[ignore = "makes noise"]
    fn hear_them() {
        for s in [Sound::Sent, Sound::Received, Sound::Request, Sound::Error] {
            output(s).unwrap();
            std::thread::sleep(Duration::from_millis(600));
        }
    }
}
