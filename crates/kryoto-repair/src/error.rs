use thiserror::Error;
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Config(String),
    #[error("{0}")]
    Tool(String),
    #[error("{0}")]
    Io(String),
    #[error("Cancelled")]
    Stopped,
}
/// Why a file of a fix or an emulator could not be put in the game, and what to
/// do. Its own copy missing, or Windows calling it a threat, is an antivirus:
/// "winmm.dll: the system cannot find the file specified" said neither (KB-0610).
pub fn copy_failed(from: &std::path::Path, to: &std::path::Path, e: &std::io::Error) -> String {
    let name = from.file_name().unwrap_or_default().to_string_lossy();
    let game = to.parent().unwrap_or(to).display();
    // ERROR_VIRUS_INFECTED, ERROR_VIRUS_DELETED
    let blocked = cfg!(windows) && matches!(e.raw_os_error(), Some(225 | 226));
    if blocked || !from.exists() {
        return format!(
            "{name} was removed before it could be copied into the game, most likely by your antivirus, which often takes these files for a threat. Restore it in the antivirus's quarantine or allow {} and {game} there, then try again.",
            from.parent().unwrap_or(from).display()
        );
    }
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        let system = if cfg!(windows) { "Windows" } else { "Your system" };
        return format!("{system} did not let {name} be written to {game}. Close the game and anything using its folder, then try again ({e}).");
    }
    format!("Copying {name} to {game}: {e}")
}
pub fn check_cancel(cancel: &impl crate::Cancellation) -> Result<()> {
    if cancel.requested() {
        Err(Error::Stopped)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_fix_file_an_antivirus_took_is_said_so() {
        let dir = std::env::temp_dir().join(format!("kryoto-copy-failed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("winmm.dll"), dir.join("game").join("winmm.dll"));
        let e = std::fs::copy(&from, &to).unwrap_err();
        let said = super::copy_failed(&from, &to, &e);
        assert!(said.contains("winmm.dll") && said.contains("antivirus") && !said.contains("os error"), "{said}");
        // There, but the game's folder is not: another reason, said as it is.
        std::fs::write(&from, b"x").unwrap();
        let e = std::fs::copy(&from, &to).unwrap_err();
        assert!(!super::copy_failed(&from, &to, &e).contains("antivirus"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
