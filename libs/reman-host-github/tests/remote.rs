use reman_host_core::Host;
use reman_host_github::GitHub;

#[test]
fn should_find_the_repository_of_each_form_of_a_remote_url() {
    let repositories = [
        "https://github.com/owner/name.git",
        "git@github.com:owner/name.git",
        "ssh://git@github.com/owner/name",
        "https://gitlab.com/owner/name.git",
    ]
    .map(|url| GitHub.find_repository(url));

    assert_eq!(
        repositories,
        [
            Some("owner/name".to_owned()),
            Some("owner/name".to_owned()),
            Some("owner/name".to_owned()),
            None
        ]
    );
}
