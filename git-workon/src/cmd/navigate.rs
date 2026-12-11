//! Stack navigation: `up`, `down`, `top`, and `bottom`.
//!
//! The library computes which branch the move ends on. Getting there goes through the same
//! resolver as `workon <branch>`, so a branch with its own worktree is navigated to, and any
//! other is checked out in place, with conflicting changes shelved and restored by
//! [`Checkout`]. Unlike `workon <branch>`, these commands never create a worktree.

use dialoguer::Select;
use miette::{IntoDiagnostic, Result};
use workon::{
    Destination, Resolution, StackError, StackMove, WorkonConfig, WorktreeDescriptor, WorktreeError,
};

use crate::cli::{Checkout, StackMotion};
use crate::cmd::Run;
use crate::output;

impl StackMotion {
    pub fn go(&self, motion: StackMove) -> Result<Option<WorktreeDescriptor>> {
        if self.no_stack {
            return Err(StackError::StackDisabled.into());
        }
        let repo = workon::get_repo(None)?;
        let current = workon::current_worktree(&repo)?;
        let branch = current.branch()?.ok_or(StackError::DetachedHead)?;
        let model = WorkonConfig::new(&repo)?.stack_model(None)?;

        let destinations = workon::stack_destinations(&repo, &branch, model, motion)?;
        let Some(destination) = self.choose(destinations)? else {
            return Ok(None);
        };

        if destination.branch == branch {
            output::info(&format!("Already at the {} of the stack", end_name(motion)));
            return Ok(Some(current));
        }

        let moved = match workon::resolve_action(&repo, &destination.branch, model) {
            Resolution::Navigate => {
                Some(workon::find_worktree_by_branch(&repo, &destination.branch)?)
            }
            resolution => {
                let here = current.name().ok_or(WorktreeError::InvalidName)?;
                let host = match resolution {
                    Resolution::Checkout { host } => host,
                    // The resolver found no worktree for this stack. We are in one.
                    _ => here.to_string(),
                };
                Checkout {
                    branch: destination.branch.clone(),
                    within_stack: host == here,
                    host_worktree: host,
                    no_stack: false,
                    no_interactive: self.no_interactive,
                }
                .run()?
            }
        };

        report(&destination, motion);
        Ok(moved)
    }

    /// Pick among the ends of a forked stack. `None` means the user canceled.
    fn choose(&self, mut destinations: Vec<Destination>) -> Result<Option<Destination>> {
        if destinations.len() == 1 {
            return Ok(destinations.pop());
        }
        let candidates: Vec<String> = destinations.iter().map(|d| d.branch.clone()).collect();
        if self.no_interactive {
            return Err(StackError::AmbiguousMove { candidates }.into());
        }
        let choice = Select::new()
            .with_prompt("The stack forks here. Move to")
            .items(&candidates)
            .default(0)
            .interact_opt()
            .into_diagnostic()?;
        Ok(choice.map(|index| destinations.swap_remove(index)))
    }
}

/// The end of the stack that `motion` heads toward.
fn end_name(motion: StackMove) -> &'static str {
    match motion {
        StackMove::Up(_) | StackMove::Top => "top",
        StackMove::Down(_) | StackMove::Bottom => "bottom",
    }
}

fn report(destination: &Destination, motion: StackMove) {
    if !destination.skipped.is_empty() {
        output::detail(&format!(
            "Skipped merged or deleted: {}",
            destination.skipped.join(", ")
        ));
    }
    let ran_out = matches!(motion, StackMove::Up(n) | StackMove::Down(n) if destination.steps < n);
    if ran_out {
        output::info(&format!(
            "Stopped at '{}', the {} of the stack",
            destination.branch,
            end_name(motion)
        ));
    } else {
        output::info(&format!("On '{}'", destination.branch));
    }
}
