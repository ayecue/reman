use std::collections::BTreeMap;

use reman_core::release::{PublishOptions, Publisher, VariableTable};
use reman_core::tasks::Mode;
use reman_host_core::MemoryHost;

use crate::support::Fixture;
use crate::support::release::create_diamond;
use crate::support::tasks::select_commands;

#[test]
fn should_run_the_tasks_of_the_ecosystem_without_configuring_them() {
    let fixture = create_diamond();

    let commands = select_commands(&fixture.repository(), Mode::Run, &["lint"], None);

    assert_eq!(
        commands,
        [
            "rs: cargo fmt --all --check",
            "rs: cargo clippy --workspace --all-targets -- -D warnings"
        ]
    );
}

#[test]
fn should_override_a_default_task_by_its_key() {
    let fixture = create_diamond();

    fixture.write_file(
        "reman.toml",
        &format!(
            "{}[languages.rust.tasks.rustfmt]\nrun = \"cargo +nightly fmt {{packages}} --check\"\n\n[languages.rust.tasks.clippy]\nenabled = false\n",
            crate::support::ROOT_FILE
        ),
    );

    let commands = select_commands(&fixture.repository(), Mode::Run, &["lint"], None);

    assert_eq!(commands, ["rs: cargo +nightly fmt --all --check"]);
}

#[test]
fn should_name_the_registered_languages_for_an_unknown_one() {
    let fixture = Fixture::new();

    fixture.write_file("go/reman.toml", "[workspace]\nlanguage = \"go\"\n");

    let error = format!("{:#}", fixture.reman().load(fixture.root()).err().unwrap());

    assert_eq!(
        error,
        "go/reman.toml: unknown language `go`: rust, typescript, dotnet"
    );
}

#[test]
fn should_refuse_a_host_that_is_not_linked() {
    let fixture = Fixture::new();

    fixture.write_file("reman.toml", "[repository]\ngitlab = \"owner/name\"\n");

    let error = fixture
        .reman()
        .load(fixture.root())
        .err()
        .unwrap()
        .to_string();

    assert_eq!(
        error,
        "[repository]: unknown key `gitlab` (linked hosts: memory)"
    );
}

#[test]
fn should_create_the_release_of_an_app_on_the_host() {
    let fixture = create_diamond();
    let host = fixture.host.clone();
    let repository = fixture
        .builder()
        .host(host.clone())
        .build()
        .unwrap()
        .load(fixture.root());
    let options = PublishOptions {
        dry_run: false,
        draft: false,
        offline: false,
        variables: VariableTable::new(BTreeMap::from([(
            MemoryHost::TOKEN_VARIABLE.to_owned(),
            "token".to_owned(),
        )])),
    };

    let publications = Publisher::new(&repository.unwrap(), &options)
        .unwrap()
        .publish(&mut Vec::new())
        .unwrap();

    assert_eq!(
        (
            publications.len(),
            host.releases()
                .iter()
                .map(|release| format!("{} {} {}", release.repository, release.tag, release.title))
                .collect::<Vec<_>>()
        ),
        (1, vec!["owner/name app/v0.1.0 app 0.1.0".to_owned()])
    );
}

#[test]
fn should_skip_an_app_whose_tag_the_host_has() {
    let fixture = create_diamond();

    fixture.host.add_tag("app/v0.1.0");

    let repository = fixture.repository();
    let options = PublishOptions {
        dry_run: true,
        draft: false,
        offline: false,
        ..PublishOptions::default()
    };

    let publications = Publisher::new(&repository, &options)
        .unwrap()
        .publish(&mut Vec::new())
        .unwrap();

    assert!(publications.is_empty());
}

#[test]
fn should_refuse_to_publish_without_the_credentials_of_the_host() {
    let fixture = create_diamond();
    let repository = fixture.repository();
    let options = PublishOptions {
        dry_run: false,
        draft: false,
        offline: false,
        ..PublishOptions::default()
    };

    let error = Publisher::new(&repository, &options)
        .unwrap()
        .publish(&mut Vec::new())
        .err()
        .unwrap()
        .to_string();

    assert_eq!(
        error,
        "publishing needs REMAN_MEMORY_TOKEN (memory), which the environment leaves unset"
    );
}

#[test]
fn should_name_the_hosted_repository_of_the_remote_in_a_new_repository_file() {
    let fixture = Fixture::new();

    std::fs::remove_file(fixture.root().join("reman.toml")).unwrap();
    fixture.vcs.set_remote_url("memory://acme/tool");

    let outcome = reman_core::init::Initializer::run(
        &fixture.reman(),
        fixture.root(),
        &Fixture::create_init_options(&[], &[]),
    )
    .unwrap();

    assert!(
        outcome
            .edits
            .read(std::path::Path::new("reman.toml"))
            .unwrap()
            .unwrap()
            .starts_with("[repository]\nmemory = \"acme/tool\"\n")
    );
}
