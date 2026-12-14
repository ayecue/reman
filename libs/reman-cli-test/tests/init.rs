use crate::support::GitFixture;

#[test]
fn should_lock_and_install_the_workers_before_initializing_a_repository_without_reman_lock() {
    let fixture = GitFixture::create_single_crate();

    let dry_run = fixture.reman(&["init", "--dry-run"]);

    assert!(!dry_run.is_success);
    assert!(
        dry_run.stderr.contains(
            "error: reman.lock is missing: run `reman workers update` and `reman workers install` first, or `reman init` without --dry-run, which runs them"
        ),
        "{}",
        dry_run.stderr
    );

    let init = fixture.reman(&["init"]);

    assert!(init.is_success, "{}{}", init.stdout, init.stderr);
    assert!(
        init.stdout.starts_with(
            "reman.lock is missing: running `reman workers update` and `reman workers install`\n"
        ),
        "{}",
        init.stdout
    );

    let root_file = fixture.read("reman.toml");

    assert!(
        root_file.starts_with("# The workers' catalog.\n[catalogs]\n")
            && root_file.contains("\n[repository]\nvcs = \"git\"\n")
            && root_file.contains("\n[workspace]\nlanguage = \"rust\"\n")
            && root_file.contains("\n[project]\nkind = \"app\"\n"),
        "{root_file}"
    );
    assert!(
        fixture
            .read(".changes/release.toml")
            .contains("\"rs/tool\" = \"0.2.0\"")
    );

    let check = fixture.reman(&["check"]);

    assert!(check.is_success, "{}{}", check.stdout, check.stderr);
}
