use std::path::Path;

use reman_http::HttpClient;
use reman_pm_core::{
    PublishAuthentication, PublishPackage, PublishRequest, Registry, UploadFailure,
};
use reman_pm_dotnet::{DotnetPublication, NuGetRegistry};
use reman_test_support::{AnonymousClient, FileServer, RepositoryFixture};

use crate::support::DotnetFolder;

#[test]
fn should_look_up_a_version_in_the_flat_container() {
    let server = FileServer::new();
    let registry = NuGetRegistry::new(&server.url(""));

    server.add_file(
        "typeport.core/index.json",
        b"{\"versions\":[\"0.9.0\",\"1.0.0-beta.1\"]}",
    );

    let has_version = |name: &str, version: &str| {
        registry
            .has_version(&HttpClient::new(), &AnonymousClient, name, version)
            .unwrap()
    };

    assert_eq!(
        [
            has_version("Typeport.Core", "1.0.0-Beta.1"),
            has_version("Typeport.Core", "1.0.0"),
            has_version("Typeport.Other", "1.0.0"),
        ],
        [true, false, false]
    );
}

#[test]
fn should_count_a_package_nuget_has_already_as_published() {
    assert_eq!(
        NuGetRegistry::NUGET_ORG.classify_failure(
            "Response status code does not indicate success: 409 (A package with ID 'Typeport.Core' and version '1.0.0' already exists and cannot be modified.)."
        ),
        UploadFailure::Duplicate
    );
}

#[test]
fn should_pack_the_packable_project_and_push_it_with_the_key_by_name() {
    let folder = DotnetFolder::new()
        .write_project("dotnet/core/src/Typeport.Core.csproj", "")
        .write_project("dotnet/core/tests/Typeport.Core.Tests.csproj", "")
        .write_project(
            "dotnet/core/bench/Typeport.Core.Bench.csproj",
            "<IsPackable>false</IsPackable>",
        );
    let packages = [
        RepositoryFixture::create_package("Typeport.Core", "dotnet/core"),
        RepositoryFixture::create_package("Typeport.Tools", "dotnet/tools"),
    ];
    let request = PublishRequest {
        root: folder.root(),
        registry: "nuget",
        workspace: Path::new("dotnet"),
        packages: vec![
            PublishPackage {
                package: &packages[0],
                file: None,
            },
            PublishPackage {
                package: &packages[1],
                file: Some("/artifacts/Typeport.Tools.1.0.0.nupkg".into()),
            },
        ],
        output: Path::new("/tmp/out"),
        authentication: Some(PublishAuthentication {
            uses_token: true,
            uses_identity: false,
        }),
    };
    let plan = DotnetPublication::create_plan(&request, &[]).unwrap();
    let nupkg = request.output.join("Typeport.Core.1.0.0.nupkg");

    assert_eq!(
        plan.steps
            .iter()
            .flat_map(|step| &step.commands)
            .map(|command| format!("{}: {}", command.describe_folder(), command.format()))
            .collect::<Vec<_>>(),
        [
            "dotnet/core: dotnet pack src/Typeport.Core.csproj -c Release -o /tmp/out",
            &format!(
                ".: dotnet nuget push {} --source https://api.nuget.org/v3/index.json --skip-duplicate --api-key $NUGET_API_KEY",
                nupkg.display()
            ),
            ".: dotnet nuget push /artifacts/Typeport.Tools.1.0.0.nupkg --source https://api.nuget.org/v3/index.json --skip-duplicate --api-key $NUGET_API_KEY",
        ]
    );
}

#[test]
fn should_refuse_a_package_whose_project_packs_another_id_or_several_projects() {
    let folder = DotnetFolder::new()
        .write_project(
            "dotnet/renamed/src/Typeport.Renamed.csproj",
            "<PackageId>Typeport.Other</PackageId>",
        )
        .write_project("dotnet/pair/a/Typeport.A.csproj", "")
        .write_project("dotnet/pair/b/Typeport.B.csproj", "");
    let publish_error = |name: &str, path: &str| {
        let package = RepositoryFixture::create_package(name, path);
        let request = PublishRequest {
            root: folder.root(),
            registry: "nuget",
            workspace: Path::new("dotnet"),
            packages: vec![PublishPackage {
                package: &package,
                file: None,
            }],
            output: Path::new("/tmp/out"),
            authentication: Some(PublishAuthentication {
                uses_token: true,
                uses_identity: false,
            }),
        };

        DotnetPublication::create_plan(&request, &[])
            .unwrap_err()
            .to_string()
    };

    assert_eq!(
        publish_error("Typeport.Renamed", "dotnet/renamed"),
        "Typeport.Renamed: dotnet/renamed/src/Typeport.Renamed.csproj packs the NuGet package Typeport.Other, but the package is named Typeport.Renamed"
    );
    assert_eq!(
        publish_error("pair", "dotnet/pair"),
        "pair has 2 packable projects (dotnet/pair/a/Typeport.A.csproj, dotnet/pair/b/Typeport.B.csproj); reman publishes one NuGet package per package"
    );
}
