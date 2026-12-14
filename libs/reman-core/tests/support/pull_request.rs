use reman_core::check::Check;

use super::RepositoryFixture;

pub fn create_pull_request_diamond() -> (RepositoryFixture, String) {
    let fixture = RepositoryFixture::new();

    fixture.write_pull_request_root_file().write_diamond();

    let base = fixture.head();

    (fixture, base)
}

pub fn check(fixture: &RepositoryFixture, base: &str) -> Vec<String> {
    Check::run(&fixture.repository(), Some(base))
        .unwrap()
        .errors
}

pub fn check_release_readiness(fixture: &RepositoryFixture) -> Vec<String> {
    Check::run(&fixture.repository(), None).unwrap().errors
}
