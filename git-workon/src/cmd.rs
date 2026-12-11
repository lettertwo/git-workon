mod checkout;
mod clone;
mod complete;
mod copy;
mod doctor;
pub mod filter;
mod find;
mod generate_man;
mod init;
mod list;
mod r#move; // r#move because "move" is a reserved keyword
mod navigate;
mod new;
mod prune;
mod shell_init;

use miette::Result;
use workon::{StackMove, WorktreeDescriptor};

use crate::cli::Cmd;

pub trait Run {
    fn run(&self) -> Result<Option<WorktreeDescriptor>>;
}

impl Run for Cmd {
    fn run(&self) -> Result<Option<WorktreeDescriptor>> {
        match self {
            Cmd::Checkout(cmd) => cmd.run(),
            Cmd::Clone(cmd) => cmd.run(),
            Cmd::Complete(cmd) => cmd.run(),
            Cmd::Copy(cmd) => cmd.run(),
            Cmd::Doctor(cmd) => cmd.run(),
            Cmd::Find(cmd) => cmd.run(),
            Cmd::Init(cmd) => cmd.run(),
            Cmd::List(cmd) => cmd.run(),
            Cmd::Move(cmd) => cmd.run(),
            Cmd::New(cmd) => cmd.run(),
            Cmd::Prune(cmd) => cmd.run(),
            Cmd::ShellInit(cmd) => cmd.run(),
            Cmd::GenerateMan(cmd) => cmd.run(),
            Cmd::Up(cmd) => cmd.motion.go(StackMove::Up(cmd.count.into())),
            Cmd::Down(cmd) => cmd.motion.go(StackMove::Down(cmd.count.into())),
            Cmd::Top(cmd) => cmd.go(StackMove::Top),
            Cmd::Bottom(cmd) => cmd.go(StackMove::Bottom),
        }
    }
}
