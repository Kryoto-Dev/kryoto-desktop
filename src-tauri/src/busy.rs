//! Which games have a change to their folder under way, so a second change
//! is refused instead of running at the same time.
//!
//! The repair lock (`kryoto_repair::journal::lock`) keeps two repairs apart,
//! but Move, Rename folder, Uninstall, community updates, Go back to the
//! previous build and add-ons never took it, so a Repair could run while a
//! Move copied the folder. Move, Rename folder and Uninstall cannot hold that
//! lock for their length either: its file is inside the folder they move,
//! rename or recycle, and Windows will not rename a folder with a file in it
//! open. So every command that writes into a game's folder enters this set
//! first, for its whole length, and says what it is doing; a second one is
//! refused with that. Kept by game id, so it does not matter which of a
//! game's folders each command works on. One Kryoto only: a second copy of
//! the app is kept out by the repair lock, where it is held.

use std::sync::Mutex;

/// Each game with a change under way, and what that change is.
static BUSY: Mutex<Vec<(String, &'static str)>> = Mutex::new(Vec::new());

/// A game held in the set. It leaves the set when this is dropped, so an
/// error on the way out cannot leave the game held for good. Not re-entrant:
/// a command that calls another one passes its own guard on instead.
pub struct Busy {
    id: String,
}

/// Hold `id` for a change, said as what the game is doing ("being moved").
/// Refused while something else holds it.
pub fn enter(id: &str, doing: &'static str) -> Result<Busy, String> {
    let mut busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, other)) = busy.iter().find(|(held, _)| held == id) {
        return Err(format!("This game is {other}. Wait for that to finish, then try again."));
    }
    busy.push((id.to_string(), doing));
    Ok(Busy { id: id.to_string() })
}

/// What is being done to a game now ("being moved"), if anything. Play asks
/// once it has marked the game as starting: a change enters the set first and
/// then looks whether the game runs, so one of the two always sees the other.
pub fn doing(id: &str) -> Option<&'static str> {
    BUSY.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(held, _)| held == id).map(|(_, doing)| *doing)
}

impl Busy {
    /// The game this guard holds, for a callee that is handed it.
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.lock().unwrap_or_else(|e| e.into_inner()).retain(|(held, _)| held != &self.id);
    }
}

/// None of these folders has a repair, an online fix or Get the files back
/// under way, by the repair lock. For Move, Rename folder and Uninstall,
/// which cannot hold that lock themselves; a second Kryoto may hold it.
pub fn idle(folders: &[&std::path::Path]) -> Result<(), String> {
    folders.iter().filter(|f| f.is_dir()).try_for_each(|f| kryoto_repair::journal::check_idle(f))
}

/// The repair lock on a game folder, for a change that does not rename or
/// recycle it (an add-on, taking Kryoto Online out): a Repair from a second
/// Kryoto waits, and so does Play. None when the folder is gone, so taking
/// the lock never makes a deleted game's folder again.
pub fn lock(root: &std::path::Path) -> Result<Option<kryoto_repair::journal::Lock>, String> {
    root.is_dir().then(|| kryoto_repair::journal::lock(root)).transpose()
}

/// `f` with the game held, on a thread of its own, once nothing else has it: for
/// what a start puts back. Something else at work on the game is waited for, not
/// skipped, or the game would stay half changed until the next start. `root` is
/// locked too, so Play and a second Kryoto wait. `f` looks again at what there
/// is to do: whatever had the game may have done it.
pub fn when_free(id: String, root: std::path::PathBuf, doing: &'static str, f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let mut held = None;
        loop {
            held = held.or_else(|| enter(&id, doing).ok());
            if held.is_some() && idle(&[&root]).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        // A folder that cannot be locked (read-only) is still put back, or says why not.
        let _lock = lock(&root).ok().flatten();
        f();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_start_puts_back_waits_for_its_turn_and_holds_the_game() {
        let dir = std::env::temp_dir().join(format!("kryoto-busy-turn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let moving = enter("busy-test-turn", "being moved").unwrap();
        let (say, said) = std::sync::mpsc::channel();
        let (go_on, wait) = std::sync::mpsc::channel::<()>();
        when_free("busy-test-turn".into(), dir.clone(), "being put back as it was", move || {
            say.send(()).unwrap();
            wait.recv().unwrap();
        });
        assert!(said.recv_timeout(std::time::Duration::from_millis(700)).is_err(), "not beside the move");
        drop(moving);
        said.recv_timeout(std::time::Duration::from_secs(10)).expect("its turn came");
        assert!(enter("busy-test-turn", "being updated").err().unwrap().contains("being put back as it was"));
        assert!(idle(&[&dir]).is_err(), "Play waits");
        go_on.send(()).unwrap();
        for _ in 0..100 {
            if enter("busy-test-turn", "being updated").is_ok() {
                let _ = std::fs::remove_dir_all(&dir);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the game was never let go");
    }

    #[test]
    fn a_second_change_is_refused_with_what_the_first_is_doing() {
        let moving = enter("busy-test-a", "being moved").unwrap();
        assert_eq!(moving.id(), "busy-test-a");
        assert_eq!((doing("busy-test-a"), doing("busy-test-b")), (Some("being moved"), None));
        assert_eq!(
            enter("busy-test-a", "being uninstalled").err().unwrap(),
            "This game is being moved. Wait for that to finish, then try again."
        );
        // Another game is not held up.
        let other = enter("busy-test-b", "being repaired").unwrap();
        drop(moving);
        let again = enter("busy-test-a", "being uninstalled").unwrap();
        drop((again, other));
    }

    #[test]
    fn a_change_that_fails_leaves_the_game_free() {
        fn fails() -> Result<(), String> {
            let _busy = enter("busy-test-c", "getting an add-on")?;
            Err("Applying the add-on failed.".into())
        }
        assert!(fails().is_err());
        assert!(enter("busy-test-c", "getting an add-on").is_ok());
    }

    #[test]
    fn a_folder_another_change_has_locked_is_not_idle() {
        let dir = std::env::temp_dir().join(format!("kryoto-busy-idle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("gone");
        assert!(idle(&[&dir, &missing]).is_ok());
        let lock = kryoto_repair::journal::lock(&dir).unwrap();
        assert!(idle(&[&dir]).unwrap_err().contains("changing this game's files"));
        drop(lock);
        assert!(idle(&[&dir]).is_ok());
        // An add-on undone on a game whose folder was deleted makes none.
        assert!(super::lock(&missing).unwrap().is_none());
        assert!(!missing.exists());
        let held = super::lock(&dir).unwrap();
        assert!(held.is_some() && idle(&[&dir]).is_err());
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
