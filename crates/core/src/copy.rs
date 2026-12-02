use chrono::{DateTime, Local};
use filetime::FileTime;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn mtime_secs(m: &fs::Metadata) -> i64 {
    FileTime::from_system_time(m.modified().unwrap_or(std::time::UNIX_EPOCH)).unix_seconds()
}

/// True when `dest` is missing, differs in size, or differs in mtime by 2s or more.
pub fn needs_copy(src: &fs::Metadata, dest: &Path) -> io::Result<bool> {
    let dm = match fs::symlink_metadata(dest) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(e) => return Err(e),
    };
    if dm.len() != src.len() {
        return Ok(true);
    }
    Ok((mtime_secs(src) - mtime_secs(&dm)).abs() >= 2)
}

fn tmp_path(dest: &Path) -> io::Result<PathBuf> {
    let name = dest
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "destination has no file name"))?
        .to_string_lossy();
    let parent = dest.parent().unwrap_or_else(|| Path::new(""));
    Ok(parent.join(format!(".{name}.bmtmp")))
}

/// Copy `src` to `dest` via a temp file in the same directory, preserving mtime.
/// Returns bytes copied. The previous `dest` is untouched unless the whole copy succeeds.
#[allow(deprecated)] // filetime::set_file_mtime is the specified API
pub fn copy_file_atomic(src: &Path, dest: &Path) -> io::Result<u64> {
    let tmp = tmp_path(dest)?;
    let mut input = fs::File::open(src)?;
    let meta = input.metadata()?;
    let mtime = FileTime::from_system_time(meta.modified()?);
    // A stale temp entry (regular file or symlink) is ours: remove the entry itself.
    // Removing a symlink never touches its target, and create_new below never follows one.
    match fs::symlink_metadata(&tmp) {
        Ok(m) if m.file_type().is_file() || m.file_type().is_symlink() => fs::remove_file(&tmp)?,
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "temporary path is occupied by a directory",
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let replacing = fs::symlink_metadata(dest).is_ok();
    // From here on the temp file was created by this call.
    let result = (|| {
        let bytes = copy_contents(&mut input, &mut out)?;
        out.set_permissions(meta.permissions())?;
        if replacing {
            // Make the new data durable before it replaces the previous backup.
            out.sync_all()?;
        }
        drop(out);
        filetime::set_file_mtime(&tmp, mtime)?;
        fs::rename(&tmp, dest)?;
        Ok(bytes)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp); // our own temp file only
    }
    result
}

/// Copies data plus extended attributes (Finder tags, resource forks, ...) and ACLs.
/// BSD flags/owner (COPYFILE_STAT) are deliberately not copied: an immutable flag on the
/// temp file would block the mtime update and the atomic rename. If the destination
/// file system rejects the metadata, the data alone is copied.
#[cfg(target_os = "macos")]
fn copy_contents(input: &mut fs::File, out: &mut fs::File) -> io::Result<u64> {
    use std::io::Seek;
    use std::os::fd::AsRawFd;
    let (src_fd, dst_fd) = (input.as_raw_fd(), out.as_raw_fd());
    let fcopy = |flags: libc::copyfile_flags_t| {
        // SAFETY: both descriptors stay open for the whole call; a null state is allowed.
        let rc = unsafe { libc::fcopyfile(src_fd, dst_fd, std::ptr::null_mut(), flags) };
        if rc == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    };
    if fcopy(libc::COPYFILE_DATA | libc::COPYFILE_XATTR | libc::COPYFILE_ACL).is_err() {
        // Start over with data only (our own temp file, created by the caller).
        input.rewind()?;
        out.set_len(0)?;
        out.rewind()?;
        fcopy(libc::COPYFILE_DATA)?;
    }
    Ok(out.metadata()?.len())
}

#[cfg(not(target_os = "macos"))]
fn copy_contents(input: &mut fs::File, out: &mut fs::File) -> io::Result<u64> {
    io::copy(input, out)
}

/// Rename `dest` to `<name>.bm-conflict-<YYYYMMDD-HHMMSS>` (never overwrites an existing entry).
pub fn move_aside(dest: &Path, now: DateTime<Local>) -> io::Result<PathBuf> {
    let name = dest
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?
        .to_string_lossy()
        .into_owned();
    let parent = dest.parent().unwrap_or_else(|| Path::new(""));
    let base = format!("{name}.bm-conflict-{}", now.format("%Y%m%d-%H%M%S"));
    let mut target = parent.join(&base);
    let mut n = 1;
    while fs::symlink_metadata(&target).is_ok() {
        target = parent.join(format!("{base}-{n}"));
        n += 1;
    }
    fs::rename(dest, &target)?;
    Ok(target)
}

/// Make `dest` a symlink with the same target as `src_link`. True if (re)created.
pub fn sync_symlink(src_link: &Path, dest: &Path) -> io::Result<bool> {
    let target = fs::read_link(src_link)?;
    match fs::symlink_metadata(dest) {
        Ok(m) if m.file_type().is_symlink() => {
            if fs::read_link(dest)? == target {
                return Ok(false);
            }
            let tmp = tmp_path(dest)?;
            if fs::symlink_metadata(&tmp).is_ok() {
                fs::remove_file(&tmp)?; // our own stale temp link
            }
            std::os::unix::fs::symlink(&target, &tmp)?;
            if let Err(e) = fs::rename(&tmp, dest) {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
            Ok(true)
        }
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "destination exists and is not a symlink",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            std::os::unix::fs::symlink(&target, dest)?;
            Ok(true)
        }
        Err(e) => Err(e),
    }
}
