use crate::support::PublishWorker;

#[test]
fn should_use_requested_authentication() {
    let with_identity = PublishWorker {
        identity: Some("https://ci.example"),
    };

    assert_eq!(
        with_identity.request_plan(true, false),
        ["npm publish <tarball> --userconfig <configuration> --provenance=false"]
    );
    assert_eq!(
        with_identity.request_plan(true, true),
        ["npm publish <tarball> --userconfig <configuration> --provenance"]
    );
    assert_eq!(
        PublishWorker { identity: None }.request_plan(false, true),
        ["npm publish <tarball> --provenance"]
    );
}
