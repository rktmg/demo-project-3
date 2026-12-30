//! The MIDI page's options: the input channel, MIDI clock output and MIDI thru.
//!
//! * `MidiOptions` is what is saved (`midi-options.json` in the settings folder, see `settings_io`).
//! * `ClockGen` is the pure scheduler of MIDI clock: given the time, the tempo and whether the transport plays it says which
//!   bytes are due (Start / Continue / 24 ticks per quarter note / Stop). It has no clock of its own, so the timing is tested
//!   with made-up instants.
//! * `thru_targets` decides which outputs thru and clock go to: never an output that is also an enabled input (a loopback
//!   would feed the message back in) and never an output that a track already sends its notes to (the note would sound twice).
//! * `ClockThread` runs `ClockGen` against the real clock and sends through `MidiOut`.

use crate::midi_out::MidiOut;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// MIDI real-time bytes.
pub const CLOCK: u8 = 0xF8;
pub const START: u8 = 0xFA;
pub const CONTINUE: u8 = 0xFB;
pub const STOP: u8 = 0xFC;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct MidiOptions {
    /// 0 = every channel, else 1..16: only this channel reaches the instrument, the recording and thru.
    pub channel: u8,
    pub send_clock: bool,
    pub thru: bool,
}

impl MidiOptions {
    pub fn with_channel(mut self, c: u8) -> Self {
        self.channel = c.min(16);
        self
    }

    /// True when a channel message with this status byte passes the channel option.
    pub fn passes_channel(&self, status: u8) -> bool {
        self.channel == 0 || (status & 0x0f) + 1 == self.channel
    }
}

/// The MIDI outputs thru and clock may use: present ports, minus loopbacks (same name as an enabled input, or the system's
/// "Midi Through" port) and minus the ports in `routed` (outputs a track already plays to).
pub fn thru_targets(
    outputs: &[(String, String, bool)], // (id, name, present)
    enabled_input_names: &[String],
    routed: &[String],
) -> Vec<String> {
    outputs
        .iter()
        .filter(|(id, name, present)| {
            *present
                && !routed.contains(id)
                && !enabled_input_names.iter().any(|n| n == name)
                && !name.to_ascii_lowercase().contains("midi through")
        })
        .map(|(id, _, _)| id.clone())
        .collect()
}

/// One real-time message the clock generator wants sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockMsg {
    Start,
    Continue,
    Tick,
    Stop,
}

impl ClockMsg {
    pub fn byte(self) -> u8 {
        match self {
            ClockMsg::Start => START,
            ClockMsg::Continue => CONTINUE,
            ClockMsg::Tick => CLOCK,
            ClockMsg::Stop => STOP,
        }
    }
}

/// 24 ticks per quarter note. The next tick is scheduled from the previous *scheduled* time (not from when it was sent), so
/// the average rate does not drift however late the polling thread runs; the tempo is read for each tick, so a tempo change
/// bends the spacing smoothly.
#[derive(Default)]
pub struct ClockGen {
    running: bool,
    next: Option<Instant>,
}

/// More ticks than this in one call means the thread was stalled (suspend, debugger): resynchronise instead of bursting.
const MAX_CATCH_UP: u32 = 48;

impl ClockGen {
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// `playing`: the transport runs and the clock is switched on. `at_start`: the transport began at the start of the song
    /// (Start) rather than somewhere in the middle (Continue). An unusable tempo sends no ticks.
    pub fn update(
        &mut self,
        now: Instant,
        playing: bool,
        bpm: f64,
        at_start: bool,
        out: &mut Vec<ClockMsg>,
    ) {
        if !playing {
            if self.running {
                self.running = false;
                self.next = None;
                out.push(ClockMsg::Stop);
            }
            return;
        }
        if !self.running {
            self.running = true;
            self.next = Some(now);
            out.push(if at_start {
                ClockMsg::Start
            } else {
                ClockMsg::Continue
            });
        }
        if !bpm.is_finite() || bpm <= 0.0 {
            return;
        }
        let period = Duration::from_secs_f64(60.0 / (bpm.clamp(20.0, 400.0) * 24.0));
        let mut next = self.next.unwrap_or(now);
        let mut sent = 0;
        while next <= now {
            if sent == MAX_CATCH_UP {
                next = now; // stalled: carry on from here
                break;
            }
            out.push(ClockMsg::Tick);
            sent += 1;
            next += period;
        }
        self.next = Some(next);
    }
}

/// What the shell tells the clock thread each frame.
pub struct ClockShared {
    pub enabled: AtomicBool,
    pub playing: AtomicBool,
    pub at_start: AtomicBool,
    bpm_milli: AtomicU32,
    pub targets: Mutex<Vec<String>>,
    alive: AtomicBool,
}

impl ClockShared {
    pub fn set_bpm(&self, bpm: f64) {
        self.bpm_milli
            .store((bpm.clamp(0.0, 4_000_000.0) * 1000.0) as u32, Relaxed);
    }
    pub fn bpm(&self) -> f64 {
        self.bpm_milli.load(Relaxed) as f64 / 1000.0
    }
}

pub struct ClockThread {
    pub shared: Arc<ClockShared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl ClockThread {
    pub fn spawn(out: Arc<MidiOut>) -> ClockThread {
        let shared = Arc::new(ClockShared {
            enabled: AtomicBool::new(false),
            playing: AtomicBool::new(false),
            at_start: AtomicBool::new(true),
            bpm_milli: AtomicU32::new(120_000),
            targets: Mutex::new(Vec::new()),
            alive: AtomicBool::new(true),
        });
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("yamaar-midi-clock".into())
            .spawn(move || {
                let mut gen = ClockGen::default();
                let mut msgs = Vec::new();
                while s.alive.load(Acquire) {
                    msgs.clear();
                    let on = s.enabled.load(Acquire) && s.playing.load(Acquire);
                    gen.update(
                        Instant::now(),
                        on,
                        s.bpm(),
                        s.at_start.load(Acquire),
                        &mut msgs,
                    );
                    if !msgs.is_empty() {
                        let t = s.targets.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        for m in &msgs {
                            for id in &t {
                                out.send(id, &[m.byte()]);
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                // leaving while running: tell the receivers to stop
                msgs.clear();
                gen.update(Instant::now(), false, 120.0, true, &mut msgs);
                let t = s.targets.lock().unwrap_or_else(|e| e.into_inner()).clone();
                for m in &msgs {
                    for id in &t {
                        out.send(id, &[m.byte()]);
                    }
                }
            })
            .ok();
        ClockThread { shared, thread }
    }
}

impl Drop for ClockThread {
    fn drop(&mut self) {
        self.shared.alive.store(false, Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks(v: &[ClockMsg]) -> usize {
        v.iter().filter(|m| **m == ClockMsg::Tick).count()
    }

    /// Polls every `step` ms for `secs` seconds and returns everything that was sent.
    fn run(
        gen: &mut ClockGen,
        t0: Instant,
        from_ms: u64,
        to_ms: u64,
        step: u64,
        bpm: f64,
    ) -> Vec<ClockMsg> {
        let mut v = Vec::new();
        let mut ms = from_ms;
        while ms < to_ms {
            gen.update(t0 + Duration::from_millis(ms), true, bpm, true, &mut v);
            ms += step;
        }
        v
    }

    #[test]
    fn start_then_24_ticks_per_quarter_note_at_the_tempo() {
        let t0 = Instant::now();
        let mut g = ClockGen::default();
        // 120 BPM = 2 quarter notes a second = 48 ticks a second
        let v = run(&mut g, t0, 0, 1000, 1, 120.0);
        assert_eq!(v[0], ClockMsg::Start);
        assert_eq!(ticks(&v), 48);
        // 90 BPM for another second: 36 ticks
        let mut g = ClockGen::default();
        assert_eq!(ticks(&run(&mut g, t0, 0, 1000, 1, 90.0)), 36);
    }

    #[test]
    fn it_does_not_drift_over_a_long_run_and_a_slow_poll_does_not_change_the_rate() {
        let t0 = Instant::now();
        let mut g = ClockGen::default();
        let n = ticks(&run(&mut g, t0, 0, 60_000, 1, 133.0));
        let want = 60.0 * 133.0 / 60.0 * 24.0; // 3192
        assert!((n as f64 - want).abs() <= 1.0, "{n} vs {want}");
        // polled only every 16 ms (a coarse timer): same number of ticks, sent in small groups
        let mut g = ClockGen::default();
        let n = ticks(&run(&mut g, t0, 0, 60_000, 16, 133.0));
        assert!((n as f64 - want).abs() <= 1.0, "{n} vs {want}");
    }

    #[test]
    fn stop_sends_stop_once_and_no_more_ticks_continue_is_used_mid_song() {
        let t0 = Instant::now();
        let mut g = ClockGen::default();
        let mut v = Vec::new();
        g.update(t0, true, 120.0, false, &mut v);
        assert_eq!(v[0], ClockMsg::Continue);
        v.clear();
        g.update(t0 + Duration::from_millis(30), false, 120.0, true, &mut v);
        g.update(t0 + Duration::from_millis(60), false, 120.0, true, &mut v);
        assert_eq!(v, vec![ClockMsg::Stop], "one Stop, then silence");
        assert!(!g.is_running());
        // playing again starts a fresh Start
        v.clear();
        g.update(t0 + Duration::from_millis(100), true, 120.0, true, &mut v);
        assert_eq!(v[0], ClockMsg::Start);
    }

    #[test]
    fn a_tempo_change_bends_the_spacing_and_a_stall_does_not_burst() {
        let t0 = Instant::now();
        let mut g = ClockGen::default();
        let a = ticks(&run(&mut g, t0, 0, 1000, 1, 60.0)); // 24 ticks
        let b = ticks(&run(&mut g, t0, 1000, 2000, 1, 120.0)); // 48 ticks
        assert!(
            (a as i32 - 24).abs() <= 1 && (b as i32 - 48).abs() <= 1,
            "{a} {b}"
        );
        // a 10 s stall sends at most one burst, then goes on at the normal rate
        let mut v = Vec::new();
        g.update(t0 + Duration::from_secs(12), true, 120.0, true, &mut v);
        assert!(ticks(&v) <= MAX_CATCH_UP as usize);
        v.clear();
        g.update(
            t0 + Duration::from_millis(12_010),
            true,
            120.0,
            true,
            &mut v,
        );
        assert!(ticks(&v) <= 1);
    }

    #[test]
    fn a_bad_tempo_sends_no_ticks() {
        let t0 = Instant::now();
        let mut g = ClockGen::default();
        for bpm in [0.0, -5.0, f64::NAN, f64::INFINITY] {
            let mut v = Vec::new();
            g.update(t0 + Duration::from_secs(5), true, bpm, true, &mut v);
            assert_eq!(ticks(&v), 0, "{bpm}");
        }
    }

    #[test]
    fn the_channel_option_lets_one_channel_through() {
        let all = MidiOptions::default();
        assert!(all.passes_channel(0x90) && all.passes_channel(0x9F));
        let c3 = MidiOptions::default().with_channel(3);
        assert!(c3.passes_channel(0x92) && c3.passes_channel(0x82) && !c3.passes_channel(0x90));
        assert_eq!(MidiOptions::default().with_channel(99).channel, 16);
    }

    #[test]
    fn thru_never_loops_back_and_never_doubles_a_routed_output() {
        let outs = vec![
            ("a".to_string(), "Synth".to_string(), true),
            ("b".to_string(), "Keys".to_string(), true), // same name as an enabled input: a loopback
            ("c".to_string(), "Midi Through Port-0".to_string(), true),
            ("d".to_string(), "Drums".to_string(), true), // a track plays to it already
            ("e".to_string(), "Unplugged".to_string(), false),
            ("f".to_string(), "Rack".to_string(), true),
        ];
        let t = thru_targets(&outs, &["Keys".to_string()], &["d".to_string()]);
        assert_eq!(t, vec!["a", "f"]);
    }

    #[test]
    fn the_clock_thread_sends_to_the_targets_and_stops_them_when_dropped() {
        use std::sync::mpsc::channel;
        struct Sink(std::sync::mpsc::Sender<Vec<u8>>);
        impl yamaar_midi_io::OutputHandle for Sink {
            fn send(&mut self, b: &[u8]) -> bool {
                self.0.send(b.to_vec()).is_ok()
            }
            fn lost(&self) -> bool {
                false
            }
        }
        let (tx, rx) = channel();
        let out = Arc::new(MidiOut::new());
        out.open("p", Box::new(Sink(tx)));
        let c = ClockThread::spawn(out.clone());
        c.shared.set_bpm(240.0); // 96 ticks a second
        *c.shared.targets.lock().unwrap() = vec!["p".into()];
        c.shared.enabled.store(true, Release);
        c.shared.playing.store(true, Release);
        std::thread::sleep(Duration::from_millis(300));
        drop(c);
        drop(out);
        let all: Vec<Vec<u8>> = rx.try_iter().collect();
        assert_eq!(all.first(), Some(&vec![START]));
        assert_eq!(
            all.last(),
            Some(&vec![STOP]),
            "dropping the clock stops the receivers"
        );
        let n = all.iter().filter(|m| **m == vec![CLOCK]).count();
        assert!(
            (20..=40).contains(&n),
            "{n} ticks in 300 ms at 240 BPM (~29)"
        );
    }
}
