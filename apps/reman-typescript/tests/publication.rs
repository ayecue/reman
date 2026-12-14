use crate::support::PublishWorker;

#[test]
fn should_use_environment_authentication_for_protocol_1_0() {
    let with_identity = PublishWorker {
        identity: Some("https://ci.example"),
    };
    let without_identity = PublishWorker { identity: None };

    assert_eq!(
        with_identity.request_plan_1_0(),
        ["npm publish <tarball> --provenance"]
    );
    assert_eq!(
        without_identity.request_plan_1_0(),
        ["npm publish <tarball> --userconfig <configuration> --provenance=false"]
    );
}

#[test]
fn should_use_requested_authentication_for_protocol_1_1() {
    let with_identity = PublishWorker {
        identity: Some("https://ci.example"),
    };

    assert_eq!(
        with_identity.request_plan_1_1(true, false),
        ["npm publish <tarball> --userconfig <configuration> --provenance=false"]
    );
    assert_eq!(
        with_identity.request_plan_1_1(true, true),
        ["npm publish <tarball> --userconfig <configuration> --provenance"]
    );
    assert_eq!(
        PublishWorker { identity: None }.request_plan_1_1(false, true),
        ["npm publish <tarball> --provenance"]
    );
}
