use git_workon_fixture::prelude::*;
use std::error::Error;
use workon::{
    stack_destinations, Destination, StackError, StackModel, StackMove, StackProvider, WorkonError,
};

fn dest(branch: &str, steps: usize, skipped: &[&str]) -> Destination {
    Destination {
        branch: branch.to_string(),
        steps,
        skipped: skipped.iter().map(|s| s.to_string()).collect(),
    }
}

/// main → a → b → c → d
fn linear() -> Result<Fixture, Box<dyn Error>> {
    FixtureBuilder::new()
        .default_branch("main")
        .gh_stack(None, 1, "main", &["a", "b", "c", "d"])
        .build()
}

#[test]
fn moves_by_count_and_stops_at_the_ends() -> Result<(), Box<dyn Error>> {
    let fixture = linear()?;
    let repo = fixture.repo()?;
    for (from, motion, expected) in [
        ("b", StackMove::Up(1), dest("c", 1, &[])),
        ("a", StackMove::Up(3), dest("d", 3, &[])),
        ("b", StackMove::Up(9), dest("d", 2, &[])),
        ("d", StackMove::Up(1), dest("d", 0, &[])),
        ("c", StackMove::Down(1), dest("b", 1, &[])),
        ("c", StackMove::Down(9), dest("a", 2, &[])),
        ("a", StackMove::Down(1), dest("a", 0, &[])),
        ("b", StackMove::Top, dest("d", 2, &[])),
        ("c", StackMove::Bottom, dest("a", 2, &[])),
    ] {
        assert_eq!(
            stack_destinations(repo, from, StackModel::GhStack, motion)?,
            vec![expected],
            "{motion:?} from {from}"
        );
    }
    Ok(())
}

#[test]
fn merged_branches_are_skipped_without_counting() -> Result<(), Box<dyn Error>> {
    let fixture = FixtureBuilder::new()
        .default_branch("main")
        .gh_stack(None, 1, "main", &["a", "b", "c", "d"])
        .gh_stack_merged_branch(None, 1, "a")
        .gh_stack_merged_branch(None, 1, "c")
        .build()?;
    let repo = fixture.repo()?;
    for (from, motion, expected) in [
        ("b", StackMove::Up(1), dest("d", 1, &["c"])),
        ("d", StackMove::Down(1), dest("b", 1, &["c"])),
        // `a` is merged, so `b` is the bottom and nothing was stepped over to learn that.
        ("b", StackMove::Down(1), dest("b", 0, &[])),
        // From a merged bottom branch, the bottom live branch is above.
        ("a", StackMove::Bottom, dest("b", 1, &[])),
    ] {
        assert_eq!(
            stack_destinations(repo, from, StackModel::GhStack, motion)?,
            vec![expected],
            "{motion:?} from {from}"
        );
    }
    Ok(())
}

#[test]
fn top_from_a_merged_tip_goes_down_to_the_live_one() -> Result<(), Box<dyn Error>> {
    let fixture = FixtureBuilder::new()
        .default_branch("main")
        .gh_stack(None, 1, "main", &["a", "b"])
        .gh_stack_merged_branch(None, 1, "b")
        .build()?;
    assert_eq!(
        stack_destinations(fixture.repo()?, "b", StackModel::GhStack, StackMove::Top)?,
        vec![dest("a", 1, &[])]
    );
    Ok(())
}

/// main → a → b → {c → e, d}, with b deleted.
#[test]
fn forks_return_every_path_end_through_deleted_branches() -> Result<(), Box<dyn Error>> {
    let fixture = FixtureBuilder::new()
        .default_branch("main")
        .graphite_config(&["main"])
        .branch_metadata("a", "main")
        .ghost_branch_metadata("b", "a")
        .branch_metadata("c", "b")
        .branch_metadata("d", "b")
        .branch_metadata("e", "c")
        .build()?;
    let repo = fixture.repo()?;

    assert_eq!(
        stack_destinations(repo, "a", StackModel::Graphite, StackMove::Up(1))?,
        vec![dest("c", 1, &["b"]), dest("d", 1, &["b"])]
    );
    // `d`'s path ends before 2, so its tip stands in for it.
    assert_eq!(
        stack_destinations(repo, "a", StackModel::Graphite, StackMove::Up(2))?,
        vec![dest("d", 1, &["b"]), dest("e", 2, &["b"])]
    );
    assert_eq!(
        stack_destinations(repo, "a", StackModel::Graphite, StackMove::Top)?,
        vec![dest("d", 1, &["b"]), dest("e", 2, &["b"])]
    );
    // Siblings are never reached on the way down.
    assert_eq!(
        stack_destinations(repo, "e", StackModel::Graphite, StackMove::Down(2))?,
        vec![dest("a", 2, &["b"])]
    );
    Ok(())
}

#[test]
fn mixed_moves_within_whichever_tool_tracks_the_branch() -> Result<(), Box<dyn Error>> {
    let fixture = FixtureBuilder::new()
        .default_branch("main")
        .graphite_config(&["main"])
        .branch_metadata("g1", "main")
        .branch_metadata("g2", "g1")
        .gh_stack(None, 1, "main", &["h1", "h2"])
        .build()?;
    let repo = fixture.repo()?;
    let model = StackModel::Mixed {
        primary: StackProvider::GhStack,
    };
    for (from, to) in [("g1", "g2"), ("h1", "h2")] {
        assert_eq!(
            stack_destinations(repo, from, model, StackMove::Up(1))?,
            vec![dest(to, 1, &[])]
        );
    }
    Ok(())
}

#[test]
fn starting_outside_a_stack_is_an_error() -> Result<(), Box<dyn Error>> {
    let fixture = FixtureBuilder::new()
        .default_branch("main")
        .gh_stack(None, 1, "main", &["a"])
        .branch("loose")
        .build()?;
    let repo = fixture.repo()?;
    let error = |from: &str, model| stack_destinations(repo, from, model, StackMove::Up(1));

    assert!(matches!(
        error("main", StackModel::GhStack),
        Err(WorkonError::Stack(StackError::OnTrunk { .. }))
    ));
    assert!(matches!(
        error("loose", StackModel::GhStack),
        Err(WorkonError::Stack(StackError::NotInStack { .. }))
    ));
    assert!(matches!(
        error("a", StackModel::None),
        Err(WorkonError::Stack(StackError::NoStackTool))
    ));
    Ok(())
}
