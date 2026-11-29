//! Compact in-game performance HUD (`VICTORY_PANEL=1`; F2 shows and hides it
//! while our window has the focus): a small, easy-to-read dark card in the
//! upper-left corner showing FPS, frame time, GPU %, VRAM, CPU %, and RAM.
//! Refreshed up to four times a second; each frame only copies the small box
//! onto the swap chain's back buffer.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F2};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::{Host, HostList, transition};
use crate::cpucores::CpuMeter;

mod gpu_load;

/// How often the HUD redraws its buffer.
const EVERY: Duration = Duration::from_millis(250);

/// Base 5x7 glyph bitmap size.
const GLYPH: (u32, u32) = (5, 7);

/// Logical canvas dimensions (1x up to 1440p, 2x at 4K).
const BASE_W: u32 = 276;
const BASE_H: u32 = 148;

/// Mapped buffers rotated as the queue finishes reading them.
const UPLOADS: usize = 4;

// Vertex obsidian + signature violet-magenta palette (sRGB 0..255).
const BG: [u8; 3] = [14, 13, 22];
const BORDER: [u8; 3] = [58, 49, 86];
const DIVIDER: [u8; 3] = [38, 33, 58];
const ACCENT_L: [u8; 3] = [89, 24, 240];
const ACCENT_R: [u8; 3] = [234, 29, 178];
const BAR_BG: [u8; 3] = [32, 29, 46];
const LABEL: [u8; 3] = [168, 154, 232];
const WHITE: [u8; 3] = [244, 243, 250];
const MUTED: [u8; 3] = [166, 162, 188];
const GREEN: [u8; 3] = [110, 236, 138];
const YELLOW: [u8; 3] = [248, 210, 82];
const ORANGE: [u8; 3] = [250, 140, 64];
const RED: [u8; 3] = [245, 84, 88];

fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PANEL"))
}

/// Whether it is shown now.
fn shown() -> &'static AtomicBool {
    static SHOWN: OnceLock<AtomicBool> = OnceLock::new();
    SHOWN.get_or_init(|| AtomicBool::new(asked()))
}

/// F2 was pressed since the last call, with one of our windows in front.
fn pressed() -> bool {
    static DOWN: AtomicBool = AtomicBool::new(false);
    // SAFETY: a plain query.
    let down = unsafe { GetAsyncKeyState(i32::from(VK_F2)) } < 0;
    if DOWN.swap(down, Ordering::Relaxed) || !down {
        return false;
    }
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// Seven rows of five dots, the leftmost the highest bit.
#[rustfmt::skip]
const fn glyph(c: u8) -> [u8; 7] {
    match c {
        b'0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00010, 0b00100, 0b00100, 0b00100],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        b'A' => [0b00100, 0b01010, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
        b'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01111, 0b10000, 0b10000, 0b10011, 0b10001, 0b10001, 0b01111],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b11001, 0b10101, 0b10011, 0b10011, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'.' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        b'/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        b'-' => [0, 0, 0, 0b11111, 0, 0, 0],
        b'|' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        b':' => [0, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0],
        b' ' => [0; 7],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

/// The box's size in pixels.
const fn size(scale: u32) -> (u32, u32) {
    (BASE_W * scale, BASE_H * scale)
}

/// Integer scale for the swap-chain height: 1x up to 1440p, 2x at 4K.
fn scale(height: u32) -> u32 {
    if height >= 1800 { 2 } else { 1 }
}

/// Bytes per pixel for a supported swap-chain format.
fn bpp(format: DXGI_FORMAT) -> Option<usize> {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R10G10B10A2_UNORM => {
            Some(4)
        }
        DXGI_FORMAT_R16G16B16A16_FLOAT => Some(8),
        _ => None,
    }
}

/// IEEE 754 binary16 encoding for a non-negative float in `[0, 1]`.
fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xff) as i32 - 127;
    let mant = bits & 0x7f_ffff;
    if exp < -14 {
        return 0;
    }
    let h_exp = ((exp + 15).clamp(0, 31) as u16) << 10;
    let h_mant = (mant >> 13) as u16;
    h_exp | h_mant
}

/// Encodes an RGB colour into `dst` (length == `bpp(format)`).
fn encode(format: DXGI_FORMAT, [r, g, b]: [u8; 3], dst: &mut [u8]) {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM => dst[..4].copy_from_slice(&[r, g, b, 0xFF]),
        DXGI_FORMAT_B8G8R8A8_UNORM => dst[..4].copy_from_slice(&[b, g, r, 0xFF]),
        DXGI_FORMAT_R10G10B10A2_UNORM => {
            let r10 = (u32::from(r) * 1023 / 255) & 0x3FF;
            let g10 = (u32::from(g) * 1023 / 255) & 0x3FF;
            let b10 = (u32::from(b) * 1023 / 255) & 0x3FF;
            let word = r10 | (g10 << 10) | (b10 << 20) | (0x3 << 30);
            dst[..4].copy_from_slice(&word.to_le_bytes());
        }
        DXGI_FORMAT_R16G16B16A16_FLOAT => {
            let to_h = |c: u8| {
                let s = f32::from(c) / 255.0;
                // Linearize roughly for HDR/scRGB swap chains.
                f32_to_f16(s * s)
            };
            dst[0..2].copy_from_slice(&to_h(r).to_le_bytes());
            dst[2..4].copy_from_slice(&to_h(g).to_le_bytes());
            dst[4..6].copy_from_slice(&to_h(b).to_le_bytes());
            dst[6..8].copy_from_slice(&0x3C00u16.to_le_bytes());
        }
        _ => {}
    }
}

/// Simple RGB software canvas in logical coordinates (`BASE_W x BASE_H`).
struct Canvas {
    w: usize,
    h: usize,
    rgb: Vec<[u8; 3]>,
}

impl Canvas {
    fn new(w: u32, h: u32, fill: [u8; 3]) -> Canvas {
        Canvas {
            w: w as usize,
            h: h as usize,
            rgb: vec![fill; (w * h) as usize],
        }
    }

    fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: [u8; 3]) {
        let x1 = (x + w).min(self.w as u32) as usize;
        let y1 = (y + h).min(self.h as u32) as usize;
        for yy in (y as usize).min(y1)..y1 {
            self.rgb[yy * self.w + (x as usize).min(x1)..yy * self.w + x1].fill(color);
        }
    }

    fn border(&mut self, x: u32, y: u32, w: u32, h: u32, color: [u8; 3]) {
        if w == 0 || h == 0 {
            return;
        }
        self.rect(x, y, w, 1, color);
        self.rect(x, y + h - 1, w, 1, color);
        self.rect(x, y, 1, h, color);
        self.rect(x + w - 1, y, 1, h, color);
    }

    /// Draws `text` at `(x, y)` with integer glyph pixel size `px` (`2` => 10x14).
    /// Returns the ending `x` coordinate.
    fn text(&mut self, mut x: u32, y: u32, px: u32, color: [u8; 3], text: &str) -> u32 {
        let step = (GLYPH.0 + 1) * px;
        for ch in text.bytes() {
            let bits = glyph(ch.to_ascii_uppercase());
            for (row, &mask) in bits.iter().enumerate() {
                if mask == 0 {
                    continue;
                }
                for col in 0..GLYPH.0 {
                    if (mask >> (GLYPH.0 - 1 - col)) & 1 != 0 {
                        self.rect(x + col * px, y + row as u32 * px, px, px, color);
                    }
                }
            }
            x += step;
        }
        x
    }

    /// Draws `text` right-aligned to `right_x` with integer glyph pixel size `px`.
    fn text_right(&mut self, right_x: u32, y: u32, px: u32, color: [u8; 3], text: &str) {
        let step = (GLYPH.0 + 1) * px;
        let width = (text.len() as u32).saturating_mul(step).saturating_sub(px);
        self.text(right_x.saturating_sub(width), y, px, color, text);
    }

    /// Draws a slim horizontal usage bar (`0..=100` percent).
    fn bar(&mut self, x: u32, y: u32, w: u32, h: u32, pct: f32, color: [u8; 3]) {
        self.rect(x, y, w, h, BAR_BG);
        let fill = ((pct.clamp(0.0, 100.0) / 100.0) * w as f32).round() as u32;
        if fill > 0 {
            self.rect(x, y, fill.min(w), h, color);
        }
    }

    /// Packs the logical canvas scaled by `scale` into swap-chain bytes.
    fn pack(&self, scale: u32, format: DXGI_FORMAT, pitch: usize) -> Vec<u8> {
        let bytes = bpp(format).unwrap_or(4);
        let s = scale as usize;
        let out_h = self.h * s;
        let mut out = vec![0u8; pitch * out_h];
        let mut enc = [0u8; 8];
        for y in 0..self.h {
            let top = (y * s) * pitch;
            for x in 0..self.w {
                encode(format, self.rgb[y * self.w + x], &mut enc[..bytes]);
                for i in 0..s {
                    let at = top + (x * s + i) * bytes;
                    out[at..at + bytes].copy_from_slice(&enc[..bytes]);
                }
            }
            for i in 1..s {
                out.copy_within(top..top + pitch, top + i * pitch);
            }
        }
        out
    }
}

/// System RAM: `(used_phys, total_phys)` in bytes.
fn system_memory() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain sized query.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return (0, 0);
    }
    (
        m.ullTotalPhys.saturating_sub(m.ullAvailPhys),
        m.ullTotalPhys,
    )
}

/// The counters read for it. They grow, and go back to 0 with the frame-rate
/// line (right behind a look of ours).
#[derive(Clone, Copy, Default)]
struct Counters([u64; COUNTERS]);

const COUNTERS: usize = 11;

impl Counters {
    fn now() -> Counters {
        use super::{CARD_CLOCK_US, COPY_BACK, PREPARING};
        let get = |a: &std::sync::atomic::AtomicU64| a.load(Ordering::Relaxed);
        #[cfg(feature = "diagnostics")]
        let record_ns = crate::copystat::peek(crate::copystat::C::RecordNs);
        #[cfg(not(feature = "diagnostics"))]
        let record_ns = 0;
        Counters([
            super::worked(),
            get(&CARD_CLOCK_US[0]),
            get(&CARD_CLOCK_US[1]),
            get(&CARD_CLOCK_US[2]),
            get(&PREPARING[3]),
            get(&COPY_BACK[0]),
            get(&COPY_BACK[1]),
            get(&crate::shadow::CARD_STATS[0]),
            crate::draw::dropped_now(),
            record_ns,
            crate::draw::drawn(),
        ])
    }

    /// What came since `before`, per frame.
    fn since(self, before: Counters, frames: f64) -> [f64; COUNTERS] {
        let mut out = [0.0; COUNTERS];
        for (i, out) in out.iter_mut().enumerate() {
            let (was, is) = (before.0[i], self.0[i]);
            *out = if is >= was { is - was } else { is } as f64 / frames;
        }
        out
    }
}

/// Snapshot of data rendered onto the compact F2 HUD canvas.
struct Snapshot {
    fps: f64,
    frame_ms: f64,
    gpu_pct: u32,
    vram_used_gb: f64,
    vram_budget_gb: f64,
    cpu_pct: f32,
    sys_ram_used_gb: f64,
    sys_ram_total_gb: f64,
    /// Active input device (`KBM` / `XBOX` / `PS` ...) and its mean time from host sample to
    /// the title taking the reading (input diagnostics).
    input_device: &'static str,
    input_ms: f64,
}

/// The input row's figures from the shared input counters.
fn input_figures() -> (&'static str, f64) {
    use victory_core::input_diag::counters;
    use victory_core::pad::{ActiveDevice, PadFamily, active_device, active_pad_family};
    let c = counters();
    match active_device() {
        ActiveDevice::KeyboardMouse => {
            let k = c.key_latency.read();
            let p = c.pad_latency.read();
            // Mouse look rides the pad reading, keys the keyboard reading: the slower of the two.
            ("KBM", k.mean_us.max(p.mean_us) as f64 / 1000.0)
        }
        ActiveDevice::Gamepad => {
            let name = match active_pad_family() {
                PadFamily::PlayStation => "PS",
                PadFamily::Generic => "PAD",
                _ => "XBOX",
            };
            (name, c.pad_latency.read().mean_us as f64 / 1000.0)
        }
    }
}

fn fps_color(fps: f64) -> [u8; 3] {
    if fps >= 25.0 {
        GREEN
    } else if fps >= 14.0 {
        YELLOW
    } else {
        ORANGE
    }
}

fn load_color(pct: f32) -> [u8; 3] {
    if pct >= 90.0 {
        RED
    } else if pct >= 75.0 {
        ORANGE
    } else if pct >= 55.0 {
        YELLOW
    } else {
        GREEN
    }
}

fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let mix = |x: u8, y: u8| {
        (f32::from(x) + (f32::from(y) - f32::from(x)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])]
}

/// Paints the compact, player-friendly F2 HUD card (`BASE_W x BASE_H`).
fn paint_hud(s: &Snapshot) -> Canvas {
    let mut c = Canvas::new(BASE_W, BASE_H, BG);
    c.border(0, 0, BASE_W, BASE_H, BORDER);

    // Signature Vertex violet -> magenta accent bar across the top edge.
    let inner_w = BASE_W - 2;
    for x in 0..inner_w {
        let t = x as f32 / inner_w.max(1) as f32;
        c.rect(1 + x, 1, 1, 2, lerp_rgb(ACCENT_L, ACCENT_R, t));
    }

    // Header: bold coloured FPS on the left, clean frame time on the right.
    let fps_str = format!("{:.0} FPS", s.fps.round());
    c.text(12, 11, 3, fps_color(s.fps), &fps_str);
    let ms_str = format!("{:.1} MS", s.frame_ms);
    c.text_right(BASE_W - 12, 18, 2, MUTED, &ms_str);

    c.rect(12, 38, BASE_W - 24, 1, DIVIDER);

    // Row 1: GPU usage + slim load bar.
    let gpu_pct = s.gpu_pct.min(100);
    c.text(12, 46, 2, LABEL, "GPU");
    c.text(68, 46, 2, WHITE, &format!("{gpu_pct:>3}%"));
    c.bar(
        126,
        49,
        BASE_W - 138,
        8,
        gpu_pct as f32,
        load_color(gpu_pct as f32),
    );

    // Row 2: VRAM used / budget.
    c.text(12, 66, 2, LABEL, "VRAM");
    let vram_col = if s.vram_budget_gb > 0.0 && s.vram_used_gb / s.vram_budget_gb >= 0.92 {
        ORANGE
    } else {
        WHITE
    };
    let vram_str = if s.vram_budget_gb > 0.0 {
        format!("{:.1}/{:.1} GB", s.vram_used_gb, s.vram_budget_gb)
    } else {
        format!("{:.1} GB", s.vram_used_gb)
    };
    c.text_right(BASE_W - 12, 66, 2, vram_col, &vram_str);

    // Row 3: CPU usage + slim load bar.
    let cpu_pct = s.cpu_pct.clamp(0.0, 100.0);
    c.text(12, 86, 2, LABEL, "CPU");
    c.text(68, 86, 2, WHITE, &format!("{:>3.0}%", cpu_pct.round()));
    c.bar(126, 89, BASE_W - 138, 8, cpu_pct, load_color(cpu_pct));

    // Row 4: System RAM used / total.
    c.text(12, 106, 2, LABEL, "RAM");
    let ram_col = if s.sys_ram_total_gb > 0.0 && s.sys_ram_used_gb / s.sys_ram_total_gb >= 0.90 {
        ORANGE
    } else {
        WHITE
    };
    let ram_str = if s.sys_ram_total_gb > 0.0 {
        format!("{:.1}/{:.1} GB", s.sys_ram_used_gb, s.sys_ram_total_gb)
    } else {
        format!("{:.1} GB", s.sys_ram_used_gb)
    };
    c.text_right(BASE_W - 12, 106, 2, ram_col, &ram_str);

    // Row 5: active input device and its sample-to-title latency.
    c.text(12, 126, 2, LABEL, "INPUT");
    let input_col = if s.input_ms >= 25.0 { ORANGE } else { WHITE };
    c.text_right(
        BASE_W - 12,
        126,
        2,
        input_col,
        &format!("{} {:.1} MS", s.input_device, s.input_ms),
    );

    c
}

/// The buffers of a box that size and format.
struct Buffers {
    format: DXGI_FORMAT,
    scale: u32,
    pitch: u32,
    uploads: Vec<(ID3D12Resource, *mut u8)>,
    card: ID3D12Resource,
    /// The upload written last.
    turn: usize,
    /// Queue fence values covering the last reads from the mapped uploads.
    upload_fences: [u64; UPLOADS],
    /// Covers the last use of the card buffer, even if its contents were unchanged.
    card_fence: u64,
    /// `card` has already been copied into once and now sits in `COPY_SOURCE`.
    uploaded: bool,
}

// SAFETY: free-threaded resources, and memory only written under the presenter's lock.
unsafe impl Send for Buffers {}

impl Buffers {
    fn new(host: &Host, format: DXGI_FORMAT, scale: u32) -> Option<Buffers> {
        let (width, height) = size(scale);
        let pitch = (width * bpp(format)? as u32).next_multiple_of(256);
        let bytes = u64::from(pitch) * u64::from(height);
        let uploads = (0..UPLOADS)
            .map(|_| host.upload_buffer(bytes))
            .collect::<Option<Vec<_>>>()?;
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut card: Option<ID3D12Resource> = None;
        // SAFETY: plain creation of a buffer.
        unsafe {
            host.device
                .CreateCommittedResource(
                    &heap,
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    D3D12_RESOURCE_STATE_COMMON,
                    None,
                    &mut card,
                )
                .ok()?;
        }
        Some(Buffers {
            format,
            scale,
            pitch,
            uploads,
            card: card?,
            turn: 0,
            upload_fences: [0; UPLOADS],
            card_fence: 0,
            uploaded: false,
        })
    }

    fn write(&mut self, snap: &Snapshot, completed: u64) -> Option<usize> {
        let slot = free_upload(&self.upload_fences, self.turn, completed)?;
        let picture = paint_hud(snap).pack(self.scale, self.format, self.pitch as usize);
        self.turn = slot;
        // SAFETY: the mapping holds the picture and its previous GPU read has finished.
        unsafe {
            std::ptr::copy_nonoverlapping(picture.as_ptr(), self.uploads[slot].1, picture.len())
        };
        Some(slot)
    }
}

fn free_upload(fences: &[u64; UPLOADS], turn: usize, completed: u64) -> Option<usize> {
    (1..=UPLOADS)
        .map(|offset| (turn + offset) % UPLOADS)
        .find(|&slot| fences[slot] <= completed)
}

/// The present list reads the card buffer, and on a refresh one upload too.
pub(super) struct PanelCopy {
    upload: Option<usize>,
}

/// The panel of a presenter.
pub(super) struct Panel {
    since: Instant,
    frames: u32,
    last: Instant,
    /// What this took since the last text.
    cost: Duration,
    before: Counters,
    cpu: CpuMeter,
    snap: Option<Snapshot>,
    changed: bool,
    buffers: Option<Buffers>,
    failed: bool,
}

impl Panel {
    pub(super) fn new() -> Panel {
        let now = Instant::now();
        Panel {
            since: now,
            frames: 0,
            last: now,
            cost: Duration::ZERO,
            before: Counters::default(),
            cpu: CpuMeter::default(),
            snap: None,
            changed: false,
            buffers: None,
            failed: false,
        }
    }

    /// A frame was presented; `line`: the counters go back to 0 right behind
    /// this call. (Not shown it asks for the key's state and no more.)
    pub(super) fn frame(&mut self, line: bool) {
        if pressed() {
            shown().fetch_xor(true, Ordering::Relaxed);
        }
        if !shown().load(Ordering::Relaxed) {
            self.frames = 0;
            return;
        }
        let now = Instant::now();
        if self.frames == 0 && now - self.last > 2 * EVERY {
            (self.since, self.last, self.before) = (now, now, Counters::now());
            self.frames = 0;
            self.cpu.sample();
        } else {
            self.last = now;
        }
        self.frames += 1;
        let elapsed = now - self.since;
        if elapsed < EVERY && !(line && elapsed * 2 >= EVERY) {
            return;
        }
        let Some(host) = super::host() else { return };
        self.cpu.sample();
        let frames = f64::from(self.frames);
        let counters = Counters::now();
        let c = counters.since(self.before, frames);
        self.before = counters;

        let ms = elapsed.as_secs_f64() * 1e3 / frames;
        let fps = 1e3 / ms.max(0.001);
        let idle = (c[1] / 1e3).min(ms);
        let gpu_ms = (ms - idle).max(0.0);
        let measured = gpu_load::latest(&host.device);
        let gpu_pct = measured
            .unwrap_or_else(|| ((gpu_ms / ms.max(0.001)) * 100.0).clamp(0.0, 100.0).round() as u32);

        let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
        let [budget, used, _, _] = host.video_memory().unwrap_or_default();
        let (sys_used, sys_total) = system_memory();

        self.snap = Some(Snapshot {
            fps,
            frame_ms: ms,
            gpu_pct,
            vram_used_gb: gb(used),
            vram_budget_gb: gb(budget),
            cpu_pct: self.cpu.total_pct,
            sys_ram_used_gb: gb(sys_used),
            sys_ram_total_gb: gb(sys_total),
            input_device: input_figures().0,
            input_ms: input_figures().1,
        });
        self.changed = true;
        (self.since, self.frames) = (now, 0);
        self.cost = now.elapsed();
    }

    /// Records the copy of the box onto `back`, a buffer of the swap chain of
    /// that size and format in the state to be copied into.
    pub(super) fn draw(
        &mut self,
        host: &Host,
        list: &HostList,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
    ) -> Option<PanelCopy> {
        if !shown().load(Ordering::Relaxed) || self.failed {
            return None;
        }
        let snap = self.snap.as_ref()?;
        let began = Instant::now();
        // Not the title's: the frame recorder leaves it out.
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        let scale = scale(height);
        let replace = self
            .buffers
            .as_ref()
            .is_none_or(|b| (b.format, b.scale) != (format, scale));
        // SAFETY: a nonblocking query on the same queue fence used by Host::submit.
        let completed = if replace || self.changed {
            unsafe { host.fence.GetCompletedValue() }
        } else {
            0
        };
        if completed == u64::MAX {
            // Device removal signals every fence. Stop using this device's resources.
            self.buffers = None;
            self.failed = true;
            return None;
        }
        if replace {
            // Resize normally settled the queue already. Keep the old buffer
            // if the wait failed; the next present can try the replacement.
            if self
                .buffers
                .as_ref()
                .is_some_and(|b| b.card_fence > completed)
            {
                return None;
            }
            drop(self.buffers.take());
            self.buffers = Buffers::new(host, format, scale);
            self.failed = self.buffers.is_none();
            self.changed = true;
        }
        let buffers = self.buffers.as_mut()?;
        let upload = if self.changed {
            buffers.write(snap, completed)
        } else {
            None
        };
        if upload.is_some() {
            self.changed = false;
        }
        let (w, h) = size(scale);
        let list = &list.list;
        // SAFETY: an open list and live resources; the box lies within both.
        unsafe {
            if let Some(slot) = upload {
                if buffers.uploaded {
                    list.ResourceBarrier(&[transition(
                        &buffers.card,
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                        D3D12_RESOURCE_STATE_COPY_DEST,
                    )]);
                }
                list.CopyResource(&buffers.card, &buffers.uploads[slot].0);
                list.ResourceBarrier(&[transition(
                    &buffers.card,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
                buffers.uploaded = true;
            }
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&buffers.card),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: format,
                            Width: w,
                            Height: h,
                            Depth: 1,
                            RowPitch: buffers.pitch,
                        },
                    },
                },
            };
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(back),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            let part = D3D12_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: w.min(width),
                bottom: h.min(height),
                back: 1,
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, Some(&part));
        }
        self.cost += began.elapsed();
        Some(PanelCopy { upload })
    }

    pub(super) fn submitted(&mut self, copied: Option<PanelCopy>, fence: u64) {
        if let (Some(copied), Some(buffers)) = (copied, self.buffers.as_mut()) {
            buffers.card_fence = fence;
            if let Some(slot) = copied.upload {
                buffers.upload_fences[slot] = fence;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uploads_are_reused_only_after_their_fence_completes() {
        let fences = [40, 41, 38, 39];
        assert_eq!(free_upload(&fences, 1, 37), None);
        assert_eq!(free_upload(&fences, 1, 38), Some(2));
        assert_eq!(free_upload(&fences, 3, 40), Some(0));
        assert_eq!(free_upload(&[0; UPLOADS], 0, 0), Some(1));
    }

    /// Every character the HUD uses has its own picture, and no two look alike.
    #[test]
    fn characters_differ() {
        let used: Vec<u8> = (b'0'..=b'9')
            .chain(b'A'..=b'Z')
            .chain(*b"./-|%: ")
            .collect();
        for (i, a) in used.iter().enumerate() {
            assert_ne!(glyph(*a), glyph(b'#'), "{} has a picture", *a as char);
            assert!(glyph(*a).iter().all(|row| row >> GLYPH.0 == 0));
            for b in &used[i + 1..] {
                assert_ne!(glyph(*a), glyph(*b), "{} {}", *a as char, *b as char);
            }
        }
    }

    #[test]
    fn a_box_is_painted() {
        let snap = Snapshot {
            fps: 32.0,
            frame_ms: 31.2,
            gpu_pct: 92,
            vram_used_gb: 11.4,
            vram_budget_gb: 13.2,
            cpu_pct: 34.0,
            sys_ram_used_gb: 21.4,
            sys_ram_total_gb: 32.0,
            input_device: "KBM",
            input_ms: 6.2,
        };
        let canvas = paint_hud(&snap);
        for scale in [1u32, 2] {
            let (width, height) = size(scale);
            let pitch = (width * 4).next_multiple_of(256) as usize;
            let packed = canvas.pack(scale, DXGI_FORMAT_R10G10B10A2_UNORM, pitch);
            assert_eq!(packed.len(), pitch * height as usize);
            let mut border = [0u8; 4];
            encode(DXGI_FORMAT_R10G10B10A2_UNORM, BORDER, &mut border);
            assert_eq!(&packed[0..4], &border);
        }
    }

    #[test]
    fn counters_that_went_back_to_nothing_count_from_there() {
        let (mut a, mut b) = (Counters::default(), Counters::default());
        (a.0[0], b.0[0]) = (10, 30);
        (a.0[1], b.0[1]) = (50, 20);
        let c = b.since(a, 10.0);
        assert_eq!((c[0], c[1]), (2.0, 2.0));
    }
}
