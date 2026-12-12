use reman_core::check::Check;

use super::Fixture;

/// The diamond in pull-request versioning, with the commit it starts at.
pub fn create_pull_request_diamond() -> (Fixture, String) {
    let fixture = Fixture::new();

    fixture.write_pull_request_root_file().write_diamond();

    let base = fixture.head();

    (fixture, base)
}

pub fn check(fixture: &Fixture, base: &str) -> Vec<String> {
    Check::run(&fixture.repository(), Some(base))
        .unwrap()
        .errors
}

pub fn check_prepared_state(fixture: &Fixture) -> Vec<String> {
    Check::run(&fixture.repository(), None).unwrap().errors
}
