use crate::support::GitFixture;

#[test]
fn should_refuse_to_publish_an_app_whose_tag_names_a_commit_head_lacks() {
    let fixture = GitFixture::create_pull_request_workspace();

    fixture.git(&["switch", "--quiet", "-c", "side"]);
    fixture.write_file("notes.txt", "Side.\n").commit("Side");
    fixture.git(&["tag", "app/v0.1.0"]);
    fixture.git(&["switch", "--quiet", "main"]);

    let publish = fixture.reman(&["release", "publish", "--dry-run", "--offline"]);

    assert!(!publish.is_success);
    assert!(
        publish.stderr.contains("error: the tag app/v0.1.0 names ")
            && publish.stderr.contains(", which HEAD ")
            && publish.stderr.contains(
                " doesn't contain: publish from a commit that contains it, or delete the tag"
            ),
        "{}",
        publish.stderr
    );
}
