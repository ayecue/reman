use crate::support::GitFixture;

#[test]
fn should_fail_a_pull_request_whose_raise_another_merged_pull_request_made_stale() {
    let fixture = GitFixture::create_pull_request_workspace();

    fixture.git(&["switch", "--quiet", "-c", "a"]);
    fixture.commit_core_change("a");
    fixture.git(&["switch", "--quiet", "-c", "b", "main"]);
    fixture.commit_core_change("b");

    let check = fixture.reman(&["check", "--base", "main"]);

    assert!(check.is_success, "{}{}", check.stdout, check.stderr);

    fixture.git(&["switch", "--quiet", "main"]);
    fixture.git(&["merge", "--quiet", "--ff-only", "a"]);
    fixture.git(&["switch", "--quiet", "b"]);

    let behind = fixture.reman(&["check", "--base", "main"]);

    assert!(!behind.is_success);
    assert!(
        behind
            .stdout
            .contains("error: the branch is not up to date with main: its head ")
            && behind.stdout.contains(
                " is not in the branch's history; rebase the branch onto main or merge main into it"
            ),
        "{}",
        behind.stdout
    );

    // `-X theirs` resolves the changelog conflict with B's stale 0.1.1 raise.
    fixture.git(&["rebase", "--quiet", "-X", "theirs", "main"]);

    let stale = fixture.reman(&["check", "--base", "main"]);

    assert!(!stale.is_success);
    assert!(
        stale.stdout.contains(
            "error: rs/core is 0.1.1, expected 0.1.2: main records 0.1.1 and the branch's changes raise it `patch`; run `reman release prepare` on top of main\n"
        ) && stale.stdout.contains("error: rs/app is 0.1.1, expected 0.1.2: "),
        "{}",
        stale.stdout
    );

    fixture.git(&["reset", "--quiet", "--hard", "HEAD~1"]);
    fixture.prepare();

    let after_prepare = fixture.reman(&["check", "--base", "main"]);

    assert!(
        after_prepare.is_success,
        "{}{}",
        after_prepare.stdout, after_prepare.stderr
    );
    assert!(
        fixture
            .read("rs/core/Cargo.toml")
            .contains("version = \"0.1.2\"")
    );
    assert!(fixture.read("rs/app/CHANGELOG.md").contains("## 0.1.2 · 2026-02-02\n\n### Dependencies\n\n- Update `core` 0.1.1 to 0.1.2 with the following changes:\n  - b\n\n## 0.1.1 · 2026-02-02\n\n### Dependencies\n\n- Update `core` 0.1.0 to 0.1.1 with the following changes:\n  - a\n"));

    fixture.git(&["switch", "--quiet", "main"]);
    fixture.git(&["merge", "--quiet", "--no-ff", "-m", "Merge b", "b"]);

    let after_merge = fixture.reman(&["check"]);

    assert!(
        after_merge.is_success,
        "{}{}",
        after_merge.stdout, after_merge.stderr
    );

    fixture
        .write_file("rs/core/src/c.rs", "")
        .commit("Change c");

    let after_push = fixture.reman(&["check"]);

    assert!(!after_push.is_success);
    assert!(
        after_push.stdout.contains(
            "error: rs/core changed since its release ("
        ) && after_push.stdout.contains(
            ": rs/core/src/c.rs) but no change file names it: name it in a pull request (`reman change rs/core:<level>`) and, unless the level is `none`, run `reman release prepare` there\n"
        ),
        "{}",
        after_push.stdout
    );
}
