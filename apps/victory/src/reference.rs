//! `victory reference <exe>`: check a title build against the frame-rate
//! patch this tree carries, without running or writing anything.
//!
//! The patch in `victory_loader::frame_rate` rewrites three reads of the
//! title's frame-rate setting, and refuses any site whose bytes are not the
//! ones it expects. That refusal is safe but silent until a run reaches it,
//! so this command says it beforehand: which sites match this image, which do
//! not, and where each site lies.
//!
//! Everything here is read-only: the file is opened, parsed and hashed. No
//! page is made writable, nothing is written beside it, and the title is not
//! started.

use std::path::Path;

use anyhow::{Context, Result, bail};
use victory_loader::frame_rate::{Kind, Patched, SITES};
use victory_pe::ImageInfo;

/// Checks `file` (read-only) and prints what it is and whether the frame-rate
/// patch applies to it. Returns an error when a site does not match, so a
/// script can gate on it.
pub fn run(file: &Path) -> Result<()> {
    let data = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let info = ImageInfo::parse(&data).with_context(|| format!("parsing {}", file.display()))?;

    println!("file           {}", file.display());
    println!("file size      {} bytes", data.len());
    println!("blake3         {}", blake3::hash(&data).to_hex());
    if let Some(cv) = &info.codeview {
        println!("pdb            {}  (key {})", cv.pdb_path, cv.symbol_key());
    }
    println!(
        "image          base {:#x}  size {:#x}  entry {:#x}",
        info.image_base, info.size_of_image, info.entry_rva
    );
    println!("imports        {} functions", info.import_count());
    println!(
        "build          {}",
        info.codeview.as_ref().map_or_else(
            || "unidentified (no CodeView record)".to_string(),
            |cv| cv.symbol_key()
        )
    );

    println!();
    println!("frame-rate patch (victory_loader::frame_rate)");
    let mut matches = 0usize;
    for site in &SITES {
        // `site.at` is an image offset: what the loader writes at once the
        // image is mapped. On disk the same bytes are at the section's raw
        // offset, which is what this translates to.
        let label = match site.kind {
            Kind::Load => "frame time from the setting",
            Kind::SimRate => "simulation's shortest step",
        };
        let outcome = match u32::try_from(site.at)
            .ok()
            .and_then(|rva| info.rva_to_file_offset(rva))
        {
            None => Patched::Failed("outside the image"),
            Some(offset) => {
                let start = offset as usize;
                let end = start.saturating_add(site.bytes.len());
                match data.get(start..end) {
                    Some(bytes) if bytes == site.bytes => {
                        matches += 1;
                        Patched::Done
                    }
                    Some(_) => Patched::Differs,
                    None => Patched::Failed("past the end of the file"),
                }
            }
        };
        let verdict = match outcome {
            Patched::Done => "matches: the patch applies",
            Patched::Differs => "differs: the patch is refused and the title keeps its rate",
            Patched::Failed(_) => "not in this image",
        };
        println!(
            "  {:#010x}  {:<32} {:<24} {verdict}",
            site.at,
            label,
            format!("{outcome:?}")
        );
    }

    // The data addresses the patch's test checks are inside the image.
    let in_image = |at: usize| at < info.size_of_image as usize;
    let data_ok = in_image(victory_loader::frame_rate::FRAME_US)
        && in_image(victory_loader::frame_rate::LIMITER_ON)
        && victory_loader::frame_rate::TIMERS
            .iter()
            .all(|at| in_image(*at));
    println!(
        "  data addresses  {}",
        if data_ok {
            "inside the image"
        } else {
            "outside the image: this is another build"
        }
    );

    println!();
    println!("sites matching {matches} of {}", SITES.len());
    if matches == 0 {
        bail!("this build is not the one the frame-rate patch was made for");
    }
    if matches < SITES.len() {
        bail!(
            "the frame-rate patch applies to {matches} of {} sites; run with VICTORY_FRAME_INTERVAL_MS only if that is intended",
            SITES.len()
        );
    }
    println!(
        "the frame-rate patch applies to this build: VICTORY_FRAME_INTERVAL_MS=33.333 for 30 FPS"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_not_a_pe_is_an_error() {
        let error = run(Path::new("no-such-title.exe"));
        assert!(error.is_err());
    }
}
