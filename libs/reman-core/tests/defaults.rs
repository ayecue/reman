use std::collections::BTreeMap;

use reman_core::release::{PublishOptions, Publisher, VariableSet};
use reman_core::tasks::Mode;
use reman_host_core::MemoryHost;

use crate::support::RepositoryFixture;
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
    let fixture = RepositoryFixture::new();

    fixture.write_file("go/reman.toml", "[workspace]\nlanguage = \"go\"\n");

    let error = format!("{:#}", fixture.reman().load().err().unwrap());

    assert_eq!(
        error,
        "go/reman.toml: unknown language `go`: rust, typescript, dotnet (a worker of [catalogs] in reman.toml serves each)"
    );
}

#[test]
fn should_refuse_a_host_no_worker_serves() {
    let fixture = RepositoryFixture::new();

    fixture.write_file(
        "reman.toml",
        "[repository]\nvcs = \"memory\"\nhost = \"gitlab\"\n",
    );

    let error = fixture.reman().load().err().unwrap().to_string();

    assert_eq!(
        error,
        "[repository] host: no worker serves the host `gitlab` (served: memory)"
    );
}

#[test]
fn should_create_the_release_of_an_app_on_the_host() {
    let fixture = create_diamond();
    let host = fixture.host.clone();
    let repository = fixture.reman().load();
    let options = PublishOptions {
        dry_run: false,
        draft: false,
        offline: false,
        variables: VariableSet::new(BTreeMap::from([(
            MemoryHost::TOKEN_VARIABLE.to_owned(),
            "token".to_owned(),
        )])),
        packages: None,
        selection: None,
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
fn should_refuse_an_app_whose_tag_only_the_host_has() {
    let fixture = create_diamond();

    fixture.host.add_tag("app/v0.1.0");

    let repository = fixture.repository();
    let options = PublishOptions {
        dry_run: true,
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
        "owner/name has the tag app/v0.1.0, which the checkout lacks: fetch the tags (`git fetch --tags`) and publish again"
    );
}

#[test]
fn should_create_the_missing_release_of_a_tag_at_head_when_publishing_again() {
    let fixture = create_diamond();
    let options = PublishOptions {
        variables: VariableSet::new(BTreeMap::from([(
            MemoryHost::TOKEN_VARIABLE.to_owned(),
            "token".to_owned(),
        )])),
        ..PublishOptions::default()
    };
    let publish = || {
        let mut log = Vec::new();
        let publications = Publisher::new(&fixture.repository(), &options)
            .unwrap()
            .publish(&mut log)
            .map(|publications| {
                publications
                    .iter()
                    .map(|app| (app.tag.clone(), app.is_new))
                    .collect::<Vec<_>>()
            })
            .map_err(|error| error.to_string());

        (publications, String::from_utf8(log).unwrap())
    };

    fixture.host.set_release_failure(true);

    let (failure, _) = publish();

    assert_eq!(
        (failure, fixture.host.tags(), fixture.host.releases().len()),
        (
            Err("creating the release app/v0.1.0 failed".to_owned()),
            vec!["app/v0.1.0".to_owned()],
            0
        )
    );

    fixture.host.set_release_failure(false);
    fixture.tag("app/v0.1.0");

    let (rerun, log) = publish();

    assert_eq!(rerun, Ok(vec![("app/v0.1.0".to_owned(), true)]));
    assert!(
        log.contains("creating: release \"app 0.1.0\" of the tag app/v0.1.0, which names HEAD"),
        "{log}"
    );

    let (repeat, log) = publish();

    assert_eq!(
        (repeat, fixture.host.releases().len()),
        (Ok(vec![("app/v0.1.0".to_owned(), false)]), 1)
    );
    assert!(
        log.contains("tagged and released at HEAD already: app/v0.1.0"),
        "{log}"
    );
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
        "publishing needs REMAN_MEMORY_TOKEN (memory), but the environment does not set them"
    );
}

#[test]
fn should_name_the_host_that_recognizes_the_remote_in_a_new_repository_file() {
    let fixture = RepositoryFixture::new();

    std::fs::remove_file(fixture.root().join("reman.toml")).unwrap();
    fixture.vcs.set_remote_url("memory://acme/tool");

    let outcome = reman_core::init::Initializer::run(
        &fixture.reman(),
        &RepositoryFixture::create_init_options(&[], &[]),
    )
    .unwrap();

    assert!(
        outcome
            .edits
            .read(std::path::Path::new("reman.toml"))
            .unwrap()
            .unwrap()
            .starts_with("[repository]\nvcs = \"memory\"\nhost = \"memory\"\n")
    );
}
