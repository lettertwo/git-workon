//! Relative motion within a stack: which branch is n up, n down, or at either end.
//!
//! [`stack_destinations`] only computes branch names from stack metadata. Moving there is the
//! caller's job, through the same resolution as `workon <branch>` (see ADR-024).
//!
//! Merged branches and branches with no local ref are stepped over without being counted.
//! Graphite's metadata has no merged flag, so under Graphite a merged branch counts as a step
//! until its local ref is deleted.

use std::collections::{HashMap, HashSet};

use git2::{BranchType, Repository};

use crate::error::{Result, StackError};
use crate::stack::{current_stack, enumerate_stacks, Stack, StackModel};

/// A relative move within a stack. "Up" is away from the trunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackMove {
    Up(usize),
    Down(usize),
    Top,
    Bottom,
}

/// A branch a [`StackMove`] can end on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    pub branch: String,
    /// Live branches moved, which is less than requested when the stack ends first. Zero means
    /// the move starts and ends on the same branch.
    pub steps: usize,
    /// Merged or deleted branches stepped over, in the order they were passed.
    pub skipped: Vec<String>,
}

/// Return the branches that `motion` can reach from `branch`, sorted by name.
///
/// There is always at least one. More than one means the stack forks on the way up: each entry
/// is the end of one path, either the requested distance away or at that path's tip.
///
/// The trunk is neither a destination nor a starting point. Starting there returns
/// [`StackError::OnTrunk`]; an untracked `branch` returns [`StackError::NotInStack`], and a
/// `model` with no stack metadata returns [`StackError::NoStackTool`].
pub fn stack_destinations(
    repo: &Repository,
    branch: &str,
    model: StackModel,
    motion: StackMove,
) -> Result<Vec<Destination>> {
    if matches!(model, StackModel::None | StackModel::Git) {
        return Err(StackError::NoStackTool.into());
    }
    let Some(stack) = current_stack(repo, branch, model)? else {
        let on_trunk = enumerate_stacks(repo, model)?
            .iter()
            .any(|stack| stack.trunk == branch);
        let branch = branch.to_string();
        return Err(if on_trunk {
            StackError::OnTrunk { branch }
        } else {
            StackError::NotInStack { branch }
        }
        .into());
    };

    let walk = Walk::new(&stack, |b| {
        !stack.merged.contains(b) && repo.find_branch(b, BranchType::Local).is_ok()
    });
    Ok(walk.destinations(branch, motion))
}

/// A stack's live branches and its edges in both directions.
struct Walk<'a> {
    stack: &'a Stack,
    live: HashSet<&'a str>,
    children: HashMap<&'a str, Vec<&'a str>>,
}

impl<'a> Walk<'a> {
    fn new(stack: &'a Stack, is_live: impl Fn(&str) -> bool) -> Self {
        let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
        for (child, parent) in &stack.parents {
            children.entry(parent).or_default().push(child);
        }
        Self {
            stack,
            live: stack
                .diffs
                .iter()
                .map(String::as_str)
                .filter(|b| is_live(b))
                .collect(),
            children,
        }
    }

    fn destinations(&self, from: &str, motion: StackMove) -> Vec<Destination> {
        match motion {
            StackMove::Up(n) => self.up(from, n),
            StackMove::Down(n) => vec![self.down(from, n)],
            StackMove::Top => {
                let tips = self.up(from, usize::MAX);
                // On a merged or deleted tip, the top live branch is below.
                if self.is_stuck(from, &tips) {
                    return vec![self.down(from, 1)];
                }
                tips
            }
            StackMove::Bottom => {
                let bottom = vec![self.down(from, usize::MAX)];
                // On a merged bottom branch, the bottom live branch is above.
                if self.is_stuck(from, &bottom) {
                    return self.up(from, 1);
                }
                bottom
            }
        }
    }

    fn is_stuck(&self, from: &str, destinations: &[Destination]) -> bool {
        !self.live.contains(from) && destinations.iter().all(|d| d.steps == 0)
    }

    fn down(&self, from: &str, n: usize) -> Destination {
        let mut reached = Destination::start(from);
        let mut passed = Vec::new();
        // Bounds the walk if the metadata's parent graph is cyclic.
        let mut visited = HashSet::from([from]);
        let mut node = from;
        while reached.steps < n {
            match self.stack.parents.get(node) {
                Some(parent) if *parent != self.stack.trunk && visited.insert(parent) => {
                    node = parent
                }
                _ => break,
            }
            if self.live.contains(node) {
                reached = reached.step_to(node, &mut passed);
            } else {
                passed.push(node.to_string());
            }
        }
        reached
    }

    fn up(&self, from: &str, n: usize) -> Vec<Destination> {
        let mut ends = Vec::new();
        let mut visited = HashSet::from([from.to_string()]);
        let mut pending = vec![Destination::start(from)];
        while let Some(at) = pending.pop() {
            let next = if at.steps < n {
                self.live_children(&at, &mut visited)
            } else {
                Vec::new()
            };
            if next.is_empty() {
                ends.push(at);
            } else {
                pending.extend(next);
            }
        }
        ends.sort_by(|a, b| a.branch.cmp(&b.branch));
        ends
    }

    /// The nearest live branches above `at`, looking through dead ones.
    fn live_children(&self, at: &Destination, visited: &mut HashSet<String>) -> Vec<Destination> {
        let mut found = Vec::new();
        let mut pending = vec![(at.branch.as_str(), Vec::new())];
        while let Some((node, passed)) = pending.pop() {
            for child in self.children.get(node).into_iter().flatten().copied() {
                if !visited.insert(child.to_string()) {
                    continue;
                }
                let mut passed = passed.clone();
                if self.live.contains(child) {
                    found.push(at.clone().step_to(child, &mut passed));
                } else {
                    passed.push(child.to_string());
                    pending.push((child, passed));
                }
            }
        }
        found
    }
}

impl Destination {
    fn start(branch: &str) -> Self {
        Self {
            branch: branch.to_string(),
            steps: 0,
            skipped: Vec::new(),
        }
    }

    /// Advance one live branch, recording the dead ones `passed` to get there.
    fn step_to(mut self, branch: &str, passed: &mut Vec<String>) -> Self {
        self.branch = branch.to_string();
        self.steps += 1;
        self.skipped.append(passed);
        self
    }
}
