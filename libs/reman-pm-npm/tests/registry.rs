use std::path::Path;

use reman_http::HttpClient;
use reman_pm_core::{PublishPackage, PublishRequest, Registry, UploadFailure};
use reman_pm_npm::{NpmPublication, NpmRegistry};
use reman_test_support::{AnonymousClient, FileServer, RepositoryFixture};

#[test]
fn should_look_up_a_version_uncached_with_the_scope_encoded() {
    let server = FileServer::new();
    let registry = NpmRegistry::new(&server.url(""));

    server.add_file("@typeport%2fcore/1.0.0", b"{}");

    let has_version = |version: &str| {
        registry
            .has_version(
                &HttpClient::new(),
                &AnonymousClient,
                "@typeport/core",
                version,
            )
            .unwrap()
    };

    assert_eq!((has_version("1.0.0"), has_version("1.1.0")), (true, false));
    assert_eq!(
        server.request_log()[0].header("cache-control"),
        Some("no-cache")
    );
}

#[test]
fn should_count_a_version_npm_has_already_as_published() {
    let registry = NpmRegistry::NPMJS;

    assert_eq!(
        registry.classify_failure(
            "npm error code E409\nnpm error 409 Conflict - PUT https://registry.npmjs.org/@typeport%2fcore - Cannot publish over previously published version \"1.0.0\"."
        ),
        UploadFailure::Duplicate
    );
    assert_eq!(
        registry.classify_failure("npm error code E403\nnpm error 403 Forbidden"),
        UploadFailure::Other
    );
}

#[test]
fn should_pack_with_the_workspace_package_manager_and_publish_with_a_token_configuration() {
    let packages = [
        RepositoryFixture::create_package("@typeport/core", "ts/core"),
        RepositoryFixture::create_package("@typeport/cli", "ts/cli"),
    ];
    let output = Path::new("/tmp/out");
    let request = PublishRequest {
        root: Path::new("/repository"),
        registry: "npm",
        workspace: Path::new(""),
        packages: vec![
            PublishPackage {
                package: &packages[0],
                file: None,
            },
            PublishPackage {
                package: &packages[1],
                file: Some("/artifacts/typeport-cli-1.0.0.tgz".into()),
            },
        ],
        output,
    };
    let plan = NpmPublication {
        pack_program: "pnpm",
        has_identity: false,
    }
    .create_plan(&request)
    .unwrap();
    // Package files and the configuration are absolute paths, joined with the system's separator.
    let tarball = output.join("typeport-core-1.0.0.tgz");
    let configuration = output.join(".npmrc");

    assert_eq!(
        plan.steps
            .iter()
            .map(|step| (
                step.packages.join(" "),
                step.commands
                    .iter()
                    .map(|command| format!("{}: {}", command.describe_folder(), command.format()))
                    .collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>(),
        [
            (
                "@typeport/core".to_owned(),
                vec![
                    "ts/core: pnpm pack --pack-destination /tmp/out".to_owned(),
                    format!(
                        ".: npm publish {} --userconfig {}",
                        tarball.display(),
                        configuration.display()
                    )
                ]
            ),
            (
                "@typeport/cli".to_owned(),
                vec![format!(
                    ".: npm publish /artifacts/typeport-cli-1.0.0.tgz --userconfig {}",
                    configuration.display()
                )]
            ),
        ]
    );
    assert_eq!(
        plan.files,
        [(
            configuration,
            "//registry.npmjs.org/:_authToken=${NODE_AUTH_TOKEN}\n".to_owned()
        )]
    );
}

#[test]
fn should_publish_with_provenance_and_no_token_with_the_ci_identity() {
    let package = RepositoryFixture::create_package("@typeport/core", "ts/core");
    let request = PublishRequest {
        root: Path::new("/repository"),
        registry: "npm",
        workspace: Path::new(""),
        packages: vec![PublishPackage {
            package: &package,
            file: None,
        }],
        output: Path::new("/tmp/out"),
    };
    let plan = NpmPublication {
        pack_program: "npm",
        has_identity: true,
    }
    .create_plan(&request)
    .unwrap();

    assert_eq!(
        plan.steps[0]
            .commands
            .iter()
            .map(|command| command.format())
            .collect::<Vec<_>>(),
        [
            "npm pack --pack-destination /tmp/out".to_owned(),
            format!(
                "npm publish {} --provenance",
                request.output.join("typeport-core-1.0.0.tgz").display()
            )
        ]
    );
    assert!(plan.files.is_empty());
}

#[test]
fn should_name_the_tarball_npm_pack_writes() {
    assert_eq!(
        [
            RepositoryFixture::create_package("@typeport/cli-darwin-arm64", "a"),
            RepositoryFixture::create_package("left-pad", "b"),
        ]
        .map(|package| NpmPublication::name_file(&package).unwrap()),
        ["typeport-cli-darwin-arm64-1.0.0.tgz", "left-pad-1.0.0.tgz"]
    );
}
