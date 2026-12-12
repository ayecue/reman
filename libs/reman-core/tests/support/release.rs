use reman_core::release::plan;
use reman_core::repository::Repository;

use super::Fixture;

pub fn create_diamond() -> Fixture {
    Fixture::create_diamond()
}

pub fn create_plan(repository: &Repository) -> plan::Plan {
    Fixture::create_plan(repository)
}

pub fn format_versions(repository: &Repository, plan: &plan::Plan) -> Vec<String> {
    Fixture::format_versions(repository, plan)
}

pub fn apply(repository: &Repository) {
    Fixture::apply(repository);
}
