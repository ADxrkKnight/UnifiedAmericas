//! `victory-vault`: back up a file before it is changed, journal the change,
//! and reverse it later.
//!
//! The rule this tool exists for: **a file outside this project is never
//! written until a verified copy of it is in the vault, outside the tree it
//! came from.**
//!
//! What it does not do: it does not scan or copy a whole installation. Only
//! the files named on the command line are read, hashed, copied and journalled.
//! A 208 GiB title tree is not duplicated; in the normal case not one byte of
//! it is touched.
//!
//! The flow for a change:
//!
//! ```text
//! victory-vault init "C:\Program Files (x86)\GTA6\GTA6.Xbox.v1.0.2.1-CYBERLEEK" --vault D:\vault
//! victory-vault save --vault D:\vault "some\file.dat"     # verified copy in D:\vault
//! ... change the file ...
//! victory-vault restore-original --vault D:\vault         # put it back, verify
//! ```
//!
//! `save` refuses to overwrite an earlier backup of the same path: the first
//! copy is the original, and the only way to replace it is to restore first.
//! Every backup is hashed after it is written and compared with the source
//! before the journal records it; a mismatch removes the copy and changes
//! nothing.
//!
//! `restore-original` is repeatable: it copies a backup back only when the
//! current file differs, verifies the restored bytes against the journal's
//! hash, restores the modification time, and then verifies every tracked file.
//! It refuses to delete a file it did not create.

use std::collections::BTreeMap;
use std::fs::{File, FileTimes};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Parser)]
#[command(
    name = "victory-vault",
    version,
    about = "Back up a file before changing it, and reverse every change"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Record the tree a vault protects, and where its backups live.
    Init {
        /// The tree whose files will be changed (read only until `save`).
        root: PathBuf,
        /// Where backups and the journal live; must be outside `root`.
        #[arg(long)]
        vault: PathBuf,
    },
    /// Back up files now, before changing them.
    Save {
        #[arg(long)]
        vault: PathBuf,
        /// Paths relative to the root, one or more.
        #[arg(required = true)]
        paths: Vec<String>,
    },
    /// Record files this work created (they are removed by a restore).
    Created {
        #[arg(long)]
        vault: PathBuf,
        #[arg(required = true)]
        paths: Vec<String>,
    },
    /// Back up files, then delete them (only after the backup verifies).
    Delete {
        #[arg(long)]
        vault: PathBuf,
        #[arg(required = true)]
        paths: Vec<String>,
    },
    /// Put every tracked file back, verify, and report.
    #[command(name = "restore-original", alias = "restore")]
    RestoreOriginal {
        #[arg(long)]
        vault: PathBuf,
        /// Show what would be done, change nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Compare every tracked file with the hash recorded before it changed.
    Verify {
        #[arg(long)]
        vault: PathBuf,
    },
    /// What the vault holds.
    Status {
        #[arg(long)]
        vault: PathBuf,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Init { root, vault } => init(&root, &vault),
        Command::Save { vault, paths } => save(&vault, &paths, Change::Save),
        Command::Created { vault, paths } => save(&vault, &paths, Change::Created),
        Command::Delete { vault, paths } => delete(&vault, &paths),
        Command::RestoreOriginal { vault, dry_run } => restore(&vault, dry_run),
        Command::Verify { vault } => verify(&vault),
        Command::Status { vault } => status(&vault),
    }
}

/// What kind of change a file is part of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Change {
    /// Existed before, and was changed in place.
    Save,
    /// Did not exist before: this work created it.
    Created,
    /// Existed before and was removed.
    Deleted,
}

/// One file the vault knows about.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    /// Relative to the root, with `/` separators.
    path: String,
    change: Change,
    /// SHA-256 of the original bytes (the current bytes, for `created`).
    sha256: String,
    size: u64,
    mtime_secs: i64,
    mtime_nanos: u32,
    /// File name under `<vault>/files`, absent for `created`.
    backup: Option<String>,
    saved_unix: u64,
}

/// The journal: one root, and every file tracked under it.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Journal {
    root: String,
    entries: Vec<Entry>,
}

impl Journal {
    fn load(vault: &Path) -> Result<Self> {
        let path = vault.join("journal.json");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {} (run `init` first)", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    /// Writes through a temporary file, so a crash cannot leave half a journal.
    fn store(&self, vault: &Path) -> Result<()> {
        let path = vault.join("journal.json");
        let temp = vault.join("journal.json.tmp");
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(&temp, text)?;
        std::fs::rename(&temp, &path)?;
        Ok(())
    }

    fn find(&self, path: &str) -> Option<&Entry> {
        self.entries.iter().rev().find(|e| e.path == path)
    }
}

/// Starts a vault: records the root, refuses a vault inside it.
fn init(root: &Path, vault: &Path) -> Result<()> {
    let root =
        std::fs::canonicalize(root).with_context(|| format!("resolving {}", root.display()))?;
    std::fs::create_dir_all(vault).with_context(|| format!("creating {}", vault.display()))?;
    let vault =
        std::fs::canonicalize(vault).with_context(|| format!("resolving {}", vault.display()))?;
    if vault.starts_with(&root) {
        bail!(
            "the vault {} is inside the tree it protects {}; backups must live outside it",
            vault.display(),
            root.display()
        );
    }
    if root.starts_with(&vault) {
        bail!(
            "the tree {} is inside the vault {}; choose a separate vault directory",
            root.display(),
            vault.display()
        );
    }
    std::fs::create_dir_all(vault.join("files"))?;
    let journal = Journal {
        root: root.to_string_lossy().into_owned(),
        entries: Vec::new(),
    };
    journal.store(&vault)?;
    println!("root   {}", root.display());
    println!("vault  {}", vault.display());
    println!("journal {}", vault.join("journal.json").display());
    Ok(())
}

/// A path given on the command line, resolved under the root and refused if it
/// escapes it.
fn resolve(root: &Path, relative: &str) -> Result<(String, PathBuf)> {
    let given = Path::new(relative);
    if given.is_absolute() {
        bail!("{relative}: give a path relative to the root");
    }
    let mut normal = String::new();
    for part in given.components() {
        match part {
            Component::Normal(name) => {
                if !normal.is_empty() {
                    normal.push('/');
                }
                normal.push_str(&name.to_string_lossy());
            }
            Component::CurDir => {}
            _ => bail!("{relative}: `..` and prefixes are not allowed"),
        }
    }
    if normal.is_empty() {
        bail!("{relative}: empty path");
    }
    Ok((normal.clone(), root.join(&normal)))
}

fn hash_file(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn metadata(path: &Path) -> Result<(u64, i64, u32)> {
    let meta = std::fs::metadata(path)?;
    let modified = meta.modified().unwrap_or(UNIX_EPOCH);
    let since = modified.duration_since(UNIX_EPOCH).unwrap_or_default();
    Ok((meta.len(), since.as_secs() as i64, since.subsec_nanos()))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn backup_name(sha: &str, path: &str) -> String {
    let base = Path::new(path)
        .file_name()
        .map_or_else(|| "file".to_string(), |n| n.to_string_lossy().into_owned());
    // A hash prefix keeps two files of the same name apart, and the name keeps
    // a human able to see what a backup is.
    format!("{}-{base}", &sha[..sha.len().min(16)])
}

/// Copies `source` to `dest` and returns the copy's hash. The caller compares
/// it with the source's before recording anything.
fn copy_and_hash(source: &Path, dest: &Path) -> Result<String> {
    let temp = dest.with_extension("part");
    std::fs::copy(source, &temp)
        .with_context(|| format!("copying {} to {}", source.display(), temp.display()))?;
    let hash = hash_file(&temp)?;
    if let Ok(meta) = std::fs::metadata(source)
        && let Ok(modified) = meta.modified()
        && let Ok(file) = File::options().write(true).open(&temp)
    {
        let _ = file.set_times(FileTimes::new().set_modified(modified));
    }
    std::fs::rename(&temp, dest)?;
    Ok(hash)
}

/// Backs up (or records) every path, then writes the journal once.
fn save(vault: &Path, paths: &[String], change: Change) -> Result<()> {
    let mut journal = Journal::load(vault)?;
    let root = PathBuf::from(&journal.root);
    for given in paths {
        let (relative, path) = resolve(&root, given)?;
        match change {
            Change::Save => backup(&mut journal, vault, &relative, &path)?,
            Change::Created => record_created(&mut journal, &relative, &path)?,
            Change::Deleted => bail!("use `delete` for removal"),
        }
    }
    journal.store(vault)?;
    Ok(())
}

fn backup(journal: &mut Journal, vault: &Path, relative: &str, path: &Path) -> Result<()> {
    if !path.is_file() {
        bail!("{}: not a file", path.display());
    }
    let sha = hash_file(path)?;
    if let Some(existing) = journal.find(relative) {
        if existing.change == Change::Created {
            bail!("{relative} was recorded as created by this work; it has no original to back up");
        }
        if existing.sha256 == sha {
            println!(
                "already saved  {relative}  ({} bytes, unchanged)",
                existing.size
            );
            return Ok(());
        }
        bail!(
            "{relative} is already backed up with a different hash; restoring first is the only \
             way to replace that backup with the current bytes"
        );
    }
    let (size, mtime_secs, mtime_nanos) = metadata(path)?;
    let name = backup_name(&sha, relative);
    let dest = vault.join("files").join(&name);
    let copied = copy_and_hash(path, &dest)?;
    if copied != sha {
        let _ = std::fs::remove_file(&dest);
        bail!(
            "{relative}: the backup hashed {} but the source hashed {sha}; nothing was recorded",
            copied
        );
    }
    journal.entries.push(Entry {
        path: relative.to_owned(),
        change: Change::Save,
        sha256: sha.clone(),
        size,
        mtime_secs,
        mtime_nanos,
        backup: Some(name),
        saved_unix: now(),
    });
    println!(
        "saved          {relative}  {size} bytes  sha256 {}",
        &sha[..16]
    );
    Ok(())
}

fn record_created(journal: &mut Journal, relative: &str, path: &Path) -> Result<()> {
    if !path.is_file() {
        bail!("{}: not a file", path.display());
    }
    if let Some(existing) = journal.find(relative)
        && existing.change != Change::Created
    {
        bail!(
            "{relative} existed before this work and is already backed up; it cannot be recorded \
             as created"
        );
    }
    let sha = hash_file(path)?;
    let (size, mtime_secs, mtime_nanos) = metadata(path)?;
    journal.entries.retain(|e| e.path != relative);
    journal.entries.push(Entry {
        path: relative.to_owned(),
        change: Change::Created,
        sha256: sha.clone(),
        size,
        mtime_secs,
        mtime_nanos,
        backup: None,
        saved_unix: now(),
    });
    println!(
        "created        {relative}  {size} bytes  sha256 {}",
        &sha[..16]
    );
    Ok(())
}

fn delete(vault: &Path, paths: &[String]) -> Result<()> {
    let mut journal = Journal::load(vault)?;
    let root = PathBuf::from(&journal.root);
    for given in paths {
        let (relative, path) = resolve(&root, given)?;
        backup(&mut journal, vault, &relative, &path)?;
        let entry = journal
            .entries
            .iter_mut()
            .rev()
            .find(|e| e.path == relative)
            .expect("just recorded");
        // The backup is on disk and verified; only now is the original removed.
        std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        entry.change = Change::Deleted;
        println!("deleted        {relative}  (backup verified)");
    }
    journal.store(vault)?;
    Ok(())
}

/// Puts every tracked file back: removes what this work created, restores the
/// rest from verified backups, then verifies all of them.
fn restore(vault: &Path, dry_run: bool) -> Result<()> {
    let journal = Journal::load(vault)?;
    let root = PathBuf::from(&journal.root);
    let mut restored = 0;
    let mut removed = 0;
    let mut skipped = 0;
    for entry in journal.entries.iter().rev() {
        let (_, path) = resolve(&root, &entry.path)?;
        match entry.change {
            Change::Created => {
                if path.exists() {
                    if dry_run {
                        println!("would remove   {}", entry.path);
                    } else {
                        std::fs::remove_file(&path)
                            .with_context(|| format!("removing {}", path.display()))?;
                        removed += 1;
                        println!("removed        {}", entry.path);
                    }
                }
            }
            Change::Save | Change::Deleted => {
                let current = path.is_file().then(|| hash_file(&path)).transpose()?;
                if current.as_deref() == Some(entry.sha256.as_str()) {
                    skipped += 1;
                    continue;
                }
                let Some(name) = entry.backup.as_ref() else {
                    bail!("{}: no backup is recorded; refusing to guess", entry.path);
                };
                let source = vault.join("files").join(name);
                if !source.is_file() {
                    bail!(
                        "{}: backup {} is missing; the file is left as it is",
                        entry.path,
                        source.display()
                    );
                }
                let backup_hash = hash_file(&source)?;
                if backup_hash != entry.sha256 {
                    bail!(
                        "{}: backup {} hashes {} but the journal records {}; refusing to restore it",
                        entry.path,
                        source.display(),
                        &backup_hash[..16],
                        &entry.sha256[..16]
                    );
                }
                if dry_run {
                    println!("would restore  {}", entry.path);
                    continue;
                }
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let temp = path.with_extension("victory-restore");
                std::fs::copy(&source, &temp)
                    .with_context(|| format!("restoring {}", entry.path))?;
                let written = hash_file(&temp)?;
                if written != entry.sha256 {
                    let _ = std::fs::remove_file(&temp);
                    bail!(
                        "{}: restored bytes hash {} but the journal records {}; left untouched",
                        entry.path,
                        &written[..16],
                        &entry.sha256[..16]
                    );
                }
                std::fs::rename(&temp, &path)?;
                set_mtime(&path, entry.mtime_secs, entry.mtime_nanos);
                restored += 1;
                println!("restored       {}", entry.path);
            }
        }
    }
    if dry_run {
        println!("\ndry run: nothing was changed");
        return Ok(());
    }
    println!("\nrestored {restored}, removed {removed}, already original {skipped}");
    verify(vault)
}

fn set_mtime(path: &Path, secs: i64, nanos: u32) {
    let Some(time) = UNIX_EPOCH.checked_add(std::time::Duration::new(secs.max(0) as u64, nanos))
    else {
        return;
    };
    if let Ok(file) = File::options().write(true).open(path) {
        let _ = file.set_times(FileTimes::new().set_modified(time));
    }
}

/// Compares every tracked file with the hash recorded before it changed.
fn verify(vault: &Path) -> Result<()> {
    let journal = Journal::load(vault)?;
    let root = PathBuf::from(&journal.root);
    let mut mismatches = Vec::new();
    let mut checked = 0;
    for entry in &journal.entries {
        let (_, path) = resolve(&root, &entry.path)?;
        match entry.change {
            Change::Created => {
                if path.exists() {
                    mismatches.push(format!(
                        "{}: created by this work but still present",
                        entry.path
                    ));
                }
            }
            Change::Save | Change::Deleted => {
                checked += 1;
                match hash_file(&path) {
                    Ok(sha) if sha == entry.sha256 => {}
                    Ok(sha) => mismatches.push(format!(
                        "{}: hash {} (original {})",
                        entry.path,
                        &sha[..16],
                        &entry.sha256[..16]
                    )),
                    Err(_) => mismatches.push(format!("{}: missing", entry.path)),
                }
            }
        }
    }
    if mismatches.is_empty() {
        println!(
            "verified       {checked} original file(s) match their recorded hashes{}",
            if journal.entries.len() > checked {
                format!(
                    ", {} created file(s) absent",
                    journal.entries.len() - checked
                )
            } else {
                String::new()
            }
        );
        return Ok(());
    }
    for line in &mismatches {
        println!("MISMATCH       {line}");
    }
    bail!("{} file(s) differ from the originals", mismatches.len())
}

fn status(vault: &Path) -> Result<()> {
    let journal = Journal::load(vault)?;
    println!("root   {}", journal.root);
    println!("vault  {}", vault.display());
    let mut by_change: BTreeMap<&str, usize> = BTreeMap::new();
    let mut bytes = 0u64;
    for entry in &journal.entries {
        let key = match entry.change {
            Change::Save => "saved",
            Change::Created => "created",
            Change::Deleted => "deleted",
        };
        *by_change.entry(key).or_default() += 1;
        bytes += entry.size;
    }
    println!("entries {}", journal.entries.len());
    for (kind, count) in by_change {
        println!("  {kind:<8} {count}");
    }
    println!("bytes   {bytes}");
    for entry in &journal.entries {
        let (_, path) = resolve(&PathBuf::from(&journal.root), &entry.path)?;
        let state = match hash_file(&path) {
            Ok(sha) if sha == entry.sha256 => "original",
            Ok(_) => "changed",
            Err(_) => "absent",
        };
        println!(
            "  {:<8} {:<9} {}",
            match entry.change {
                Change::Save => "saved",
                Change::Created => "created",
                Change::Deleted => "deleted",
            },
            state,
            entry.path
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A root with two files and a vault beside it.
    fn fixture() -> (tempfile::TempDir, tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("sub")).unwrap();
        std::fs::write(root.path().join("a.bin"), b"original a").unwrap();
        std::fs::write(root.path().join("sub/b.bin"), b"original b").unwrap();
        init(root.path(), vault.path()).unwrap();
        let path = vault.path().to_path_buf();
        (root, vault, path)
    }

    #[test]
    fn a_changed_file_is_restored_byte_for_byte_with_its_time() {
        let (root, _vault, vault) = fixture();
        let file = root.path().join("a.bin");
        let before = std::fs::metadata(&file).unwrap().modified().unwrap();
        save(&vault, &["a.bin".into()], Change::Save).unwrap();
        std::fs::write(&file, b"modified").unwrap();
        restore(&vault, false).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"original a");
        let after = std::fs::metadata(&file).unwrap().modified().unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn a_deleted_file_comes_back_and_a_created_file_goes() {
        let (root, _vault, vault) = fixture();
        delete(&vault, &["sub/b.bin".into()]).unwrap();
        assert!(!root.path().join("sub/b.bin").exists());
        std::fs::write(root.path().join("new.bin"), b"mine").unwrap();
        save(&vault, &["new.bin".into()], Change::Created).unwrap();
        restore(&vault, false).unwrap();
        assert_eq!(
            std::fs::read(root.path().join("sub/b.bin")).unwrap(),
            b"original b"
        );
        assert!(!root.path().join("new.bin").exists());
    }

    #[test]
    fn a_second_restore_changes_nothing_and_still_verifies() {
        let (root, _vault, vault) = fixture();
        save(&vault, &["a.bin".into()], Change::Save).unwrap();
        std::fs::write(root.path().join("a.bin"), b"modified").unwrap();
        restore(&vault, false).unwrap();
        restore(&vault, false).unwrap();
        assert_eq!(
            std::fs::read(root.path().join("a.bin")).unwrap(),
            b"original a"
        );
    }

    #[test]
    fn a_corrupt_backup_is_refused_and_the_file_is_left_alone() {
        let (root, _vault, vault) = fixture();
        save(&vault, &["a.bin".into()], Change::Save).unwrap();
        let name = {
            let journal = Journal::load(&vault).unwrap();
            journal.entries[0].backup.clone().unwrap()
        };
        std::fs::write(vault.join("files").join(name), b"corrupted").unwrap();
        std::fs::write(root.path().join("a.bin"), b"modified").unwrap();
        assert!(restore(&vault, false).is_err());
        assert_eq!(
            std::fs::read(root.path().join("a.bin")).unwrap(),
            b"modified"
        );
    }

    #[test]
    fn a_vault_inside_the_tree_it_protects_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let inside = root.path().join("vault");
        assert!(init(root.path(), &inside).is_err());
    }

    #[test]
    fn the_first_backup_is_the_original_and_cannot_be_replaced_by_a_later_one() {
        let (root, _vault, vault) = fixture();
        save(&vault, &["a.bin".into()], Change::Save).unwrap();
        std::fs::write(root.path().join("a.bin"), b"modified").unwrap();
        assert!(save(&vault, &["a.bin".into()], Change::Save).is_err());
    }
}
