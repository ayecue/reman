use crate::support::GitFixture;

#[test]
fn should_warn_that_check_since_is_deprecated() {
    let fixture = GitFixture::create_pull_request_workspace();

    let since = fixture.reman(&["check", "--since", "main"]);

    assert!(since.is_success, "{}{}", since.stdout, since.stderr);
    assert_eq!(
        since.stderr,
        "warning: `reman check --since` is deprecated and will be removed in reman 2.0: use `--base`\n"
    );

    let base = fixture.reman(&["check", "--base", "main"]);

    assert!(base.is_success, "{}{}", base.stdout, base.stderr);
    assert_eq!(base.stderr, "");
}
