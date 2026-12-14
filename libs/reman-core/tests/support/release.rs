use reman_core::release::plan;
use reman_core::repository::Repository;

use super::RepositoryFixture;

pub fn create_diamond() -> RepositoryFixture {
    RepositoryFixture::create_diamond()
}

pub fn create_plan(repository: &Repository) -> plan::Plan {
    RepositoryFixture::create_plan(repository)
}

pub fn format_versions(repository: &Repository, plan: &plan::Plan) -> Vec<String> {
    RepositoryFixture::format_versions(repository, plan)
}

pub fn apply(repository: &Repository) {
    RepositoryFixture::apply(repository);
}
