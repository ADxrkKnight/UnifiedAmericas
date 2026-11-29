//! The title's output size and render scale (`VICTORY_OUTPUT`,
//! `VICTORY_RENDER_SCALE`, `VICTORY_FFX_SCALE`, `VICTORY_UPSCALER`; each off
//! without it): places in the title's code changed at load, each compared
//! byte for byte first and left alone, said so, if it differs (another
//! build of the title).
//!
//! Sites patched (game_scarlett_master.exe 1.0.2.1, image offsets):
//!
//! - **Output size.** [`OUTPUT`] (+0x224352b): the settings' output size is
//!   written here before the title applies it, so everything that reads the
//!   settings afterwards sees the size asked for. Only the title's own modes
//!   ([`MODES`]) are accepted; the DXGI output's list has no say, which is why
//!   `VICTORY_DISPLAY_MODE` changes nothing. [`POOL_CHECK`] (+0x247af25): a
//!   check on the back buffers' pool stops the title (`int3`) at any size but
//!   3840x2160 (run res-1); for another size it is jumped over.
//! - **Render scale.** [`OWN_SCALE`] (+0x28f1e78): the title's own upscaler's
//!   2/3 scale (so 2560x1440 for 4K) becomes `VICTORY_RENDER_SCALE` (Series X;
//!   run res-4 at 1.0). [`FFX_SCALE`] (+0x28ef680): FidelityFX's two scale
//!   loads (1.0 on Series X, 2/3 on Series S) are pointed at a constant of
//!   ours for `VICTORY_FFX_SCALE` (as pull request #53 did). That one is not
//!   safe: at 0.5 on Series S (run res-6) the title divided by zero 49 s in.
//! - **Upscaler.** [`PICKER`] (+0x7e93f0): `VICTORY_UPSCALER=<kind>` makes
//!   the picker return `kind` (pull request #53): 6 the title's own, 7
//!   FidelityFX.

use crate::frame_rate::Patched;

/// Sizes the title has a display mode for.
pub const MODES: [(u32, u32); 5] = [
    (1280, 720),
    (1664, 936),
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
];

/// The lowest supported internal scale for Series S (below 58% the title
/// triggers integer divide-by-zero `0xC0000094`).
pub const SERIES_S_MIN_PERCENT: u32 = 58;
pub const SERIES_S_MIN_SCALE: f32 = SERIES_S_MIN_PERCENT as f32 / 100.0;
const STOCK_SCALE: f32 = 2.0 / 3.0;

/// `VICTORY_OUTPUT=<w>x<h>`: one of [`MODES`]. `None` if unset or not one
/// (said why).
pub fn asked_output() -> Option<(u32, u32)> {
    let spec = std::env::var("VICTORY_OUTPUT").ok()?;
    let size = parse_output(&spec);
    if size.is_none() {
        eprintln!(
            "VIctory: VICTORY_OUTPUT={spec}: expected one of the title's modes: 1920x1080, 2560x1440, 1280x720, 1664x936, 3840x2160"
        );
    }
    size
}

pub fn parse_output(spec: &str) -> Option<(u32, u32)> {
    let (w, h) = spec.trim().split_once(['x', 'X'])?;
    let size = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    MODES.contains(&size).then_some(size)
}

/// `VICTORY_RENDER_SCALE=<s>`, 0.5 to 1.0 (0.5: half the output's width and
/// height): the title's own upscaler's scale (Series X; 2/3 without it).
/// Tested at 1.0 (run res-4); below 2/3 not every render size of the title
/// follows. `None` if unset or out of range (said why).
pub fn asked_render_scale() -> Option<f32> {
    let spec = std::env::var("VICTORY_RENDER_SCALE").ok()?;
    let scale = parse_render_scale(&spec);
    if scale.is_none() {
        eprintln!("VIctory: VICTORY_RENDER_SCALE={spec}: expected 0.5 to 1.0");
    }
    scale
}

pub fn parse_render_scale(spec: &str) -> Option<f32> {
    spec.trim()
        .parse::<f32>()
        .ok()
        .filter(|s| (0.5..=1.0).contains(s))
}

pub fn console_scale(scale: f32, series_s: bool) -> f32 {
    if series_s {
        scale.max(SERIES_S_MIN_SCALE)
    } else {
        scale
    }
}

/// `VICTORY_FFX_SCALE=<s>`, 0.5 to 1.0: FidelityFX's render scale (Series
/// S). Crashed at 0.5 (run res-6); see the module's notes.
pub fn asked_ffx_scale() -> Option<f32> {
    let spec = std::env::var("VICTORY_FFX_SCALE").ok()?;
    let scale = parse_render_scale(&spec);
    if scale.is_none() {
        eprintln!("VIctory: VICTORY_FFX_SCALE={spec}: expected 0.5 to 1.0");
    }
    scale
}

/// `VICTORY_UPSCALER=<kind>`: 6 (the title's own) or 7 (FidelityFX).
pub fn asked_upscaler() -> Option<u32> {
    let spec = std::env::var("VICTORY_UPSCALER").ok()?;
    let kind = spec
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|k| matches!(k, 6 | 7));
    if kind.is_none() {
        eprintln!(
            "VIctory: VICTORY_UPSCALER={spec}: expected 6 (the title's own) or 7 (FidelityFX)"
        );
    }
    kind
}

/// `VICTORY_RT_HEAP_SCALE=<x>` (1 to 4), else worked out from the render size asked: the
/// pixels rendered over 2560x1440's (the console's own 4K render size), 2.25 for 3840x2160 at
/// 1.0. `None`: the console's sizes will do.
#[cfg(windows)]
fn asked_heap_scale(output: Option<(u32, u32)>, effective_scale: f32) -> Option<f64> {
    if let Ok(spec) = std::env::var("VICTORY_RT_HEAP_SCALE") {
        let x = spec
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|x| (1.0..=4.0).contains(x));
        if x.is_none() {
            eprintln!("VIctory: VICTORY_RT_HEAP_SCALE={spec}: expected 1 to 4");
        }
        return x;
    }
    let (w, h) = output?;
    heap_scale_for(w, h, effective_scale)
}

#[cfg(any(windows, test))]
fn effective_scale(
    series_s: bool,
    upscaler: Option<u32>,
    own: Option<f32>,
    ffx: Option<f32>,
) -> f32 {
    let scale = if upscaler.unwrap_or(if series_s { 7 } else { 6 }) == 7 {
        ffx.unwrap_or(if series_s { STOCK_SCALE } else { 1.0 })
    } else {
        own.unwrap_or(STOCK_SCALE)
    };
    console_scale(scale, series_s)
}

/// The pixels of `w` x `h` rendered at `scale` over 2560x1440's, `None` if not more.
pub fn heap_scale_for(w: u32, h: u32, scale: f32) -> Option<f64> {
    let pixels = f64::from(w) * f64::from(h) * f64::from(scale) * f64::from(scale);
    let ratio = pixels / (2560.0 * 1440.0);
    (ratio > 1.01).then_some(ratio)
}

/// The most a heap may hold: its allocator keeps its free blocks' sizes in 32 bits (+0x14554f6d3
/// writes the first one's), so a heap of 4 GiB or more is cut to what lies past 4 GiB (4992 MiB
/// held 896 and a 500 MiB target failed). 2 MiB short of 4 GiB, in whole 2 MiB pages.
pub const HEAP_MAX_MB: u64 = 4094;

/// `mb` grown by `scale`, in whole 64 MiB, at most [`HEAP_MAX_MB`].
pub fn grown(mb: u64, scale: f64) -> u64 {
    (((mb as f64 * scale).ceil() as u64).div_ceil(64) * 64).min(HEAP_MAX_MB)
}

/// The title's heap table (+0x6186250): a row per console, Series S's then Series X's (+0x50),
/// a total and nine heap sizes; at startup (+0x1e1ced0) the title copies its console's row and
/// commits each heap. Two hold the render targets. At 3840x2160 rendered at 1.0 the first
/// full-screen target (0x1fe0000 bytes) was more than the third heap held (its allocator
/// +0x71c2808, made at +0x1e1d418): out of memory (`int3` at +0x2219650) before the first frame.
/// Each with its size in MiB.
pub const GPU_HEAPS: [(Site, u64); 4] = [
    (
        Site {
            at: 0x618_6258,
            what: "heap 1 (Series S)",
            bytes: &[0x00, 0x00, 0xa0, 0x48, 0x00, 0x00, 0x00, 0x00],
        },
        1162,
    ),
    (
        Site {
            at: 0x618_6268,
            what: "heap 3, render targets (Series S)",
            bytes: &[0x00, 0x00, 0xd0, 0x4f, 0x00, 0x00, 0x00, 0x00],
        },
        1277,
    ),
    (
        Site {
            at: 0x618_62a8,
            what: "heap 1 (Series X)",
            bytes: &[0x00, 0x00, 0x40, 0x49, 0x00, 0x00, 0x00, 0x00],
        },
        1172,
    ),
    (
        Site {
            at: 0x618_62b8,
            what: "heap 3, render targets (Series X)",
            bytes: &[0x00, 0x00, 0x70, 0x89, 0x00, 0x00, 0x00, 0x00],
        },
        2199,
    ),
];

/// The render targets' placed pool, in 64 KiB pages (+0x1d488a0: `mov eax, 1290h` for Series S,
/// `mov esi, 2C60h` for Series X, 296 and 710 MiB; kept at +0x75eaeb8 and handed on as a 32-bit
/// byte count). A layout of the targets larger than the pool stops the title (`int3` at
/// +0x2473e88): 1293 MiB at 3840x2160 rendered at 1.0. Each with its pages.
pub const RT_POOLS: [(Site, u32); 2] = [
    (
        Site {
            at: 0x1d4_88ac,
            what: "render target pool (Series S)",
            bytes: &[0xb8, 0x90, 0x12, 0x00, 0x00],
        },
        0x1290,
    ),
    (
        Site {
            at: 0x1d4_88b1,
            what: "render target pool (Series X)",
            bytes: &[0xbe, 0x60, 0x2c, 0x00, 0x00],
        },
        0x2c60,
    ),
];

/// The pool's physical pages are asked for with a static array (+0x75eaee0) for their numbers, a
/// u64 each, room for the console's 0x2c60: more pages overwrote what follows it (a table's count
/// at +0x760b030; the title then read past its image in System Init). These four `lea reg,
/// [rip+d]` name the array (the asking at +0x5eb278d, the layout's at +0x2473fa1, +0x2474079,
/// +0x24740ec); the sites are their displacements, pointed at room of ours for a larger pool.
pub const PAGE_ARRAY: usize = 0x75e_aee0;
pub const PAGE_ARRAY_USES: [Site; 4] = [
    Site {
        at: 0x5eb_2790,
        what: "pool page array (asked for)",
        bytes: &[0x4c, 0x87, 0x73, 0x01],
    },
    Site {
        at: 0x247_3fa4,
        what: "pool page array (layout 1)",
        bytes: &[0x38, 0x6f, 0x17, 0x05],
    },
    Site {
        at: 0x247_407c,
        what: "pool page array (layout 2)",
        bytes: &[0x60, 0x6e, 0x17, 0x05],
    },
    Site {
        at: 0x247_40ef,
        what: "pool page array (layout 3)",
        bytes: &[0xed, 0x6d, 0x17, 0x05],
    },
];

/// `bytes` of zeroed read-write memory within reach of a 32-bit displacement from all of the
/// image (`size` bytes at `base`): tried at 64 KiB steps from the image's end. Kept for the
/// process's life.
///
/// # Safety
/// `base` and `size` are the mapped image's.
#[cfg(windows)]
pub unsafe fn room_near(base: usize, size: usize, bytes: usize) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc,
    };
    let bytes = bytes.div_ceil(0x1_0000) * 0x1_0000;
    let mut at = (base + size).div_ceil(0x1_0000) * 0x1_0000;
    // The farthest place still reached from the image's start.
    let last = base + 0x7000_0000 - bytes;
    while at <= last {
        // SAFETY: asks for fresh memory at a free place, or gets nothing.
        let got = unsafe {
            VirtualAlloc(
                at as *const _,
                bytes,
                MEM_RESERVE | MEM_COMMIT,
                PAGE_READWRITE,
            )
        } as usize;
        if got != 0 {
            return Some(got);
        }
        at += 0x1_0000;
    }
    None
}

/// `pages` grown by `scale`, in whole 2 MiB, under 4 GiB.
pub fn pool_grown(pages: u32, scale: f64) -> u32 {
    (((f64::from(pages) * scale).ceil() as u32).div_ceil(32) * 32).min(0xffe0)
}

/// A place to change: its offset in the image and the bytes there
/// (compared first; the replacement is at most as long).
pub struct Site {
    pub at: usize,
    pub what: &'static str,
    pub bytes: &'static [u8],
}

/// Addresses [`output_code`] calls or reads: the title's screen size setter,
/// the screen height it keeps, and what it calls when the height changed (the
/// same targets the original block uses, checked by the tests).
pub const SET_SCREEN_SIZE: usize = 0x2478130;
pub const SCREEN_HEIGHT: usize = 0xa9438d0;
pub const HEIGHT_CHANGED: usize = 0xd8c3a0;

/// The settings' output size handed to the screen size (61 bytes).
pub const OUTPUT: Site = Site {
    at: 0x224352b,
    what: "settings' output size applied",
    bytes: &[
        0x8b, 0x0d, 0x9b, 0x03, 0x70, 0x08, // mov ecx, [screen width]
        0x8b, 0x86, 0x04, 0x02, 0x00, 0x00, // mov eax, [rsi+204h]
        0x39, 0xc1, 0x75, 0x0d, // cmp ecx, eax ; jne
        0x8b, 0x96, 0x08, 0x02, 0x00, 0x00, // mov edx, [rsi+208h]
        0xe8, 0xea, 0x4b, 0x23, 0x00, 0xeb, 0x20, // call screen size setter ; jmp end
        0x8b, 0xbe, 0x08, 0x02, 0x00, 0x00, // mov edi, [rsi+208h]
        0x8b, 0x2d, 0x7c, 0x03, 0x70, 0x08, // mov ebp, [screen height]
        0x89, 0xc1, 0x89, 0xfa, // mov ecx, eax ; mov edx, edi
        0xe8, 0xd3, 0x4b, 0x23, 0x00, // call screen size setter
        0x39, 0xfd, 0x74, 0x07, 0xb1, 0x01, // cmp ebp, edi ; je ; mov cl, 1
        0xe8, 0x38, 0x8e, 0xb4, 0xfe, // call height changed
    ],
};

/// The back buffers' pool check: `int3` unless less than 2 MB of the pool is
/// left over. Sized for 3840x2160; at 1920x1080 it fired (run res-1 stopped
/// here). With another output size the check becomes a jump over the `int3`.
pub const POOL_CHECK: Site = Site {
    at: 0x247af25,
    what: "back buffer pool's left-over check",
    bytes: &[0x48, 0x3d, 0xff, 0xff, 0x1f, 0x00, 0x76, 0x01, 0xcc], // cmp rax, 1FFFFFh ; jbe +1 ; int3
};

/// What goes at [`POOL_CHECK`]: `jmp +1` in place of `jbe +1`.
pub fn pool_check_code() -> Vec<u8> {
    let mut c = POOL_CHECK.bytes[..8].to_vec();
    c[6] = 0xeb;
    c
}

/// The title's own upscaler's render scale: `mov dword [rcx+90h], 2/3`.
pub const OWN_SCALE: Site = Site {
    at: 0x28f1e78,
    what: "the title's own upscaler's render scale",
    bytes: &[0xc7, 0x81, 0x90, 0x00, 0x00, 0x00, 0xab, 0xaa, 0x2a, 0x3f],
};

/// FidelityFX's render size function and its padding: the scale is loaded at
/// +0x28 and +0x32 of it (1.0, or 2/3 on Series S).
pub const FFX_SCALE: Site = Site {
    at: 0x28ef680,
    what: "FidelityFX's render scale",
    bytes: &[
        0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x44, 0x89, 0xcb, 0x4c, 0x89, 0xc6,
        0x48, 0x89, 0xd7, 0x49, 0x89, 0xce, 0xe8, 0xa6, 0x5a, 0x78, 0xfd, 0x0f, 0xb6, 0xc0, 0x41,
        0x89, 0x86, 0x90, 0x00, 0x00, 0x00, 0x84, 0xc0, 0x75, 0x0a, 0xc5, 0xfa, 0x10, 0x05, 0x28,
        0x78, 0x6d, 0x03, 0xeb, 0x08, 0xc5, 0xfa, 0x10, 0x05, 0xa2, 0xe2, 0x86, 0x03, 0xc5, 0xf2,
        0x2a, 0x54, 0x24, 0x70, 0xc5, 0xf2, 0x2a, 0xcb, 0xc5, 0xfa, 0x59, 0xc9, 0xc5, 0xfa, 0x2c,
        0xc1, 0x89, 0x07, 0xc5, 0xfa, 0x59, 0xc2, 0xc5, 0xfa, 0x2c, 0xc0, 0x89, 0x06, 0x48, 0x83,
        0xc4, 0x28, 0x5b, 0x5f, 0x5e, 0x41, 0x5e, 0xc3, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc,
    ],
};

/// The upscaler picker, to its first `ret`.
pub const PICKER: Site = Site {
    at: 0x7e93f0,
    what: "upscaler picker",
    bytes: &[
        0x48, 0x83, 0xec, 0x28, 0x80, 0x3d, 0x6d, 0xf0, 0x3a, 0x07, 0x00, 0x75, 0x09, 0x83, 0x3d,
        0x68, 0xf0, 0x3a, 0x07, 0x00, 0x74, 0x28, 0xe8, 0x35, 0xbd, 0x88, 0xff, 0x8a, 0x0d, 0x5b,
        0xf0, 0x3a, 0x07, 0x80, 0xe1, 0x40, 0x80, 0xf9, 0x01, 0xb9, 0x07, 0x00, 0x00, 0x00, 0x83,
        0xd9, 0x00, 0x84, 0xc0, 0xb8, 0x06, 0x00, 0x00, 0x00, 0x0f, 0x45, 0xc1, 0x48, 0x83, 0xc4,
        0x28, 0xc3,
    ],
};

/// The picker's per-frame copy: the title asks it each frame, so a picker patched alone was
/// asked again with the console's answer (Vertex's title patches changed both, as "upscaler
/// choice" and "upscaler choice (the per-frame copy)"). Its first six bytes, the signature that
/// table checked; [`picker_code`] is as long.
pub const PICKER_COPY: Site = Site {
    at: 0x540_0190,
    what: "upscaler picker (the per-frame copy)",
    bytes: &[0x48, 0x83, 0xec, 0x28, 0x48, 0x8b],
};

/// `rel32` from the end of an instruction at image offset `next` to `to`.
fn rel(to: usize, next: usize) -> [u8; 4] {
    ((to as i64 - next as i64) as i32).to_le_bytes()
}

/// What goes at [`OUTPUT`] for `width` x `height` (the same length).
pub fn output_code(width: u32, height: u32) -> Vec<u8> {
    let at = OUTPUT.at;
    let mut c = Vec::with_capacity(OUTPUT.bytes.len());
    c.push(0xb8); // mov eax, width
    c.extend(width.to_le_bytes());
    c.extend([0x89, 0x86, 0x04, 0x02, 0x00, 0x00]); // mov [rsi+204h], eax
    c.push(0xbf); // mov edi, height
    c.extend(height.to_le_bytes());
    c.extend([0x89, 0xbe, 0x08, 0x02, 0x00, 0x00]); // mov [rsi+208h], edi
    c.extend([0x8b, 0x2d]); // mov ebp, [screen height]
    c.extend(rel(SCREEN_HEIGHT, at + c.len() + 4));
    c.extend([0x89, 0xc1, 0x89, 0xfa]); // mov ecx, eax ; mov edx, edi
    c.push(0xe8); // call the setter
    c.extend(rel(SET_SCREEN_SIZE, at + c.len() + 4));
    let end = OUTPUT.bytes.len();
    c.extend([0x39, 0xfd, 0x74, (end - (c.len() + 4)) as u8]); // cmp ebp, edi ; je end
    c.extend([0xb1, 0x01, 0xe8]); // mov cl, 1 ; call
    c.extend(rel(HEIGHT_CHANGED, at + c.len() + 4));
    c.extend([0xeb, (end - (c.len() + 2)) as u8]); // jmp end
    c.resize(end, 0xcc);
    c
}

/// What goes at [`OWN_SCALE`] for `scale`.
pub fn own_scale_code(scale: f32) -> Vec<u8> {
    let mut c = OWN_SCALE.bytes[..6].to_vec();
    c.extend(scale.to_le_bytes());
    c
}

/// What goes at [`FFX_SCALE`] for `scale`: both loads read `scale`, written
/// into the padding at +0x64.
pub fn ffx_scale_code(scale: f32) -> Vec<u8> {
    const LOADS: [usize; 2] = [0x28, 0x32];
    const SLOT: usize = 0x64;
    let mut c = FFX_SCALE.bytes.to_vec();
    c[SLOT..SLOT + 4].copy_from_slice(&scale.to_le_bytes());
    for l in LOADS {
        c[l + 4..l + 8].copy_from_slice(&((SLOT - (l + 8)) as i32).to_le_bytes());
    }
    c
}

/// `mov eax, kind ; ret`.
pub fn picker_code(kind: u32) -> Vec<u8> {
    let mut c = vec![0xb8];
    c.extend(kind.to_le_bytes());
    c.push(0xc3);
    c
}

/// Compares `site`'s bytes in the image of `size` bytes at `base`.
///
/// # Safety
/// The image is mapped.
pub unsafe fn matches(base: usize, size: usize, site: &Site) -> Patched {
    if site
        .at
        .checked_add(site.bytes.len())
        .is_none_or(|end| end > size)
    {
        return Patched::Failed("outside the image");
    }
    // SAFETY: inside the mapped image (checked above).
    let there =
        unsafe { std::slice::from_raw_parts((base + site.at) as *const u8, site.bytes.len()) };
    if there == site.bytes {
        Patched::Done
    } else {
        Patched::Differs
    }
}

/// Writes `code` over `site` if its bytes are the expected ones.
///
/// # Safety
/// The image stays mapped and no thread runs its code yet.
#[cfg(windows)]
pub unsafe fn write(base: usize, size: usize, site: &Site, code: &[u8]) -> Patched {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    if code.len() > site.bytes.len() {
        return Patched::Failed("replacement longer than the bytes compared");
    }
    // SAFETY: the caller's promise.
    let found = unsafe { matches(base, size, site) };
    if found != Patched::Done {
        return found;
    }
    let at = base + site.at;
    let mut old = 0;
    // SAFETY: inside the image (checked); made writable for this and put
    // back; nothing runs it yet.
    unsafe {
        if VirtualProtect(at as *const _, code.len(), PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Patched::Failed("Windows would not make it writable");
        }
        std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len());
        VirtualProtect(at as *const _, code.len(), old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as *const _, code.len());
    }
    Patched::Done
}

/// Applies what the switches ask for; a line each in the log and on
/// standard output.
///
/// # Safety
/// The image of `size` bytes at `base` stays mapped and no thread runs its
/// code yet.
#[cfg(windows)]
pub unsafe fn apply_asked(base: usize, size: usize, series_s: bool) {
    let mut asked: Vec<(&Site, Vec<u8>, String)> = Vec::new();
    let output = asked_output();
    let own = asked_render_scale();
    let ffx = asked_ffx_scale();
    let upscaler = asked_upscaler();
    if let Some((w, h)) = output {
        asked.push((&OUTPUT, output_code(w, h), format!("{w}x{h}")));
        if (w, h) != (3840, 2160) {
            asked.push((&POOL_CHECK, pool_check_code(), format!("{w}x{h}")));
        }
    }
    if let Some(s) = own {
        let safe = console_scale(s, series_s);
        asked.push((&OWN_SCALE, own_scale_code(safe), scale_note(s, safe)));
    }
    if let Some(s) = ffx {
        let safe = console_scale(s, series_s);
        asked.push((&FFX_SCALE, ffx_scale_code(safe), scale_note(s, safe)));
    }
    if let Some(kind) = upscaler {
        asked.push((&PICKER, picker_code(kind), format!("returns {kind}")));
        asked.push((&PICKER_COPY, picker_code(kind), format!("returns {kind}")));
    }
    if let Some(x) = asked_heap_scale(output, effective_scale(series_s, upscaler, own, ffx)) {
        for (site, mb) in &GPU_HEAPS {
            let to = grown(*mb, x);
            asked.push((
                site,
                (to << 20).to_le_bytes().to_vec(),
                format!("{mb} to {to} MiB"),
            ));
        }
        // The pool grows only with its page array moved to room of ours, all four places that
        // name the array changed together.
        let most = RT_POOLS
            .iter()
            .map(|(_, p)| pool_grown(*p, x))
            .max()
            .unwrap_or(0);
        // SAFETY: the caller's promise.
        let names_match = PAGE_ARRAY_USES
            .iter()
            .all(|s| unsafe { matches(base, size, s) } == Patched::Done);
        // SAFETY: as above.
        match names_match
            .then(|| unsafe { room_near(base, size, most as usize * 8) })
            .flatten()
        {
            Some(room) => {
                for site in &PAGE_ARRAY_USES {
                    let disp = rel(room - base, site.at + 4);
                    asked.push((site, disp.to_vec(), format!("{:#x}", room)));
                }
                for (site, pages) in &RT_POOLS {
                    let to = pool_grown(*pages, x);
                    let mut code = site.bytes[..1].to_vec();
                    code.extend(to.to_le_bytes());
                    asked.push((site, code, format!("{} to {} MiB", pages >> 4, to >> 4)));
                }
            }
            None => {
                tracing::warn!(
                    names_match,
                    "resolution: the render target pool is left at the console's size (its page array could not be moved)"
                );
                println!(
                    "resolution: render target pool left at the console's size (page array not moved; names match: {names_match})"
                );
            }
        }
    }
    for (site, code, value) in asked {
        // SAFETY: the caller's promise.
        let done = unsafe { write(base, size, site, &code) };
        let offset = format!("{:#x}", site.at);
        match done {
            Patched::Done => {
                tracing::info!(site = %offset, what = site.what, value, "resolution: patched")
            }
            Patched::Differs => {
                tracing::warn!(site = %offset, what = site.what, "resolution: not patched, the title's bytes there are not the ones expected (another build?)")
            }
            Patched::Failed(why) => {
                tracing::warn!(site = %offset, what = site.what, why, "resolution: not patched")
            }
        }
        println!(
            "resolution: {} ({value}) at title+{offset}: {done:?}",
            site.what
        );
    }
}

#[cfg(windows)]
fn scale_note(requested: f32, safe: f32) -> String {
    if safe > requested {
        format!("{safe}, raised from {requested} for Series S")
    } else {
        safe.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_s_scale_floor() {
        assert_eq!(console_scale(0.5, true), 0.58);
        assert_eq!(console_scale(0.57, true), 0.58);
        assert_eq!(console_scale(0.67, true), 0.67);
        assert_eq!(console_scale(0.5, false), 0.5);
    }

    #[test]
    fn heap_uses_the_active_upscalers_effective_scale() {
        assert_eq!(
            effective_scale(true, None, Some(1.0), Some(0.5)),
            SERIES_S_MIN_SCALE
        );
        assert_eq!(
            effective_scale(true, Some(6), Some(0.5), Some(1.0)),
            SERIES_S_MIN_SCALE
        );
        assert_eq!(effective_scale(true, None, None, None), STOCK_SCALE);
        assert_eq!(effective_scale(false, Some(7), None, Some(0.5)), 0.5);
        assert_eq!(effective_scale(false, None, None, Some(0.5)), STOCK_SCALE);
    }

    #[test]
    fn switches_parse() {
        assert_eq!(parse_output("1920x1080"), Some((1920, 1080)));
        assert_eq!(parse_output(" 2560X1440 "), Some((2560, 1440)));
        assert_eq!(parse_output("1600x900"), None);
        assert_eq!(parse_output("1080p"), None);
        assert_eq!(parse_render_scale("0.67"), Some(0.67));
        assert_eq!(parse_render_scale("0.5"), Some(0.5));
        assert_eq!(parse_render_scale("1"), Some(1.0));
        assert_eq!(parse_render_scale("0.4"), None);
        assert_eq!(parse_render_scale("1.5"), None);
    }

    #[test]
    fn the_render_target_heaps_follow_the_render_size() {
        assert_eq!(
            heap_scale_for(3840, 2160, 2.0 / 3.0),
            None,
            "the console's own 4K"
        );
        assert_eq!(heap_scale_for(2560, 1440, 1.0), None);
        assert_eq!(heap_scale_for(2560, 1440, 0.58), None);
        assert_eq!(heap_scale_for(3840, 2160, 1.0), Some(2.25));
        assert_eq!(grown(2199, 2.25), HEAP_MAX_MB, "under 4 GiB");
        assert!((HEAP_MAX_MB << 20) < 1 << 32 && (HEAP_MAX_MB << 20) % (2 << 20) == 0);
        assert_eq!(grown(1172, 2.25), 2688);
        for (site, mb) in &GPU_HEAPS {
            assert_eq!(site.bytes, (mb << 20).to_le_bytes(), "{}", site.what);
        }
        for (site, pages) in &RT_POOLS {
            assert_eq!(site.bytes[1..], pages.to_le_bytes(), "{}", site.what);
        }
        assert_eq!(
            pool_grown(0x2c60, 2.25),
            0x63e0,
            "1598 MiB, over the 1293 asked at 4K native"
        );
        assert_eq!(pool_grown(0x2c60, 100.0), 0xffe0);
        for site in &PAGE_ARRAY_USES {
            assert_eq!(site.bytes, rel(PAGE_ARRAY, site.at + 4), "{}", site.what);
        }
    }

    /// The calls and loads in the bytes compared are the ones the
    /// replacement keeps.
    #[test]
    fn the_output_block_is_the_titles() {
        let b = OUTPUT.bytes;
        assert_eq!(b.len(), 61);
        let target = |op_end: usize| {
            (OUTPUT.at + op_end) as i64
                + i64::from(i32::from_le_bytes(
                    b[op_end - 4..op_end].try_into().unwrap(),
                ))
        };
        assert_eq!(target(27), SET_SCREEN_SIZE as i64);
        assert_eq!(target(50), SET_SCREEN_SIZE as i64);
        assert_eq!(target(61), HEIGHT_CHANGED as i64);
        assert_eq!(target(41), SCREEN_HEIGHT as i64);
        assert_eq!(target(6), (SCREEN_HEIGHT - 4) as i64, "the width before it");
        // jne to the else path at 29; jmp +0x20 and je +7 both land at the end.
        assert_eq!((b[14], 16 + b[15] as usize), (0x75, 29));
        assert_eq!((b[27], 29 + b[28] as usize), (0xeb, 61));
        assert_eq!((b[52], 54 + b[53] as usize), (0x74, 61));
    }

    #[test]
    fn the_output_code_keeps_the_titles_else_path() {
        let c = output_code(1920, 1080);
        assert_eq!(c.len(), OUTPUT.bytes.len());
        assert_eq!(c[0], 0xb8);
        assert_eq!(c[1..5], 1920u32.to_le_bytes());
        assert_eq!(c[5..11], [0x89, 0x86, 0x04, 0x02, 0x00, 0x00]);
        assert_eq!(c[12..16], 1080u32.to_le_bytes());
        assert_eq!(c[16..22], [0x89, 0xbe, 0x08, 0x02, 0x00, 0x00]);
        let target = |op_end: usize| {
            (OUTPUT.at + op_end) as i64
                + i64::from(i32::from_le_bytes(
                    c[op_end - 4..op_end].try_into().unwrap(),
                ))
        };
        assert_eq!(c[22..24], [0x8b, 0x2d]);
        assert_eq!(target(28), SCREEN_HEIGHT as i64);
        assert_eq!(c[32], 0xe8);
        assert_eq!(target(37), SET_SCREEN_SIZE as i64);
        assert_eq!(c[37..40], [0x39, 0xfd, 0x74]);
        assert_eq!(41 + c[40] as usize, 61, "je lands at the end");
        assert_eq!(c[43], 0xe8);
        assert_eq!(target(48), HEIGHT_CHANGED as i64);
        assert_eq!(c[48], 0xeb);
        assert_eq!(50 + c[49] as usize, 61, "jmp lands at the end");
        assert!(c[50..].iter().all(|&x| x == 0xcc));
    }

    #[test]
    fn the_scale_codes() {
        let own = own_scale_code(0.5);
        assert_eq!(own[..6], OWN_SCALE.bytes[..6]);
        assert_eq!(own[6..], 0.5f32.to_le_bytes());
        assert_eq!(OWN_SCALE.bytes[6..], (2.0f32 / 3.0).to_le_bytes());
        let ffx = ffx_scale_code(0.75);
        assert_eq!(ffx.len(), FFX_SCALE.bytes.len());
        assert_eq!(ffx[0x64..0x68], 0.75f32.to_le_bytes());
        for at in [0x28, 0x32] {
            assert_eq!(
                ffx[at..at + 4],
                [0xc5, 0xfa, 0x10, 0x05],
                "vmovss xmm0, [rip+d]"
            );
            let disp = i32::from_le_bytes(ffx[at + 4..at + 8].try_into().unwrap());
            assert_eq!(at as i32 + 8 + disp, 0x64);
        }
        // Only the two displacements and the padding change.
        let changed: Vec<usize> = (0..ffx.len())
            .filter(|&i| ffx[i] != FFX_SCALE.bytes[i])
            .collect();
        assert!(changed.iter().all(|&i| (0x2c..0x30).contains(&i)
            || (0x36..0x3a).contains(&i)
            || (0x64..0x68).contains(&i)));
        assert_eq!(picker_code(7), [0xb8, 7, 0, 0, 0, 0xc3]);
        assert_eq!(
            pool_check_code(),
            [0x48, 0x3d, 0xff, 0xff, 0x1f, 0x00, 0xeb, 0x01]
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_site_is_written_only_over_its_bytes() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, VirtualAlloc, VirtualFree,
        };
        // SAFETY: fresh memory of our own, read-only to code as the image's is.
        unsafe {
            let place =
                VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, 0x40) as *mut u8;
            assert!(!place.is_null());
            let site = Site {
                at: 0x100,
                what: "test",
                bytes: OWN_SCALE.bytes,
            };
            std::ptr::copy_nonoverlapping(site.bytes.as_ptr(), place.add(0x100), site.bytes.len());
            let mut old = 0;
            windows_sys::Win32::System::Memory::VirtualProtect(
                place.cast(),
                0x1000,
                PAGE_EXECUTE_READ,
                &mut old,
            );
            assert_eq!(
                write(place as usize, 0x1000, &site, &own_scale_code(0.5)),
                Patched::Done
            );
            assert_eq!(
                std::slice::from_raw_parts(place.add(0x106), 4),
                0.5f32.to_le_bytes()
            );
            // Already changed: its bytes differ now, nothing is written again.
            assert_eq!(
                write(place as usize, 0x1000, &site, &own_scale_code(0.75)),
                Patched::Differs
            );
            assert_eq!(
                std::slice::from_raw_parts(place.add(0x106), 4),
                0.5f32.to_le_bytes()
            );
            let far = Site {
                at: 0xffa,
                what: "test",
                bytes: OWN_SCALE.bytes,
            };
            assert!(matches!(
                write(place as usize, 0x1000, &far, &own_scale_code(0.5)),
                Patched::Failed(_)
            ));
            VirtualFree(place.cast(), 0, MEM_RELEASE);
        }
    }
}
