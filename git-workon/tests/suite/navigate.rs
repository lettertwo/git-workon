use std::path::{Path, PathBuf};
use std::time::Duration;

use assert_cmd::cargo_bin_cmd;
use expectrl::Expect;
use git_workon_fixture::prelude::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// main → a → b → c, with worktrees for main and a.
fn linear() -> Result<Fixture, Box<dyn std::error::Error>> {
    FixtureBuilder::new()
        .bare(true)
        .default_branch("main")
        .worktree("main")
        .worktree("a")
        .config("workon.stackModel", "gh-stack")
        .gh_stack(None, 1, "main", &["a", "b", "c"])
        .build()
}

/// main → a → {b, c}, with worktrees for main and a.
fn forked() -> Result<Fixture, Box<dyn std::error::Error>> {
    FixtureBuilder::new()
        .bare(true)
        .default_branch("main")
        .worktree("main")
        .worktree("a")
        .config("workon.stackModel", "graphite")
        .graphite_config(&["main"])
        .branch_metadata("a", "main")
        .branch_metadata("b", "a")
        .branch_metadata("c", "a")
        .build()
}

/// Run a command that should succeed, returning the path it printed and its stderr.
fn go(dir: &Path, args: &[&str]) -> Result<(PathBuf, String), Box<dyn std::error::Error>> {
    let output = cargo_bin_cmd!("git-workon")
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .args(args)
        .output()?;
    let stderr = String::from_utf8(output.stderr)?;
    assert!(output.status.success(), "{args:?} failed: {stderr}");
    let path = PathBuf::from(String::from_utf8(output.stdout)?.trim_end());
    Ok((path.canonicalize()?, stderr))
}

/// Run a command that should fail under `--json`, returning its error code.
fn error_code(dir: &Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let output = cargo_bin_cmd!("git-workon")
        .current_dir(dir)
        .args(args)
        .arg("--json")
        .output()?;
    assert!(!output.status.success(), "{args:?} should fail");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    Ok(json["error"]["code"].as_str().unwrap_or("").to_string())
}

fn assert_head(worktree: &Path, branch: &str) -> TestResult {
    git2::Repository::open(worktree)?.assert(predicate::repo::head_matches(branch));
    Ok(())
}

#[test]
fn moves_within_the_current_worktree() -> TestResult {
    let fixture = linear()?;
    let home = fixture.root()?.join("a");

    for (args, branch) in [
        (&["up"][..], "b"),
        (&["top"], "c"),
        (&["down", "2"], "a"),
        (&["up", "2"], "c"),
        (&["bottom"], "a"),
    ] {
        let (path, stderr) = go(&home, args)?;
        assert_eq!(path, home.canonicalize()?, "{args:?}");
        assert_head(&home, branch)?;
        assert!(
            !stderr.contains("no longer has a worktree"),
            "{args:?}: moving within a stack evicts nothing: {stderr}"
        );
    }

    fixture
        .repo()?
        .assert(predicate::repo::has_worktree("b").not())
        .assert(predicate::repo::has_worktree("c").not());
    Ok(())
}

#[test]
fn goes_to_the_worktree_that_has_the_branch() -> TestResult {
    let fixture = FixtureBuilder::new()
        .bare(true)
        .default_branch("main")
        .worktree("main")
        .worktree("a")
        .worktree("b")
        .config("workon.stackModel", "gh-stack")
        .gh_stack(None, 1, "main", &["a", "b"])
        .build()?;
    let root = fixture.root()?;

    let (path, _) = go(&root.join("a"), &["up"])?;

    assert_eq!(path, root.join("b").canonicalize()?);
    assert_head(&root.join("a"), "a")
}

#[test]
fn stops_at_the_end_and_stays_in_the_subdirectory() -> TestResult {
    let fixture = linear()?;
    let home = fixture.root()?.join("a");
    let sub = home.join("src");
    std::fs::create_dir(&sub)?;
    std::fs::write(sub.join("notes.txt"), "notes")?;

    let (path, stderr) = go(&sub, &["down"])?;
    assert_eq!(path, sub.canonicalize()?);
    assert!(
        stderr.contains("Already at the bottom of the stack"),
        "{stderr}"
    );
    assert_head(&home, "a")?;

    let (path, stderr) = go(&sub, &["up", "9"])?;
    assert_eq!(path, sub.canonicalize()?);
    assert!(
        stderr.contains("Stopped at 'c', the top of the stack"),
        "{stderr}"
    );
    assert_head(&home, "c")
}

#[test]
fn reports_skipped_branches() -> TestResult {
    let fixture = FixtureBuilder::new()
        .bare(true)
        .default_branch("main")
        .worktree("a")
        .config("workon.stackModel", "gh-stack")
        .gh_stack(None, 1, "main", &["a", "b", "c"])
        .gh_stack_merged_branch(None, 1, "b")
        .build()?;
    let home = fixture.root()?.join("a");

    let (_, stderr) = go(&home, &["up"])?;

    assert!(stderr.contains("Skipped merged or deleted: b"), "{stderr}");
    assert_head(&home, "c")
}

#[test]
fn fork_prompts_and_moves_to_the_choice() -> TestResult {
    let fixture = forked()?;
    let home = fixture.root()?.join("a");

    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_git-workon"));
    cmd.current_dir(&home).arg("up");
    let mut session = expectrl::Session::spawn(cmd)?;
    session.set_expect_timeout(Some(Duration::from_secs(10)));
    session.expect("The stack forks here")?;
    session.send("\x1b[B\r")?;
    session.expect(expectrl::Eof)?;

    assert_head(&home, "c")
}

#[test]
fn errors_are_structured_and_move_nothing() -> TestResult {
    let fixture = forked()?;
    let root = fixture.root()?;
    let home = root.join("a");

    assert_eq!(error_code(&home, &["up"])?, "workon::stack::ambiguous_move");
    assert_eq!(
        error_code(&home, &["up", "--no-stack"])?,
        "workon::stack::disabled"
    );
    assert_eq!(
        error_code(&root.join("main"), &["top"])?,
        "workon::stack::on_trunk"
    );
    assert_head(&home, "a")?;

    let repo = git2::Repository::open(&home)?;
    repo.set_head_detached(repo.head()?.peel_to_commit()?.id())?;
    assert_eq!(
        error_code(&home, &["down"])?,
        "workon::stack::detached_head"
    );
    Ok(())
}

#[test]
fn zero_is_rejected() -> TestResult {
    let fixture = linear()?;
    cargo_bin_cmd!("git-workon")
        .current_dir(fixture.root()?.join("a"))
        .args(["up", "0"])
        .assert()
        .failure()
        .code(2);
    Ok(())
}
