use std::collections::BTreeMap;

use reman_core::release::{PublishOptions, Publisher, VariableTable};

use crate::support::Fixture;
use crate::support::publish::create_upload_diamond;

#[test]
fn should_list_the_packages_to_upload_in_a_dry_run() {
    let fixture = create_upload_diamond();
    let repository = fixture.repository();
    let options = PublishOptions {
        dry_run: true,
        offline: true,
        ..PublishOptions::default()
    };
    let mut log = Vec::new();

    Publisher::new(&repository, &options)
        .unwrap()
        .publish(&mut log)
        .unwrap();

    let log = String::from_utf8(log).unwrap();

    assert!(
        log.contains(
            "would upload to crates.io: core 0.1.0, left 0.1.0, app 0.1.0\n  in rs: CARGO_TARGET_DIR=target/publish cargo publish --locked --package core --package left --package app\n"
        ),
        "the private right is no upload: {log}"
    );
    assert!(
        log.contains(
            "note: publishing needs CARGO_REGISTRY_TOKEN (crates.io), REMAN_MEMORY_TOKEN (memory)"
        ),
        "{log}"
    );
}

#[test]
fn should_name_every_token_a_publication_lacks_before_uploading() {
    let fixture = create_upload_diamond();
    let repository = fixture.repository();
    let options = PublishOptions {
        variables: VariableTable::new(BTreeMap::from([(
            "CARGO_REGISTRY_TOKEN".to_owned(),
            String::new(),
        )])),
        ..PublishOptions::default()
    };

    let error = Publisher::new(&repository, &options)
        .unwrap()
        .publish(&mut Vec::new())
        .err()
        .unwrap()
        .to_string();

    let missing = if std::env::var_os("CARGO_REGISTRY_TOKEN").is_none() {
        "CARGO_REGISTRY_TOKEN (crates.io), REMAN_MEMORY_TOKEN (memory)"
    } else {
        "REMAN_MEMORY_TOKEN (memory)"
    };

    assert_eq!(
        error,
        format!("publishing needs {missing}, which the environment leaves unset")
    );
}

#[test]
fn should_check_the_tokens_of_an_env_file_in_a_dry_run() {
    let fixture = create_upload_diamond();

    fixture
        .write_file(".gitignore", ".env\n")
        .commit()
        .write_file(".env", "CARGO_REGISTRY_TOKEN=dummy\nREMAN_MEMORY_TOKEN=\n");

    let repository = fixture.repository();
    let variables = VariableTable::read(
        repository.open_checkout().unwrap().as_ref(),
        &repository.root,
        &repository.root.join(".env"),
    )
    .unwrap();
    let options = PublishOptions {
        dry_run: true,
        offline: true,
        variables,
        ..PublishOptions::default()
    };

    let error = Publisher::new(&repository, &options)
        .unwrap()
        .publish(&mut Vec::new())
        .err()
        .unwrap()
        .to_string();

    assert!(
        error.starts_with(
            "publishing needs REMAN_MEMORY_TOKEN (memory), which the environment and "
        ),
        "{error}"
    );
}

#[test]
fn should_refuse_an_env_file_git_tracks() {
    let fixture = Fixture::create_diamond();

    fixture
        .write_file(".env", "CARGO_REGISTRY_TOKEN=\n")
        .commit();

    let repository = fixture.repository();
    let error = VariableTable::read(
        repository.open_checkout().unwrap().as_ref(),
        &repository.root,
        &repository.root.join(".env"),
    )
    .err()
    .unwrap()
    .to_string();

    assert!(
        error.ends_with(".env is tracked by git, but it carries tokens: `git rm --cached .env`, and name it in .gitignore"),
        "{error}"
    );
}

#[test]
fn should_read_the_variables_of_an_env_file() {
    let values = VariableTable::parse(
        "# Tokens.\nexport GITHUB_TOKEN=\"abc\"\nCARGO_REGISTRY_TOKEN = 'def'\nEMPTY=\n\nPLAIN=x=y\n",
    )
    .unwrap();

    assert_eq!(
        values.into_iter().collect::<Vec<_>>(),
        [
            ("CARGO_REGISTRY_TOKEN".to_owned(), "def".to_owned()),
            ("EMPTY".to_owned(), String::new()),
            ("GITHUB_TOKEN".to_owned(), "abc".to_owned()),
            ("PLAIN".to_owned(), "x=y".to_owned()),
        ]
    );
    assert_eq!(
        VariableTable::parse("A=1\nsecret-value\n")
            .err()
            .unwrap()
            .to_string(),
        "line 2 is not `NAME=value`"
    );
}
