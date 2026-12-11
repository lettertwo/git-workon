//! Where the shell should end up after a command returns a worktree.
//!
//! The shell wrapper `cd`s to whatever path `git workon` prints. Moving to another worktree
//! lands at its root, but a checkout inside the worktree the user is already in should leave
//! them in the subdirectory they ran it from, as `git checkout` does.

use std::path::{Path, PathBuf};

use workon::WorktreeDescriptor;

/// The user's location before a command ran.
///
/// Captured up front because a checkout can delete the current directory, after which
/// `current_dir()` fails.
pub struct Origin {
    dir: PathBuf,
    worktree: PathBuf,
    branch: Option<String>,
}

impl Origin {
    /// Record the current directory and the worktree containing it, or `None` outside a worktree.
    pub fn capture() -> Option<Self> {
        let repo = workon::get_repo(None).ok()?;
        let worktree = workon::current_worktree(&repo).ok()?;
        Some(Self {
            dir: std::env::current_dir().ok()?,
            worktree: worktree.path().to_path_buf(),
            branch: worktree.branch().ok().flatten(),
        })
    }

    /// Whether the command moved HEAD in the worktree the user was already in.
    ///
    /// Naming the branch that is already checked out (`workon main` from `main/src`) is not a
    /// checkout, and still goes to the worktree root.
    fn checked_out_in_place(&self, worktree: &WorktreeDescriptor) -> bool {
        worktree.path() == self.worktree && worktree.branch().ok().flatten() != self.branch
    }
}

/// The path to print for `worktree`: the original directory after an in-place checkout, if the
/// new branch still has it, and the worktree root otherwise.
pub fn path<'a>(origin: Option<&'a Origin>, worktree: &'a WorktreeDescriptor) -> &'a Path {
    match origin {
        Some(origin) if origin.checked_out_in_place(worktree) && origin.dir.is_dir() => &origin.dir,
        _ => worktree.path(),
    }
}
