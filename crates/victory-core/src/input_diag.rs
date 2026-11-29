//! Input diagnostics: lock-free counters every input path updates, read by the
//! perf panel, the periodic `input diagnostics` log line and the JSON dump.
//!
//! Counters are relaxed atomics (a few nanoseconds per input event), so they
//! are always on. What costs anything — the periodic summary, the JSON file and
//! the per-event path trace — runs only with `VICTORY_INPUT_DIAG=1` /
//! `VICTORY_INPUT_TRACE=1`.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Whether the periodic summary (and `VICTORY_INPUT_DIAG_FILE` dump) runs.
#[must_use]
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_INPUT_DIAG").is_some_and(|v| v != "0"))
}

/// Whether each input event's path is logged (bounded; see [`trace_allowed`]).
#[must_use]
pub fn trace_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_INPUT_TRACE").is_some_and(|v| v != "0"))
}

/// At most this many traced events per run, so a forgotten switch cannot flood the log.
const TRACE_BUDGET: u64 = 4096;
static TRACED: AtomicU64 = AtomicU64::new(0);

/// Whether one more event may be traced now.
#[must_use]
pub fn trace_allowed() -> bool {
    trace_enabled() && TRACED.fetch_add(1, Ordering::Relaxed) < TRACE_BUDGET
}

/// A running statistic in microseconds: count, last, exponential mean (1/16), max.
pub struct Stat {
    count: AtomicU64,
    last: AtomicU64,
    mean_x16: AtomicU64,
    max: AtomicU64,
}

impl Stat {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            count: AtomicU64::new(0),
            last: AtomicU64::new(0),
            mean_x16: AtomicU64::new(0),
            max: AtomicU64::new(0),
        }
    }

    pub fn record(&self, us: u64) {
        let n = self.count.fetch_add(1, Ordering::Relaxed);
        self.last.store(us, Ordering::Relaxed);
        self.max.fetch_max(us, Ordering::Relaxed);
        // Mean kept ×16 so the integer EWMA keeps precision; one writer per stat in practice,
        // a lost update between two writers only costs one sample.
        let old = self.mean_x16.load(Ordering::Relaxed);
        let new = if n == 0 { us * 16 } else { old - old / 16 + us };
        self.mean_x16.store(new, Ordering::Relaxed);
    }

    #[must_use]
    pub fn read(&self) -> StatSnapshot {
        StatSnapshot {
            count: self.count.load(Ordering::Relaxed),
            last_us: self.last.load(Ordering::Relaxed),
            mean_us: self.mean_x16.load(Ordering::Relaxed) / 16,
            max_us: self.max.load(Ordering::Relaxed),
        }
    }

    /// Clears the maximum (the summary reports the max of each period).
    pub fn reset_max(&self) {
        self.max.store(0, Ordering::Relaxed);
    }
}

impl Default for Stat {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatSnapshot {
    pub count: u64,
    pub last_us: u64,
    pub mean_us: u64,
    pub max_us: u64,
}

/// Where an input event came from. Only physical sources move the active device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Origin {
    PhysicalKeyboard = 0,
    PhysicalMouse = 1,
    /// A host controller read through XInput.
    XInputPad = 2,
    /// A PlayStation controller read through HID.
    HidPad = 3,
    /// `VICTORY_KEYS`, `VICTORY_KEYS_FILE`, `VICTORY_NATIVE_KEYS_FILE`, `VICTORY_AUTO_A`.
    Scripted = 4,
    /// A keyboard event the native relay re-sent as a pad source.
    Translated = 5,
}

impl Origin {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::PhysicalKeyboard => "keyboard",
            Self::PhysicalMouse => "mouse",
            Self::XInputPad => "xinput-pad",
            Self::HidPad => "hid-pad",
            Self::Scripted => "scripted",
            Self::Translated => "translated",
        }
    }
}

/// Every counter, grouped by stage of the pipeline.
pub struct Counters {
    // --- Host sampling (gameinput poll thread) ---
    /// Time between two host polls (target 8 ms).
    pub poll_interval: Stat,
    /// Time one host poll took (XInput, HID, GetAsyncKeyState, raw mouse).
    pub poll_cost: Stat,
    /// Polls that came more than twice the target interval after the previous one.
    pub late_polls: AtomicU64,

    // --- Title consumption ---
    /// Time between two of the title's stand-in pad reads (its input frame).
    pub title_frame: Stat,
    /// New pad reading published → first taken by the title.
    pub pad_latency: Stat,
    /// New keyboard reading published → first taken by the title.
    pub key_latency: Stat,
    /// Readings published between two looks by the title (input queue depth).
    pub pad_queue: Stat,
    pub key_queue: Stat,
    /// Taps held until the title looked ([`gameinput::Latch`]) — presses that would have been lost.
    pub latched_taps: AtomicU64,

    // --- Errors handed to the title ---
    pub err_disconnected: AtomicU64,
    pub err_reading_not_found: AtomicU64,
    pub err_reference_too_old: AtomicU64,
    pub connect_events: AtomicU64,
    pub disconnect_events: AtomicU64,
    /// `XUserFindForDevice` calls by the title (device → user pairing).
    pub user_for_device_calls: AtomicU64,

    // --- Native relay (keyboard_events) ---
    pub relay_events: AtomicU64,
    /// Key events sent as an active action's pad source.
    pub relay_translated: AtomicU64,
    /// Key events sent as an inactive menu action's pad source (prompt contract).
    pub relay_contract: AtomicU64,
    /// Raw keyboard events NOT forwarded because the key was already translated: each one
    /// would have been a second logical action for one physical press.
    pub relay_duplicates_blocked: AtomicU64,
    /// Raw keyboard events forwarded (key not bound to anything).
    pub relay_raw_forwarded: AtomicU64,
    /// Time spent translating one key event on the title's thread.
    pub relay_dispatch: Stat,
    /// Pad events sent from the title's own input thread (deferred steering / context work).
    pub relay_title_thread_sends: AtomicU64,

    // --- Device detection ---
    pub active_switches: AtomicU64,
    /// Keys from scripts / automation, never counted as the player's.
    pub synthetic_keys: AtomicU64,
    /// Mouse jitter below the switch threshold (not a device switch).
    pub ignored_mouse_jitter: AtomicU64,
    /// Bit per host slot: a pad is connected.
    pub connected_slots: AtomicU32,
    /// Two bits per host slot: 1 Xbox/XInput, 2 PlayStation, 3 generic.
    pub slot_families: AtomicU32,
    /// Microseconds (process clock) of the last physical input of each kind.
    pub last_keyboard_us: AtomicU64,
    pub last_mouse_us: AtomicU64,
    pub last_pad_us: AtomicU64,
    /// Current input context reported by the native relay (0 play, 1 menu, 2 map, 3 wheel, 4 scene).
    pub context: AtomicU32,
}

impl Counters {
    const fn new() -> Self {
        Self {
            poll_interval: Stat::new(),
            poll_cost: Stat::new(),
            late_polls: AtomicU64::new(0),
            title_frame: Stat::new(),
            pad_latency: Stat::new(),
            key_latency: Stat::new(),
            pad_queue: Stat::new(),
            key_queue: Stat::new(),
            latched_taps: AtomicU64::new(0),
            err_disconnected: AtomicU64::new(0),
            err_reading_not_found: AtomicU64::new(0),
            err_reference_too_old: AtomicU64::new(0),
            connect_events: AtomicU64::new(0),
            disconnect_events: AtomicU64::new(0),
            user_for_device_calls: AtomicU64::new(0),
            relay_events: AtomicU64::new(0),
            relay_translated: AtomicU64::new(0),
            relay_contract: AtomicU64::new(0),
            relay_duplicates_blocked: AtomicU64::new(0),
            relay_raw_forwarded: AtomicU64::new(0),
            relay_dispatch: Stat::new(),
            relay_title_thread_sends: AtomicU64::new(0),
            active_switches: AtomicU64::new(0),
            synthetic_keys: AtomicU64::new(0),
            ignored_mouse_jitter: AtomicU64::new(0),
            connected_slots: AtomicU32::new(0),
            slot_families: AtomicU32::new(0),
            last_keyboard_us: AtomicU64::new(0),
            last_mouse_us: AtomicU64::new(0),
            last_pad_us: AtomicU64::new(0),
            context: AtomicU32::new(0),
        }
    }
}

static COUNTERS: Counters = Counters::new();

/// The process's counters.
#[must_use]
pub fn counters() -> &'static Counters {
    &COUNTERS
}

/// Adds one to a counter.
pub fn bump(counter: &AtomicU64) {
    counter.fetch_add(1, Ordering::Relaxed);
}

/// Name of a [`Counters::context`] value.
#[must_use]
pub const fn context_name(context: u32) -> &'static str {
    match context {
        0 => "play",
        1 => "menu",
        2 => "map",
        3 => "wheel",
        4 => "scene",
        _ => "?",
    }
}

/// One line for the log and the perf panel.
#[must_use]
pub fn summary_line() -> String {
    let c = counters();
    let poll = c.poll_interval.read();
    let cost = c.poll_cost.read();
    let frame = c.title_frame.read();
    let pad = c.pad_latency.read();
    let key = c.key_latency.read();
    let pq = c.pad_queue.read();
    let kq = c.key_queue.read();
    let relay = c.relay_dispatch.read();
    let r = |a: &AtomicU64| a.load(Ordering::Relaxed);
    let ms = |us: u64| us as f64 / 1000.0;
    format!(
        "device={} pad={} ctx={} | poll {:.1}ms (max {:.1}, late {}) cost {:.2}ms | title frame {:.1}ms (max {:.1}) | \
         to-title pad {:.1}ms (max {:.1}) keys {:.1}ms (max {:.1}) | queue pad {}/{} keys {}/{} | \
         relay {} = {} actions + {} prompt + {} raw, {} duplicates blocked, dispatch {}us (max {}) | \
         errors disc {} nf {} old {} | switches {} synthetic {} jitter {} | user-for-device {}",
        crate::pad::active_device().name(),
        crate::pad::active_pad_family().name(),
        context_name(c.context.load(Ordering::Relaxed)),
        ms(poll.mean_us),
        ms(poll.max_us),
        r(&c.late_polls),
        ms(cost.mean_us),
        ms(frame.mean_us),
        ms(frame.max_us),
        ms(pad.mean_us),
        ms(pad.max_us),
        ms(key.mean_us),
        ms(key.max_us),
        pq.mean_us,
        pq.max_us,
        kq.mean_us,
        kq.max_us,
        r(&c.relay_events),
        r(&c.relay_translated),
        r(&c.relay_contract),
        r(&c.relay_raw_forwarded),
        r(&c.relay_duplicates_blocked),
        relay.mean_us,
        relay.max_us,
        r(&c.err_disconnected),
        r(&c.err_reading_not_found),
        r(&c.err_reference_too_old),
        r(&c.active_switches),
        r(&c.synthetic_keys),
        r(&c.ignored_mouse_jitter),
        r(&c.user_for_device_calls),
    )
}

/// The counters as JSON (no serde: a flat object of numbers and names).
#[must_use]
pub fn json() -> String {
    let c = counters();
    let r = |a: &AtomicU64| a.load(Ordering::Relaxed);
    let stat = |name: &str, s: StatSnapshot| {
        format!(
            "\"{name}\":{{\"count\":{},\"last_us\":{},\"mean_us\":{},\"max_us\":{}}}",
            s.count, s.last_us, s.mean_us, s.max_us
        )
    };
    let slots = c.connected_slots.load(Ordering::Relaxed);
    let families = c.slot_families.load(Ordering::Relaxed);
    let pads: Vec<String> = (0..4)
        .map(|i| {
            let family = crate::pad::PadFamily::from_bits((families >> (i * 2)) & 3);
            format!(
                "{{\"slot\":{i},\"connected\":{},\"family\":\"{}\"}}",
                slots & (1 << i) != 0,
                family.name()
            )
        })
        .collect();
    format!(
        "{{\"active_device\":\"{}\",\"pad_family\":\"{}\",\"prompts\":\"{}\",\"show_key_prompts\":{},\"context\":\"{}\",\
         \"pads\":[{}],{},{},{},{},{},{},{},{},\
         \"late_polls\":{},\"latched_taps\":{},\"err_disconnected\":{},\"err_reading_not_found\":{},\
         \"err_reference_too_old\":{},\"connect_events\":{},\"disconnect_events\":{},\"user_for_device_calls\":{},\
         \"relay_events\":{},\"relay_translated\":{},\"relay_contract\":{},\"relay_duplicates_blocked\":{},\
         \"relay_raw_forwarded\":{},\"relay_title_thread_sends\":{},{},\
         \"active_switches\":{},\"synthetic_keys\":{},\"ignored_mouse_jitter\":{},\
         \"last_keyboard_us\":{},\"last_mouse_us\":{},\"last_pad_us\":{}}}",
        crate::pad::active_device().name(),
        crate::pad::active_pad_family().name(),
        crate::pad::prompt_mode().as_str(),
        crate::pad::should_show_key_prompts(),
        context_name(c.context.load(Ordering::Relaxed)),
        pads.join(","),
        stat("poll_interval", c.poll_interval.read()),
        stat("poll_cost", c.poll_cost.read()),
        stat("title_frame", c.title_frame.read()),
        stat("pad_latency", c.pad_latency.read()),
        stat("key_latency", c.key_latency.read()),
        stat("pad_queue", c.pad_queue.read()),
        stat("key_queue", c.key_queue.read()),
        stat("relay_dispatch", c.relay_dispatch.read()),
        r(&c.late_polls),
        r(&c.latched_taps),
        r(&c.err_disconnected),
        r(&c.err_reading_not_found),
        r(&c.err_reference_too_old),
        r(&c.connect_events),
        r(&c.disconnect_events),
        r(&c.user_for_device_calls),
        r(&c.relay_events),
        r(&c.relay_translated),
        r(&c.relay_contract),
        r(&c.relay_duplicates_blocked),
        r(&c.relay_raw_forwarded),
        r(&c.relay_title_thread_sends),
        "\"schema\":1",
        r(&c.active_switches),
        r(&c.synthetic_keys),
        r(&c.ignored_mouse_jitter),
        r(&c.last_keyboard_us),
        r(&c.last_mouse_us),
        r(&c.last_pad_us),
    )
}

/// Resets the per-period maxima after a summary.
pub fn end_period() {
    let c = counters();
    for s in [
        &c.poll_interval,
        &c.poll_cost,
        &c.title_frame,
        &c.pad_latency,
        &c.key_latency,
        &c.pad_queue,
        &c.key_queue,
        &c.relay_dispatch,
    ] {
        s.reset_max();
    }
}

/// Starts the periodic summary once (no-op unless [`enabled`]): every 2 s one
/// `input diagnostics` log line, and the JSON written to `VICTORY_INPUT_DIAG_FILE` if set.
pub fn start_reporter() {
    static STARTED: OnceLock<()> = OnceLock::new();
    if !enabled() {
        return;
    }
    STARTED.get_or_init(|| {
        let file = std::env::var_os("VICTORY_INPUT_DIAG_FILE").map(std::path::PathBuf::from);
        let _ = std::thread::Builder::new()
            .name("input diagnostics".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    tracing::info!(target: "input_diag", "input diagnostics: {}", summary_line());
                    if let Some(file) = &file {
                        let tmp = file.with_extension("tmp");
                        if std::fs::write(&tmp, json()).is_ok() {
                            let _ = std::fs::rename(&tmp, file);
                        }
                    }
                    end_period();
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_tracks_last_mean_and_max() {
        let s = Stat::new();
        s.record(8_000);
        assert_eq!(
            s.read(),
            StatSnapshot {
                count: 1,
                last_us: 8_000,
                mean_us: 8_000,
                max_us: 8_000
            }
        );
        for _ in 0..200 {
            s.record(16_000);
        }
        let r = s.read();
        assert_eq!(r.max_us, 16_000);
        assert!(r.mean_us > 15_500 && r.mean_us <= 16_000, "{r:?}");
        s.reset_max();
        assert_eq!(s.read().max_us, 0);
    }

    #[test]
    fn json_is_one_object_and_summary_names_the_device() {
        let j = json();
        assert!(j.starts_with('{') && j.ends_with('}'));
        assert_eq!(j.matches('{').count(), j.matches('}').count());
        assert!(j.contains("\"active_device\""));
        assert!(summary_line().contains("device="));
    }
}
