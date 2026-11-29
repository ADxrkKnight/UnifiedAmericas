//! Privacy-first, abuse-resistant HTTPS diagnostics reporter for Vertex Launcher.
//!
//! Features:
//! - Saves a local copy of every completed session's scrubbed report & log tail
//!   into `<portable>\logs\reports\` (falling back to `%LOCALAPPDATA%\Vertex\build-logs\`).
//! - Performs a two-step anti-spam upload handshake against the Cloudflare Worker:
//!   1. `POST /v1/challenge` -> receives a short-lived HMAC-signed single-use nonce.
//!   2. Solves a lightweight SHA-256 Proof-of-Work bound to the exact report bytes.
//!   3. `POST /v1/report` with proof headers -> Worker verifies signature, burns the
//!      one-time challenge ID, enforces Build ID allow-lists & rate/dedup budgets,
//!      and forwards to Fluxer with `allowed_mentions: { parse: [] }`.
//!
//! Privacy guarantees:
//! - Never collects IP addresses, hostnames, Windows usernames, machine GUIDs,
//!   hardware serials, or full filesystem paths.
//! - Rejects non-HTTPS remote URLs (HTTP allowed only for localhost/127.0.0.1 dev).

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::runner::{Kind, RunFinish, tail};
use crate::settings::{GdkxStatus, Profile};
use crate::system::SystemInfo;

/// Release Build ID baked at compile time via `VERTEX_BUILD_ID` (defaults to launcher version).
pub const LAUNCHER_BUILD_ID: &str = match option_env!("VERTEX_BUILD_ID") {
    Some(id) => id,
    None => concat!("vertex-", env!("CARGO_PKG_VERSION")),
};

/// Default HTTPS collector URL (can be overridden at compile time via
/// `VERTEX_DIAGNOSTICS_URL` or at runtime in Settings -> Advanced).
pub const DEFAULT_COLLECTOR_URL: &str = match option_env!("VERTEX_DIAGNOSTICS_URL") {
    Some(u) => u,
    None => "https://vertex-collector.vercel.app/v1/report",
};

/// Optional compile-time ingest key sent in `X-Vertex-Ingest-Key` if configured.
pub const DEFAULT_INGEST_KEY: &str = match option_env!("VERTEX_DIAGNOSTICS_KEY") {
    Some(k) => k,
    None => "",
};

const MAX_LOG_TAIL_BYTES: usize = 32 * 1024;
const MAX_HIGHLIGHTS: usize = 25;
const MAX_LOCAL_REPORTS: usize = 50;
const MAX_POW_DIFFICULTY: u32 = 22;
static REPORT_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Serialize)]
pub struct DiagnosticReport {
    pub schema_version: u32,
    pub report_id: String,
    pub sent_at_utc: String,
    pub trigger: String,
    pub build: BuildMeta,
    pub specs: HardwareSpecs,
    pub config: LaunchConfig,
    pub session: SessionOutcome,
    pub log_tail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct BuildMeta {
    pub build_id: String,
    pub launcher_version: String,
    pub engine_exe_name: Option<String>,
    pub engine_build: Option<String>,
    pub engine_size_bytes: Option<u64>,
    pub engine_sha256: Option<String>,
    pub os_version: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct HardwareSpecs {
    pub gpu_name: Option<String>,
    pub gpu_vendor_id: Option<String>,
    pub gpu_vram_mb: Option<u64>,
    pub gpu_shared_mb: Option<u64>,
    pub gpu_driver: Option<String>,
    pub gpu_driver_nvidia: Option<String>,
    pub gpu_tiled_tier: Option<i32>,
    pub gpu_dxr_tier: Option<String>,
    pub cpu_name: String,
    pub cpu_threads: u32,
    pub avx2: bool,
    pub ram_mb: u64,
    pub display: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct LaunchConfig {
    pub console: String,
    pub preset: String,
    pub output_resolution: String,
    pub fullscreen: bool,
    pub dlss: String,
    pub dlss_available: bool,
    pub render_scale: Option<f32>,
    pub lod_bias: Option<f32>,
    pub ray_tracing: &'static str,
    pub gdkx_active: bool,
    pub gdkx_version: Option<String>,
    pub dred_light: bool,
    pub join_barriers: bool,
    pub submit_frames: u32,
    pub texture_room_percent: u32,
    pub card_buffers_mb: u64,
    pub card_windows_mb: u64,
    pub extra_env_keys: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SessionOutcome {
    pub kind: String,
    pub exit_code: Option<i32>,
    pub exit_code_hex: Option<String>,
    pub exit_code_name: Option<String>,
    pub crashed: bool,
    pub stopped_by_user: bool,
    pub duration_secs: u64,
    pub window_seen: bool,
    pub fps_last: Option<f32>,
    pub fps_avg: Option<f32>,
    pub ms_last: Option<f32>,
    pub error_highlights: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SendOutcome {
    pub ok: bool,
    pub status_code: Option<u16>,
    pub report_id: String,
    pub endpoint: String,
    pub sent_at_utc: String,
    pub deduplicated: bool,
    pub local_path: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DiagnosticsStatus {
    pub enabled: bool,
    pub build_id: String,
    pub endpoint: String,
    pub endpoint_configured: bool,
    pub build_logs_dir: String,
    pub last: Option<SendOutcome>,
}

#[derive(Clone, Debug)]
pub struct SessionInput {
    pub kind: String,
    pub exit_code: Option<i32>,
    pub stopped_by_user: bool,
    pub duration_secs: u64,
    pub window_seen: bool,
    pub fps_last: Option<f32>,
    pub fps_avg: Option<f32>,
    pub ms_last: Option<f32>,
}

impl From<&RunFinish> for SessionInput {
    fn from(f: &RunFinish) -> Self {
        let kind = match f.kind {
            Kind::Play => "play",
            Kind::Prebuild => "prebuild",
            Kind::TranslateShaders => "translate-shaders",
        }
        .to_string();
        SessionInput {
            kind,
            exit_code: f.exit_code,
            stopped_by_user: f.stopped_by_user,
            duration_secs: f.duration_secs,
            window_seen: f.window_seen,
            fps_last: f.fps_last,
            fps_avg: f.fps_avg,
            ms_last: f.ms_last,
        }
    }
}

/// Resolves where local user copies of build logs/reports are stored:
/// `<portable_install>\logs\reports\` when a portable `logs\` folder exists,
/// otherwise `%LOCALAPPDATA%\Vertex\build-logs\`.
pub fn build_logs_dir(victory_exe: Option<&Path>) -> PathBuf {
    if let Some(v) = victory_exe {
        let wd = crate::runner::workdir(v);
        let portable_logs = wd.join("logs");
        if portable_logs.is_dir() {
            return portable_logs.join("reports");
        }
    }
    #[cfg(not(test))]
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let portable_logs = dir.join("logs");
        if portable_logs.is_dir() {
            return portable_logs.join("reports");
        }
    }
    crate::settings::launcher_dir().join("build-logs")
}

/// Saves the scrubbed JSON report and log tail locally so the user always has
/// their own copy (and Report ID) in the build-logs folder.
pub fn save_local_report(dir: &Path, report: &DiagnosticReport) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let json_path = dir.join(format!("vertex-report-{}.json", report.report_id));
    let mut summary = serde_json::to_value(report).map_err(|e| e.to_string())?;
    if let Some(obj) = summary.as_object_mut() {
        obj.remove("log_tail");
    }
    let json_text = serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?;
    std::fs::write(&json_path, json_text).map_err(|e| format!("{}: {e}", json_path.display()))?;

    if !report.log_tail.trim().is_empty() {
        let log_path = dir.join(format!("vertex-log-{}.txt", report.report_id));
        let _ = std::fs::write(&log_path, &report.log_tail);
    }

    prune_old_reports(dir, MAX_LOCAL_REPORTS);
    Ok(json_path)
}

fn prune_old_reports(dir: &Path, keep_reports: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut json_files: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("vertex-report-") && n.ends_with(".json"))
        })
        .map(|p| {
            let m = std::fs::metadata(&p)
                .and_then(|m| m.modified())
                .unwrap_or(UNIX_EPOCH);
            (m, p)
        })
        .collect();
    if json_files.len() <= keep_reports {
        return;
    }
    json_files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, old_json) in json_files.into_iter().skip(keep_reports) {
        if let Some(stem) = old_json
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("vertex-report-"))
            .and_then(|n| n.strip_suffix(".json"))
        {
            let _ = std::fs::remove_file(dir.join(format!("vertex-log-{stem}.txt")));
        }
        let _ = std::fs::remove_file(old_json);
    }
}

/// Resolves the collector HTTPS endpoint: profile override -> runtime env -> compile-time default.
pub fn resolve_endpoint(profile: &Profile) -> String {
    let custom = profile.diagnostics_url.trim();
    if !custom.is_empty() {
        return custom.to_string();
    }
    if let Ok(env_url) = std::env::var("VERTEX_DIAGNOSTICS_URL") {
        let t = env_url.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    DEFAULT_COLLECTOR_URL.trim().to_string()
}

pub fn resolve_ingest_key() -> String {
    if let Ok(k) = std::env::var("VERTEX_DIAGNOSTICS_KEY") {
        let t = k.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    DEFAULT_INGEST_KEY.trim().to_string()
}

pub fn status_for(
    profile: &Profile,
    victory_exe: Option<&Path>,
    last: Option<SendOutcome>,
) -> DiagnosticsStatus {
    let endpoint = resolve_endpoint(profile);
    let endpoint_configured = parse_collector_url(&endpoint).is_ok();
    DiagnosticsStatus {
        enabled: profile.diagnostics_enabled,
        build_id: LAUNCHER_BUILD_ID.to_string(),
        endpoint,
        endpoint_configured,
        build_logs_dir: build_logs_dir(victory_exe).display().to_string(),
        last,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedUrl {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

/// Parses and validates a collector URL. Remote endpoints MUST use `https://`.
/// Plain `http://` is accepted ONLY for `localhost` / `127.0.0.1` local testing.
pub fn parse_collector_url(url: &str) -> Result<ParsedUrl, String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("collector URL is not configured".into());
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("collector URL contains invalid whitespace or control characters".into());
    }
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("collector URL must start with https://".into());
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err("collector URL has an invalid host".into());
    }
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        let parsed: u16 = p
            .parse()
            .map_err(|_| "collector URL has an invalid port".to_string())?;
        (h.to_string(), parsed)
    } else {
        (authority.to_string(), if https { 443 } else { 80 })
    };
    if host.is_empty() {
        return Err("collector URL host is empty".into());
    }
    if !https && !host.eq_ignore_ascii_case("localhost") && host != "127.0.0.1" {
        return Err("remote diagnostics collector must use https://".into());
    }
    Ok(ParsedUrl {
        https,
        host,
        port,
        path: path.to_string(),
    })
}

/// Derives `/v1/challenge` from a `/v1/report` collector URL.
pub fn challenge_url_for(report_url: &ParsedUrl) -> ParsedUrl {
    let mut out = report_url.clone();
    if let Some(prefix) = out.path.strip_suffix("/v1/report") {
        out.path = format!("{prefix}/v1/challenge");
    } else if let Some(prefix) = out.path.strip_suffix("/report") {
        out.path = format!("{prefix}/challenge");
    } else {
        let trimmed = out.path.trim_end_matches('/');
        out.path = format!("{trimmed}/v1/challenge");
    }
    out
}

/// Decodes a Windows / NTSTATUS / DXGI process exit code into `(hex, symbolic_name)`.
pub fn describe_exit_code(code: i32) -> (String, &'static str) {
    let u = code as u32;
    let hex = format!("0x{u:08X}");
    let name = match u {
        0 => "EXIT_OK",
        1 => "EXIT_ERROR",
        101 => "RUST_PANIC",
        0xC000_0094 => "STATUS_INTEGER_DIVIDE_BY_ZERO",
        0xC000_0005 => "STATUS_ACCESS_VIOLATION",
        0xC000_00FD => "STATUS_STACK_OVERFLOW",
        0xC000_0409 => "STATUS_STACK_BUFFER_OVERRUN",
        0xC000_001D => "STATUS_ILLEGAL_INSTRUCTION",
        0xC000_0096 => "STATUS_PRIVILEGED_INSTRUCTION",
        0xC000_0006 => "STATUS_IN_PAGE_ERROR",
        0xC000_0017 => "STATUS_NO_MEMORY",
        0xC000_0135 => "STATUS_DLL_NOT_FOUND",
        0xC000_0139 => "STATUS_ENTRYPOINT_NOT_FOUND",
        0xC000_013A => "STATUS_CONTROL_C_EXIT",
        0xC000_0374 => "STATUS_HEAP_CORRUPTION",
        0x8000_0003 => "STATUS_BREAKPOINT",
        0x887A_0005 => "DXGI_ERROR_DEVICE_REMOVED",
        0x887A_0006 => "DXGI_ERROR_DEVICE_HUNG",
        0x887A_0007 => "DXGI_ERROR_DEVICE_RESET",
        0x8007_000E => "E_OUTOFMEMORY",
        0x4001_0004 => "DBG_TERMINATE_PROCESS",
        _ => "EXIT_UNKNOWN",
    };
    (hex, name)
}

fn format_dxr_tier(tier: Option<i32>) -> Option<String> {
    tier.map(|t| match t {
        0 => "Not Supported".into(),
        10 => "Tier 1.0".into(),
        11 => "Tier 1.1".into(),
        12 => "Tier 1.2".into(),
        other => format!("Tier {other}"),
    })
}

fn utc_now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (y, m, d, hh, mm, ss) = civil_from_unix(secs);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

/// Howard Hinnant's civil-from-days algorithm (UTC, zero external crates).
fn civil_from_unix(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hh = (rem / 3600) as u32;
    let mm = ((rem % 3600) / 60) as u32;
    let ss = (rem % 60) as u32;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d, hh, mm, ss)
}

fn make_report_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let seq = REPORT_SEQ.fetch_add(1, Ordering::Relaxed);
    let mix = millis.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ seq.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    format!("vtx-{:08x}-{:04x}", (millis & 0xFFFF_FFFF) as u32, (mix >> 48) as u16)
}

// ------------------------------------------------------------------ Pure-Rust SHA-256 (FIPS 180-4)

struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Sha256 {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    fn new() -> Self {
        Self {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn compress(h: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(Self::K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                Self::compress(&mut self.h, &block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let block: &[u8; 64] = data[..64].try_into().unwrap();
            Self::compress(&mut self.h, block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            Self::compress(&mut self.h, &block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        Self::compress(&mut self.h, &block);
        let mut out = [0u8; 32];
        for (i, word) in self.h.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}

pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize()
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn leading_zero_bits(digest: &[u8; 32]) -> u32 {
    let mut bits = 0u32;
    for &b in digest {
        if b == 0 {
            bits += 8;
        } else {
            bits += b.leading_zeros();
            break;
        }
    }
    bits
}

/// Solves a SHA-256 Proof-of-Work bound to `nonce` and `report_sha256`.
pub fn solve_pow(nonce: &str, report_sha256: &str, difficulty: u32) -> Result<String, String> {
    if difficulty > MAX_POW_DIFFICULTY {
        return Err(format!(
            "collector requested unsupported PoW difficulty ({difficulty} > {MAX_POW_DIFFICULTY})"
        ));
    }
    let prefix = format!("{nonce}:{report_sha256}:");
    let mut buf = Vec::with_capacity(prefix.len() + 20);
    for counter in 0u64..16_000_000 {
        buf.clear();
        buf.extend_from_slice(prefix.as_bytes());
        buf.extend_from_slice(counter.to_string().as_bytes());
        let digest = sha256_bytes(&buf);
        if leading_zero_bits(&digest) >= difficulty {
            return Ok(counter.to_string());
        }
    }
    Err("could not solve proof-of-work within iteration cap".into())
}

/// Computes and caches the SHA-256 of the engine binary (recomputed only if path/size/mtime changes).
fn engine_sha256_cached(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let key = (path.to_path_buf(), size, mtime);
    static CACHE: Mutex<Option<((PathBuf, u64, u64), String)>> = Mutex::new(None);
    if let Ok(guard) = CACHE.lock()
        && let Some((k, hash)) = guard.as_ref()
        && *k == key
    {
        return Some(hash.clone());
    }
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
    }
    let hash = hex_encode(&hasher.finalize());
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some((key, hash.clone()));
    }
    Some(hash)
}

// ------------------------------------------------------------------ Sanitization

fn replace_ascii_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    let h_lower = haystack.to_ascii_lowercase();
    let n_lower = needle.to_ascii_lowercase();
    if !h_lower.contains(&n_lower) {
        return haystack.to_string();
    }
    let mut out = String::with_capacity(haystack.len());
    let mut pos = 0;
    while let Some(rel) = h_lower[pos..].find(&n_lower) {
        let idx = pos + rel;
        out.push_str(&haystack[pos..idx]);
        out.push_str(replacement);
        pos = idx + needle.len();
    }
    out.push_str(&haystack[pos..]);
    out
}

/// Scrubs `<Drive>:\Users\<name>\` and `<Drive>:/Users/<name>/` patterns regardless of which
/// Windows username appears in a log line.
fn scrub_users_paths(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 9 < bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
            && input[i + 3..].len() >= 6
            && (input[i + 3..i + 9].eq_ignore_ascii_case("users\\")
                || input[i + 3..i + 9].eq_ignore_ascii_case("users/"))
        {
            let sep = bytes[i + 8];
            let mut end = i + 9;
            while end < bytes.len()
                && bytes[end] != b'\\'
                && bytes[end] != b'/'
                && !bytes[end].is_ascii_whitespace()
                && bytes[end] != b'"'
                && bytes[end] != b'\''
            {
                end += 1;
            }
            out.push_str("<USER_DIR>");
            if end < bytes.len() && (bytes[end] == b'\\' || bytes[end] == b'/') {
                out.push(sep as char);
                end += 1;
            }
            i = end;
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Scrubs absolute path values from known `VICTORY_*` log header lines (`KEY=C:\...`).
fn scrub_path_env_lines(input: &str) -> String {
    const PATH_KEYS: &[&str] = &[
        "VICTORY_GAME_DIR=",
        "VICTORY_CACHE_DIR=",
        "VICTORY_DATA_DIR=",
        "VICTORY_DLSS_PLUGIN=",
        "VICTORY_DLSS_SDK=",
        "VICTORY_NATIVE_KEYS=",
        "VICTORY_XG_DLL=",
        "VICTORY_LOG_FILE=",
    ];
    let mut out = String::with_capacity(input.len());
    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_start();
        if let Some(key) = PATH_KEYS.iter().find(|&&k| trimmed.starts_with(k)) {
            out.push_str(key);
            out.push_str("<REDACTED_PATH>");
        } else {
            out.push_str(line);
        }
    }
    out
}

/// Removes local filesystem paths, usernames, and hostnames from any diagnostic text.
pub fn sanitize_text(text: &str, profile: &Profile, victory_exe: Option<&Path>) -> String {
    let mut s = scrub_path_env_lines(text);

    let mut pairs: Vec<(String, &'static str)> = Vec::new();
    let mut add = |val: &str, token: &'static str| {
        let t = val.trim();
        if t.len() >= 3 {
            pairs.push((t.to_string(), token));
            if t.contains('\\') {
                pairs.push((t.replace('\\', "/"), token));
            }
        }
    };

    if !profile.game_exe.trim().is_empty() {
        add(&profile.game_exe, "<GAME_EXE>");
        if let Some(p) = Path::new(profile.game_exe.trim()).parent() {
            add(&p.display().to_string(), "<GAME_DIR>");
        }
    }
    if let Some(v) = victory_exe {
        add(&v.display().to_string(), "<ENGINE_EXE>");
        if let Some(p) = v.parent() {
            add(&p.display().to_string(), "<ENGINE_DIR>");
        }
        let wd = crate::runner::workdir(v);
        add(&wd.display().to_string(), "<VERTEX_DIR>");
    }
    add(&profile.victory_exe, "<ENGINE_EXE>");
    add(&profile.cache_dir, "<CACHE_DIR>");
    add(&profile.data_dir, "<DATA_DIR>");
    add(&profile.dlss_sdk_dir, "<DLSS_SDK>");
    add(&profile.gdkx_path, "<GDKX>");
    add(&crate::settings::launcher_dir().display().to_string(), "<LAUNCHER_DIR>");

    for (var, token) in [
        ("USERPROFILE", "<USER_DIR>"),
        ("LOCALAPPDATA", "<LOCALAPPDATA>"),
        ("APPDATA", "<APPDATA>"),
        ("COMPUTERNAME", "<HOST>"),
    ] {
        if let Ok(val) = std::env::var(var) {
            add(&val, token);
        }
    }

    pairs.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    for (needle, token) in pairs {
        s = replace_ascii_case_insensitive(&s, &needle, token);
    }

    s = scrub_users_paths(&s);

    if let Ok(user) = std::env::var("USERNAME") {
        let u = user.trim();
        if u.len() >= 3 {
            for sep in ['\\', '/'] {
                let pat = format!("{sep}{u}{sep}");
                let rep = format!("{sep}<USER>{sep}");
                s = replace_ascii_case_insensitive(&s, &pat, &rep);
            }
        }
    }

    s
}

/// Pulls up to [`MAX_HIGHLIGHTS`] high-signal error / crash / BVH lines from a sanitized log.
pub fn extract_error_highlights(sanitized_log: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in sanitized_log.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        let interesting = line.contains(" ERROR ")
            || lower.starts_with("error:")
            || lower.contains("fatal")
            || lower.contains("panicked at")
            || (lower.contains("thread '") && lower.contains("panicked"))
            || lower.contains("dred")
            || lower.contains("device_removed")
            || lower.contains("device_hung")
            || lower.contains("0x887a")
            || lower.contains("0xc000")
            || lower.contains("divide by zero")
            || lower.contains("access violation")
            || lower.contains("ray-tracing structure builder")
            || lower.contains("bvh_builder");
        if !interesting {
            continue;
        }
        let clipped: String = line.chars().take(240).collect();
        if seen.insert(clipped.clone()) {
            out.push(clipped);
            if out.len() >= MAX_HIGHLIGHTS {
                break;
            }
        }
    }
    out
}

fn read_engine_build_txt(victory_exe: Option<&Path>, profile: &Profile) -> Option<String> {
    let dir = victory_exe?.parent()?;
    let txt = std::fs::read_to_string(dir.join("BUILD.txt")).ok()?;
    let trimmed = txt.trim();
    if trimmed.is_empty() {
        return None;
    }
    let clean = sanitize_text(trimmed, profile, victory_exe);
    Some(clean.chars().take(200).collect())
}

/// Builds a complete, privacy-scrubbed [`DiagnosticReport`] ready for local archive, preview, or HTTPS upload.
#[allow(clippy::too_many_arguments)]
pub fn build_report(
    trigger: &str,
    profile: &Profile,
    system: &SystemInfo,
    victory_exe: Option<&Path>,
    gdkx: &GdkxStatus,
    dlss_available: bool,
    session: &SessionInput,
    log_path: &Path,
) -> DiagnosticReport {
    let engine_exe_name = victory_exe
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(String::from);
    let engine_size_bytes = victory_exe
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| m.len());
    let engine_sha256 = victory_exe.and_then(engine_sha256_cached);
    let engine_build = read_engine_build_txt(victory_exe, profile);

    let gpu = system.gpu.as_ref();
    let specs = HardwareSpecs {
        gpu_name: gpu.map(|g| g.name.clone()),
        gpu_vendor_id: gpu.map(|g| format!("0x{:04X}", g.vendor_id)),
        gpu_vram_mb: gpu.map(|g| g.vram_mb),
        gpu_shared_mb: gpu.map(|g| g.shared_mb),
        gpu_driver: gpu.map(|g| g.driver.clone()),
        gpu_driver_nvidia: gpu.and_then(|g| g.driver_nvidia.clone()),
        gpu_tiled_tier: gpu.and_then(|g| g.tiled_tier),
        gpu_dxr_tier: format_dxr_tier(gpu.and_then(|g| g.dxr_tier)),
        cpu_name: system.cpu_name.clone(),
        cpu_threads: system.cpu_threads,
        avx2: system.avx2,
        ram_mb: system.ram_mb,
        display: format!(
            "{}x{}@{}Hz",
            system.display_width, system.display_height, system.display_hz
        ),
    };

    let ray_tracing = if profile.bvh_ray_tracing {
        if profile.bvh_quarantine {
            "bvh-quarantine"
        } else {
            "bvh"
        }
    } else if profile.reflections {
        "miss-fallback"
    } else {
        "off"
    };

    let config = LaunchConfig {
        console: profile.effective_console().arg().to_string(),
        preset: serde_json::to_value(profile.preset)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "balanced".into()),
        output_resolution: profile.output_resolution.clone(),
        fullscreen: profile.fullscreen,
        dlss: serde_json::to_value(profile.dlss)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "off".into()),
        dlss_available,
        render_scale: profile.render_scale,
        lod_bias: profile.lod_bias,
        ray_tracing,
        gdkx_active: profile.use_gdkx && gdkx.installed,
        gdkx_version: gdkx.installed.then(|| gdkx.version.clone()).flatten(),
        dred_light: profile.dred_light,
        join_barriers: profile.join_barriers,
        submit_frames: profile.submit_frames,
        texture_room_percent: profile.texture_room_percent,
        card_buffers_mb: profile.card_buffers_mb,
        card_windows_mb: profile.card_windows_mb,
        extra_env_keys: profile.extra_env.keys().cloned().collect(),
    };

    let (_, raw_lines) = tail(log_path, 250);
    let raw_joined = raw_lines.join("\n");
    let mut sanitized_log = sanitize_text(&raw_joined, profile, victory_exe);
    if sanitized_log.len() > MAX_LOG_TAIL_BYTES {
        let mut start = sanitized_log.len() - MAX_LOG_TAIL_BYTES;
        while !sanitized_log.is_char_boundary(start) {
            start += 1;
        }
        sanitized_log = sanitized_log[start..].to_string();
    }

    let error_highlights = extract_error_highlights(&sanitized_log);
    let (exit_code_hex, exit_code_name) = match session.exit_code {
        Some(c) => {
            let (h, n) = describe_exit_code(c);
            (Some(h), Some(n.to_string()))
        }
        None => (None, None),
    };
    let crashed = !session.stopped_by_user && session.exit_code.is_some_and(|c| c != 0);

    DiagnosticReport {
        schema_version: 1,
        report_id: make_report_id(),
        sent_at_utc: utc_now_iso(),
        trigger: trigger.to_string(),
        build: BuildMeta {
            build_id: LAUNCHER_BUILD_ID.to_string(),
            launcher_version: env!("CARGO_PKG_VERSION").to_string(),
            engine_exe_name,
            engine_build,
            engine_size_bytes,
            engine_sha256,
            os_version: system.os_version.clone(),
        },
        specs,
        config,
        session: SessionOutcome {
            kind: session.kind.clone(),
            exit_code: session.exit_code,
            exit_code_hex,
            exit_code_name,
            crashed,
            stopped_by_user: session.stopped_by_user,
            duration_secs: session.duration_secs,
            window_seen: session.window_seen,
            fps_last: session.fps_last,
            fps_avg: session.fps_avg,
            ms_last: session.ms_last,
            error_highlights,
        },
        log_tail: sanitized_log,
    }
}

#[derive(Deserialize)]
struct ChallengeResponse {
    challenge_id: String,
    nonce: String,
    difficulty: u32,
    expires_at: u64,
    sig: String,
}

#[derive(Deserialize)]
struct ReportResponse {
    #[serde(default)]
    deduplicated: bool,
}

/// Performs the single-use Challenge + SHA-256 PoW handshake and POSTs the report over HTTPS.
pub fn send_report(
    endpoint: &str,
    report: &DiagnosticReport,
    local_path: Option<String>,
) -> SendOutcome {
    let sent_at_utc = utc_now_iso();
    let fail = |status_code: Option<u16>, err: String| SendOutcome {
        ok: false,
        status_code,
        report_id: report.report_id.clone(),
        endpoint: endpoint.to_string(),
        sent_at_utc: sent_at_utc.clone(),
        deduplicated: false,
        local_path: local_path.clone(),
        error: Some(err),
    };

    let parsed = match parse_collector_url(endpoint) {
        Ok(p) => p,
        Err(e) => return fail(None, e),
    };
    let body = match serde_json::to_vec(report) {
        Ok(b) => b,
        Err(e) => return fail(None, format!("failed to serialize report: {e}")),
    };
    let ingest_key = resolve_ingest_key();

    // Step 1: Request a short-lived, single-use signed challenge from the collector.
    let challenge_url = challenge_url_for(&parsed);
    let challenge_req = serde_json::json!({
        "schema_version": 1,
        "build_id": report.build.build_id,
    })
    .to_string();
    let mut base_headers: Vec<(String, String)> = vec![("X-Vertex-Schema".into(), "1".into())];
    if !ingest_key.is_empty() {
        base_headers.push(("X-Vertex-Ingest-Key".into(), ingest_key.clone()));
    }

    let (ch_status, ch_body) =
        match winhttp_post_json(&challenge_url, challenge_req.as_bytes(), &base_headers) {
            Ok(r) => r,
            Err(e) => return fail(None, format!("challenge request failed: {e}")),
        };
    if !(200..300).contains(&ch_status) {
        let snippet: String = ch_body.trim().chars().take(160).collect();
        return fail(
            Some(ch_status),
            if snippet.is_empty() {
                format!("challenge rejected (HTTP {ch_status})")
            } else {
                format!("challenge rejected (HTTP {ch_status}): {snippet}")
            },
        );
    }
    let ch: ChallengeResponse = match serde_json::from_str(&ch_body) {
        Ok(c) => c,
        Err(e) => return fail(Some(ch_status), format!("invalid challenge response: {e}")),
    };

    // Step 2: Solve lightweight SHA-256 PoW bound to the exact serialized report bytes.
    let report_sha256 = hex_encode(&sha256_bytes(&body));
    let pow_nonce = match solve_pow(&ch.nonce, &report_sha256, ch.difficulty) {
        Ok(n) => n,
        Err(e) => return fail(None, e),
    };

    // Step 3: POST the raw report bytes with the signed single-use challenge + PoW headers.
    let mut report_headers = base_headers;
    report_headers.push(("X-Vertex-Build-Id".into(), report.build.build_id.clone()));
    report_headers.push(("X-Vertex-Challenge-Id".into(), ch.challenge_id));
    report_headers.push(("X-Vertex-Challenge-Nonce".into(), ch.nonce));
    report_headers.push(("X-Vertex-Challenge-Diff".into(), ch.difficulty.to_string()));
    report_headers.push(("X-Vertex-Challenge-Exp".into(), ch.expires_at.to_string()));
    report_headers.push(("X-Vertex-Challenge-Sig".into(), ch.sig));
    report_headers.push(("X-Vertex-Pow-Nonce".into(), pow_nonce));

    match winhttp_post_json(&parsed, &body, &report_headers) {
        Ok((status, resp_body)) => {
            let ok = (200..300).contains(&status);
            let deduplicated = ok
                && serde_json::from_str::<ReportResponse>(&resp_body)
                    .map(|r| r.deduplicated)
                    .unwrap_or(false);
            let error = if ok {
                None
            } else {
                let snippet: String = resp_body.trim().chars().take(160).collect();
                Some(if snippet.is_empty() {
                    format!("collector returned HTTP {status}")
                } else {
                    format!("collector returned HTTP {status}: {snippet}")
                })
            };
            SendOutcome {
                ok,
                status_code: Some(status),
                report_id: report.report_id.clone(),
                endpoint: endpoint.to_string(),
                sent_at_utc,
                deduplicated,
                local_path,
                error,
            }
        }
        Err(e) => fail(None, e),
    }
}

#[cfg(windows)]
fn winhttp_post_json(
    url: &ParsedUrl,
    body: &[u8],
    extra_headers: &[(String, String)],
) -> Result<(u16, String), String> {
    use core::ffi::c_void;
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
        WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetTimeouts,
    };
    use windows::core::{HSTRING, PCWSTR};

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: handle was returned by WinHttpOpen / Connect / OpenRequest.
                let _ = unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    let agent = HSTRING::from(format!("Vertex-Launcher/{}", env!("CARGO_PKG_VERSION")));
    // SAFETY: WinHTTP session open with valid wide agent string and null proxy args.
    let mut session = unsafe {
        WinHttpOpen(
            &agent,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        // SAFETY: fallback to default proxy on older Windows configurations.
        session = unsafe {
            WinHttpOpen(
                &agent,
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        };
    }
    if session.is_null() {
        return Err("WinHttpOpen failed".into());
    }
    let session = Handle(session);

    // SAFETY: valid session handle with bounded millisecond timeouts.
    let _ = unsafe { WinHttpSetTimeouts(session.0, 5_000, 5_000, 8_000, 10_000) };

    let host = HSTRING::from(&url.host);
    // SAFETY: valid session handle and wide host string.
    let connect = unsafe { WinHttpConnect(session.0, &host, url.port, 0) };
    if connect.is_null() {
        return Err(format!("WinHttpConnect failed for {}:{}", url.host, url.port));
    }
    let connect = Handle(connect);

    let verb = HSTRING::from("POST");
    let path = HSTRING::from(&url.path);
    let flags = if url.https {
        WINHTTP_FLAG_SECURE
    } else {
        WINHTTP_OPEN_REQUEST_FLAGS(0)
    };
    // SAFETY: valid connection handle and wide verb/path strings.
    let request = unsafe {
        WinHttpOpenRequest(
            connect.0,
            &verb,
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            core::ptr::null(),
            flags,
        )
    };
    if request.is_null() {
        return Err("WinHttpOpenRequest failed".into());
    }
    let request = Handle(request);

    let mut header_str = String::from("Content-Type: application/json; charset=utf-8\r\n");
    for (k, v) in extra_headers {
        header_str.push_str(k);
        header_str.push_str(": ");
        header_str.push_str(v);
        header_str.push_str("\r\n");
    }
    let headers_w: Vec<u16> = header_str.encode_utf16().collect();
    let body_len = u32::try_from(body.len()).map_err(|_| "report body too large".to_string())?;

    // SAFETY: valid request handle; `headers_w` and `body` live across the synchronous call.
    unsafe {
        WinHttpSendRequest(
            request.0,
            Some(&headers_w),
            Some(body.as_ptr().cast()),
            body_len,
            body_len,
            0,
        )
    }
    .map_err(|e| format!("HTTPS send failed: {}", e.message()))?;

    // SAFETY: valid request handle after successful send.
    unsafe { WinHttpReceiveResponse(request.0, core::ptr::null_mut()) }
        .map_err(|e| format!("HTTPS response failed: {}", e.message()))?;

    let mut status_code: u32 = 0;
    let mut status_len = size_of::<u32>() as u32;
    let mut index = 0u32;
    // SAFETY: querying numeric HTTP status code into stack u32.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status_code).cast()),
            &raw mut status_len,
            &raw mut index,
        )
    }
    .map_err(|e| format!("HTTPS status query failed: {}", e.message()))?;

    let mut resp = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        let mut read = 0u32;
        // SAFETY: reading bounded chunk into stack buffer.
        if unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &raw mut read,
            )
        }
        .is_err()
            || read == 0
        {
            break;
        }
        resp.extend_from_slice(&chunk[..read as usize]);
        if resp.len() >= 4096 {
            break;
        }
    }
    Ok((status_code as u16, String::from_utf8_lossy(&resp).to_string()))
}

#[cfg(not(windows))]
fn winhttp_post_json(
    _url: &ParsedUrl,
    _body: &[u8],
    _extra_headers: &[(String, String)],
) -> Result<(u16, String), String> {
    Err("WinHTTP is only available on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Adapter;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            hex_encode(&sha256_bytes(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex_encode(&sha256_bytes(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex_encode(&sha256_bytes(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn pow_solver_produces_valid_leading_zero_digest_and_rejects_excessive_difficulty() {
        let report_hash = hex_encode(&sha256_bytes(br#"{"schema_version":1}"#));
        let sol = solve_pow("deadbeef01", &report_hash, 10).unwrap();
        let digest = sha256_bytes(format!("deadbeef01:{report_hash}:{sol}").as_bytes());
        assert!(leading_zero_bits(&digest) >= 10);
        assert!(solve_pow("deadbeef01", &report_hash, 28).is_err());
    }

    #[test]
    fn exit_code_decoder_identifies_windows_ntstatus_and_dxgi() {
        assert_eq!(describe_exit_code(0), ("0x00000000".into(), "EXIT_OK"));
        assert_eq!(
            describe_exit_code(-1073741676),
            ("0xC0000094".into(), "STATUS_INTEGER_DIVIDE_BY_ZERO")
        );
        assert_eq!(
            describe_exit_code(-1073741819),
            ("0xC0000005".into(), "STATUS_ACCESS_VIOLATION")
        );
        assert_eq!(
            describe_exit_code(0x887A_0006u32 as i32),
            ("0x887A0006".into(), "DXGI_ERROR_DEVICE_HUNG")
        );
    }

    #[test]
    fn collector_url_requires_https_for_remote_hosts_and_derives_challenge_path() {
        let ok = parse_collector_url("https://vertex-collector.example.workers.dev/v1/report").unwrap();
        assert!(ok.https);
        assert_eq!(ok.host, "vertex-collector.example.workers.dev");
        assert_eq!(ok.port, 443);
        assert_eq!(ok.path, "/v1/report");
        assert_eq!(challenge_url_for(&ok).path, "/v1/challenge");

        let local = parse_collector_url("http://127.0.0.1:8787/v1/report").unwrap();
        assert!(!local.https);
        assert_eq!(local.port, 8787);

        assert!(parse_collector_url("http://evil.example.com/v1/report").is_err());
        assert!(parse_collector_url("https://user:pass@example.com/v1/report").is_err());
        assert!(parse_collector_url("").is_err());
    }

    #[test]
    fn sanitizer_scrubs_user_and_game_paths_while_keeping_driver_versions() {
        let mut p = Profile::default();
        p.game_exe = r"D:\Games\SecretTitle\master.exe".into();
        p.cache_dir = r"C:\Users\AlicePlayer\AppData\Local\Vertex\cache".into();
        let raw = "VICTORY_GAME_DIR=D:\\Games\\SecretTitle\n\
                   opened C:\\Users\\AlicePlayer\\Documents\\save.dat\n\
                   GPU driver 32.0.15.8157 (NVIDIA 581.57) ERROR failed at D:\\Games\\SecretTitle\\master.exe";
        let clean = sanitize_text(raw, &p, Some(Path::new(r"D:\Vertex\bin\vertex-axx.exe")));
        assert!(!clean.contains("AlicePlayer"), "{clean}");
        assert!(!clean.contains("SecretTitle"), "{clean}");
        assert!(clean.contains("<USER_DIR>"), "{clean}");
        assert!(clean.contains("<GAME_EXE>"), "{clean}");
        assert!(clean.contains("32.0.15.8157"), "{clean}");
        assert!(clean.contains("581.57"), "{clean}");
    }

    #[test]
    fn build_report_and_local_archive_omit_pii_and_preserve_portable_logs_dir() {
        let dir = std::env::temp_dir().join(format!("vertex-diag-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let portable_bin = dir.join("bin");
        let portable_logs = dir.join("logs");
        std::fs::create_dir_all(&portable_bin).unwrap();
        std::fs::create_dir_all(&portable_logs).unwrap();
        let fake_exe = portable_bin.join("vertex-axx.exe");
        std::fs::write(&fake_exe, b"vertex-engine-binary-bytes").unwrap();
        let log_file = dir.join("last-run.log");
        std::fs::write(
            &log_file,
            "VICTORY_GAME_DIR=C:\\Users\\Bob\\Games\\V6\n\
             2026-11-28 INFO victory: started\n\
             2026-11-28 ERROR victory_gpu: DXGI_ERROR_DEVICE_HUNG at C:\\Users\\Bob\\cache\\x.bin\n\
             2026-11-28 WARN victory_gpu: the ray-tracing structure builder stays off\n",
        )
        .unwrap();

        let mut profile = Profile::default();
        profile.game_exe = r"C:\Users\Bob\Games\V6\master.exe".into();
        profile.bvh_ray_tracing = true;
        let sys = SystemInfo {
            adapters: Vec::new(),
            gpu: Some(Adapter {
                name: "NVIDIA GeForce RTX 5070".into(),
                vendor_id: 0x10de,
                vram_mb: 12_078,
                shared_mb: 16_000,
                driver: "32.0.15.9999".into(),
                driver_nvidia: Some("599.99".into()),
                tiled_tier: Some(3),
                dxr_tier: Some(12),
                software: false,
            }),
            ram_mb: 32_768,
            cpu_name: "AMD Ryzen 9 9950X3D".into(),
            cpu_threads: 32,
            avx2: true,
            display_width: 2560,
            display_height: 1440,
            display_hz: 144,
            os_version: "Windows 11 24H2 (26100.3476)".into(),
        };
        let gdkx = GdkxStatus {
            installed: false,
            xg_dll: None,
            version: None,
            source: "none",
        };
        let session = SessionInput {
            kind: "play".into(),
            exit_code: Some(-1073741676),
            stopped_by_user: false,
            duration_secs: 42,
            window_seen: true,
            fps_last: Some(28.5),
            fps_avg: Some(26.2),
            ms_last: Some(35.1),
        };

        let report = build_report(
            "session_end",
            &profile,
            &sys,
            Some(&fake_exe),
            &gdkx,
            true,
            &session,
            &log_file,
        );
        let json = serde_json::to_string(&report).unwrap();
        assert!(!json.contains("Bob"), "{json}");
        assert!(!json.contains("\"ip\""), "{json}");
        assert_eq!(report.build.build_id, LAUNCHER_BUILD_ID);
        assert_eq!(report.build.engine_sha256.as_ref().map(String::len), Some(64));
        assert_eq!(report.config.ray_tracing, "bvh");
        assert_eq!(report.specs.gpu_dxr_tier.as_deref(), Some("Tier 1.2"));
        assert_eq!(
            report.session.exit_code_name.as_deref(),
            Some("STATUS_INTEGER_DIVIDE_BY_ZERO")
        );
        assert!(report.session.crashed);
        assert_eq!(report.session.error_highlights.len(), 2);

        let reports_dir = build_logs_dir(Some(&fake_exe));
        assert_eq!(reports_dir, portable_logs.join("reports"));
        let saved = save_local_report(&reports_dir, &report).unwrap();
        assert!(saved.is_file());
        assert!(reports_dir.join(format!("vertex-log-{}.txt", report.report_id)).is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
