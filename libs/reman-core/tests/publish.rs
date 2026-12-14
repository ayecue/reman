use std::collections::BTreeMap;

use reman_core::release::{PublishOptions, Publisher, VariableSet};
use reman_host_core::MemoryHost;
use reman_test_support::UploadScript;

use crate::support::RepositoryFixture;
use crate::support::publish::{ScriptRepository, create_upload_diamond};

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
        variables: VariableSet::new(BTreeMap::from([(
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
        format!("publishing needs {missing}, but the environment does not set them")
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
    let variables = VariableSet::read(
        &repository.open_checkout().unwrap(),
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
        error.starts_with("publishing needs REMAN_MEMORY_TOKEN (memory), but the environment and "),
        "{error}"
    );
}

#[test]
fn should_refuse_an_env_file_git_tracks() {
    let fixture = RepositoryFixture::create_diamond();

    fixture
        .write_file(".env", "CARGO_REGISTRY_TOKEN=\n")
        .commit();

    let repository = fixture.repository();
    let error = VariableSet::read(
        &repository.open_checkout().unwrap(),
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
    let variables = VariableSet::parse(
        "# Tokens.\nexport GITHUB_TOKEN=\"abc\"\nCARGO_REGISTRY_TOKEN = 'def'\nEMPTY=\n\nPLAIN=x=y\n",
    )
    .unwrap();

    assert_eq!(
        variables.into_iter().collect::<Vec<_>>(),
        [
            ("CARGO_REGISTRY_TOKEN".to_owned(), "def".to_owned()),
            ("EMPTY".to_owned(), String::new()),
            ("GITHUB_TOKEN".to_owned(), "abc".to_owned()),
            ("PLAIN".to_owned(), "x=y".to_owned()),
        ]
    );
    assert_eq!(
        VariableSet::parse("A=1\nsecret-value\n")
            .err()
            .unwrap()
            .to_string(),
        "line 2 is not `NAME=value`"
    );
}

#[test]
fn should_publish_offline_in_a_dry_run_without_a_hosted_repository() {
    let fixture = RepositoryFixture::create_diamond();
    let options = PublishOptions {
        dry_run: true,
        offline: true,
        ..PublishOptions::default()
    };
    let mut log = Vec::new();

    fixture.vcs.set_remote_url("https://gitlab.com/owner/name");
    Publisher::new(&fixture.repository(), &options)
        .unwrap()
        .publish(&mut log)
        .unwrap();

    let log = String::from_utf8(log).unwrap();

    assert!(
        log.contains(
            "and release \"app 0.1.0\" on the host (its repository isn't resolved offline)"
        ),
        "{log}"
    );
}

#[test]
fn should_name_the_remote_a_real_publication_finds_no_repository_in() {
    let fixture = RepositoryFixture::create_diamond();
    let options = PublishOptions::default();

    fixture.vcs.set_remote_url("https://gitlab.com/owner/name");

    let error_with_host = Publisher::new(&fixture.repository(), &options)
        .err()
        .unwrap()
        .to_string();

    fixture.write_file(
        "reman.toml",
        &RepositoryFixture::ROOT_FILE.replace("host = \"memory\"\n", ""),
    );

    let error_without_host = Publisher::new(&fixture.repository(), &options)
        .err()
        .unwrap()
        .to_string();

    assert_eq!(
        error_with_host,
        "the remote `origin`, https://gitlab.com/owner/name, names no repository on memory"
    );
    assert_eq!(
        error_without_host,
        "no host's worker recognizes the remote `origin`, https://gitlab.com/owner/name: point it at a hosted repository, or name the host in [repository] host"
    );
}

#[test]
fn should_upload_each_absent_package_with_the_token_and_the_plan_files() {
    let repository = ScriptRepository::new();

    std::fs::write(repository.registry.path().join("left-0.1.0"), "earlier").unwrap();

    let log = repository.publish(PublishOptions::default()).unwrap();

    assert!(log.contains("script has left 0.1.0\n"), "{log}");
    assert!(
        log.contains("upload to script: core 0.1.0, app 0.1.0\n"),
        "{log}"
    );
    assert_eq!(
        ["core-0.1.0", "left-0.1.0", "right-0.1.0", "app-0.1.0"]
            .map(|package| repository.script.read_upload(package)),
        [
            Some("packed".to_owned()),
            Some("earlier".to_owned()),
            None,
            Some("packed".to_owned())
        ]
    );
    assert_eq!(
        repository.script.read_environment("core-0.1.0").unwrap(),
        "token=secret\nconfiguration=token from $REMAN_SCRIPT_TOKEN"
    );
}

#[test]
fn should_count_a_version_the_registry_has_already_as_published() {
    let repository = ScriptRepository::new();

    repository
        .script
        .fail_once("core-0.1.0", "error: duplicate version", false);

    let log = repository.publish(PublishOptions::default()).unwrap();

    assert!(log.contains("script has core already\n"), "{log}");
    assert!(repository.script.read_upload("app-0.1.0").is_some());
}

#[test]
fn should_continue_after_a_failed_upload_that_reached_the_registry() {
    let repository = ScriptRepository::new();

    repository
        .script
        .fail_once("core-0.1.0", "error: connection reset", true);

    let log = repository.publish(PublishOptions::default()).unwrap();

    assert!(
        log.contains("failed (exit code 1), but script has core now\n"),
        "{log}"
    );
    assert!(repository.script.read_upload("app-0.1.0").is_some());
}

#[test]
fn should_stop_at_a_failed_upload_and_upload_only_the_absent_packages_again() {
    let repository = ScriptRepository::new();

    repository
        .script
        .fail_once("left-0.1.0", "error: server error", false);

    let error = repository.publish(PublishOptions::default()).unwrap_err();

    assert!(
        error.to_string().ends_with("failed (exit code 1)"),
        "{error:#}"
    );
    assert_eq!(
        ["core-0.1.0", "left-0.1.0", "app-0.1.0"]
            .map(|package| repository.script.read_upload(package).is_some()),
        [true, false, false]
    );

    let log = repository.publish(PublishOptions::default()).unwrap();

    assert!(log.contains("script has core 0.1.0\n"), "{log}");
    assert!(
        log.contains("upload to script: left 0.1.0, app 0.1.0\n"),
        "{log}"
    );
}

#[test]
fn should_upload_through_the_ci_identity_without_a_token() {
    let repository = ScriptRepository::new();
    let options = PublishOptions {
        variables: VariableSet::new(BTreeMap::from([
            (
                UploadScript::IDENTITY_VARIABLE.to_owned(),
                "https://ci".to_owned(),
            ),
            (MemoryHost::TOKEN_VARIABLE.to_owned(), "token".to_owned()),
        ])),
        ..PublishOptions::default()
    };
    let mut log = Vec::new();

    Publisher::new(&repository.fixture.repository(), &options)
        .unwrap()
        .publish(&mut log)
        .unwrap();

    let log = String::from_utf8(log).unwrap();

    assert!(
        log.contains("script uploads through the CI's identity (REMAN_SCRIPT_IDENTITY is set), without a token\n"),
        "{log}"
    );
    assert_eq!(
        repository.script.read_environment("core-0.1.0").unwrap(),
        "token=\nconfiguration=token from $REMAN_SCRIPT_TOKEN"
    );
}

#[test]
fn should_upload_a_package_from_its_file_and_refuse_a_file_no_package_names() {
    let repository = ScriptRepository::new();
    let packages = tempfile::tempdir().unwrap();

    std::fs::write(packages.path().join("core-0.1.0.script"), "prebuilt").unwrap();

    let options = || PublishOptions {
        packages: Some(packages.path().to_owned()),
        ..PublishOptions::default()
    };

    repository.publish(options()).unwrap();

    assert_eq!(
        ["core-0.1.0", "left-0.1.0"].map(|package| repository.script.read_upload(package)),
        [Some("prebuilt".to_owned()), Some("packed".to_owned())]
    );

    std::fs::write(packages.path().join("other-1.0.0.script"), "").unwrap();

    let error = repository.publish(options()).unwrap_err().to_string();

    assert!(
        error.starts_with("other-1.0.0.script in ")
            && error.ends_with(
                " is no file of a released package: remove it, or publish from another folder"
            ),
        "{error}"
    );
}

#[test]
fn should_refuse_a_crate_file_since_cargo_uploads_from_sources() {
    let fixture = create_upload_diamond();
    let packages = tempfile::tempdir().unwrap();

    std::fs::write(packages.path().join("core-0.1.0.crate"), "").unwrap();

    let options = PublishOptions {
        dry_run: true,
        offline: true,
        packages: Some(packages.path().to_owned()),
        ..PublishOptions::default()
    };
    let error = Publisher::new(&fixture.repository(), &options)
        .unwrap()
        .publish(&mut Vec::new())
        .unwrap_err();

    assert_eq!(
        format!("{error:#}"),
        "planning the upload to crates.io: core: Cargo uploads crates from their sources, so the package file can't be used"
    );
}

#[test]
fn should_upload_the_assets_a_release_lacks_and_never_replace_one() {
    let repository = ScriptRepository::new();
    let fixture = &repository.fixture;

    fixture
        .write_file(
            "rs/app/reman.toml",
            "[project]\nkind = \"app\"\nassets = [\"dist/*.txt\"]\n",
        )
        .write_file("dist/a.txt", "A")
        .write_file("dist/b.txt", "B")
        .commit();

    let dry_run = repository
        .publish(PublishOptions {
            dry_run: true,
            ..PublishOptions::default()
        })
        .unwrap();

    assert!(
        dry_run.contains("would upload the asset a.txt (dist/a.txt) to app/v0.1.0\n"),
        "{dry_run}"
    );

    repository.publish(PublishOptions::default()).unwrap();
    fixture
        .write_file("dist/c.txt", "C")
        .commit()
        .tag("app/v0.1.0");

    let rerun = repository.publish(PublishOptions::default()).unwrap();

    assert!(
        rerun.contains("the release app/v0.1.0 has the asset a.txt already\n")
            && rerun.contains("upload the asset c.txt (dist/c.txt) to app/v0.1.0\n"),
        "{rerun}"
    );
    assert_eq!(
        fixture.host.releases()[0].assets,
        [
            ("a.txt".to_owned(), "A".to_owned()),
            ("b.txt".to_owned(), "B".to_owned()),
            ("c.txt".to_owned(), "C".to_owned()),
        ]
    );
}

#[test]
fn should_refuse_an_asset_pattern_that_matches_no_file() {
    let repository = ScriptRepository::new();

    repository
        .fixture
        .write_file(
            "rs/app/reman.toml",
            "[project]\nkind = \"app\"\nassets = [\"dist/*.zip\"]\n",
        )
        .commit();

    let error = repository.publish(PublishOptions::default()).unwrap_err();

    assert_eq!(
        format!("{error:#}"),
        "the assets of rs/app: the asset pattern `dist/*.zip` matches no file"
    );
}
