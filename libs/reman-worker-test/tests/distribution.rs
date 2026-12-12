use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;

use reman_worker_client::{
    PluginBinary, PluginCache, PluginLock, PluginLockEntry, PluginManifest, PluginState,
    PluginStore,
};

use crate::support::WorkerFixture;
use crate::support::distribution::DistributionFixture;

#[test]
fn should_install_the_locked_binary_and_run_it_as_the_plugin() {
    let fixture = DistributionFixture::new();

    assert_eq!(fixture.update(), ["test 0.1.0"]);

    let report = fixture.install().unwrap();
    let path = fixture
        .cache
        .path()
        .join("plugins")
        .join("test")
        .join("0.1.0")
        .join(PluginStore::host_target())
        .join(DistributionFixture::BINARY);

    assert_eq!(
        report,
        [format!("test 0.1.0: installed {}", path.display())]
    );
    assert_eq!(std::fs::read(&path).unwrap(), fixture.binary);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }

    let in_process = WorkerFixture::describe(&fixture.worker.fixture.repository());
    let worker = WorkerFixture::describe(&fixture.reman().load(fixture.root()).unwrap());

    assert_eq!(worker, in_process);
    assert_eq!(
        fixture.install().unwrap(),
        [format!("test 0.1.0: cached at {}", path.display())]
    );
}

#[test]
fn should_pin_the_manifest_s_binaries_in_the_lock() {
    let fixture = DistributionFixture::new();

    fixture.update();

    let lock = PluginLock::read(fixture.root()).unwrap();
    let plugin = &lock.plugins["test"];

    assert_eq!(plugin.source, fixture.server.url(PluginManifest::FILE_NAME));
    assert_eq!(plugin.version, "0.1.0");
    assert_eq!(
        plugin.binaries[&PluginStore::host_target()],
        PluginBinary {
            url: fixture.server.url("v0.1.0/reman-test-worker"),
            sha256: PluginStore::hash(&fixture.binary),
        }
    );
}

#[test]
fn should_move_the_lock_to_the_release_the_manifest_names_on_update() {
    let fixture = DistributionFixture::new();

    fixture.update();
    fixture.release("0.2.0", &[PluginStore::host_target().as_str()]);

    assert_eq!(fixture.update(), ["test 0.1.0 -> 0.2.0"]);
    assert_eq!(
        PluginLock::read(fixture.root()).unwrap().plugins["test"].version,
        "0.2.0"
    );
}

#[test]
fn should_list_each_plugin_s_state_on_this_platform() {
    let fixture = DistributionFixture::new();
    let states = || {
        fixture
            .store()
            .list(fixture.root(), &fixture.plugins())
            .unwrap()
            .into_iter()
            .map(|status| (status.version, status.state))
            .collect::<Vec<_>>()
    };

    assert_eq!(states(), [(None, PluginState::NoLockEntry)]);

    fixture.update();

    assert_eq!(states(), [(Some("0.1.0".to_owned()), PluginState::Absent)]);

    fixture.install().unwrap();

    assert!(
        matches!(states()[0].1, PluginState::Present(_)),
        "{:?}",
        states()
    );

    let path = fixture.worker.fixture.root().join("reman.toml");
    let text = std::fs::read_to_string(&path).unwrap();

    std::fs::write(&path, text.replace("source = ", "path = ")).unwrap();

    assert_eq!(states(), [(None, PluginState::Local)]);
}

#[test]
fn should_refuse_a_download_whose_sha256_differs_from_the_lock() {
    let fixture = DistributionFixture::new();

    fixture.update();
    fixture.server.serve("v0.1.0/reman-test-worker", b"altered");

    let error = format!("{:#}", fixture.install().err().unwrap());

    assert!(
        error.contains(&format!(
            "has SHA-256 {}, but reman.lock pins {}",
            PluginStore::hash(b"altered"),
            PluginStore::hash(&fixture.binary)
        )),
        "{error}"
    );
    assert!(
        !fixture.cache.path().join("plugins").exists()
            || DistributionFixture::collect_files(&fixture.cache.path().join("plugins")).is_empty(),
        "nothing is installed"
    );
}

#[test]
fn should_name_the_platform_a_release_has_no_binary_for() {
    let fixture = DistributionFixture::new();

    fixture.update();

    let store = PluginStore::with_target(
        PluginCache::new(fixture.cache.path().to_owned()),
        "riscv64gc-unknown-linux-gnu",
    );
    let error = format!(
        "{:#}",
        store
            .install(fixture.root(), &fixture.plugins())
            .err()
            .unwrap()
    );

    assert_eq!(
        error,
        format!(
            "test 0.1.0 has no binary for this platform, riscv64gc-unknown-linux-gnu (it has {})",
            PluginStore::host_target()
        )
    );
}

#[test]
fn should_name_the_command_instead_of_downloading_when_loading() {
    let fixture = DistributionFixture::new();

    assert!(
        fixture
            .load_error()
            .ends_with("reman.lock pins no plugin `test`: run `reman plugins update test`"),
        "{}",
        fixture.load_error()
    );

    fixture.update();

    let requests = fixture.server.requests();

    assert!(
        fixture
            .load_error()
            .ends_with("isn't installed: run `reman plugins install`"),
        "{}",
        fixture.load_error()
    );
    assert_eq!(
        fixture.server.requests(),
        requests,
        "loading downloads nothing"
    );
}

#[test]
fn should_name_the_update_when_the_lock_pins_another_source() {
    let fixture = DistributionFixture::new();
    let mut lock = PluginLock::new();
    let binaries = BTreeMap::new();

    lock.plugins.insert(
        "test".to_owned(),
        PluginLockEntry {
            source: "https://example.com/reman-plugin.json".to_owned(),
            version: "0.1.0".to_owned(),
            binaries,
        },
    );
    std::fs::write(fixture.root().join("reman.lock"), lock.render().unwrap()).unwrap();

    let error = fixture.load_error();

    assert!(
        error.ends_with(&format!(
            "reman.lock pins `test` to https://example.com/reman-plugin.json, but reman.toml names {}: run `reman plugins update test`",
            fixture.server.url(PluginManifest::FILE_NAME)
        )),
        "{error}"
    );
}

#[test]
fn should_refuse_a_cached_binary_that_differs_from_the_lock() {
    let fixture = DistributionFixture::new();

    fixture.update();
    fixture.install().unwrap();

    let path = DistributionFixture::collect_files(fixture.cache.path()).remove(0);

    std::fs::write(&path, b"altered").unwrap();

    assert!(
        fixture
            .load_error()
            .ends_with("doesn't match reman.lock: run `reman plugins install`"),
        "{}",
        fixture.load_error()
    );

    fixture.install().unwrap();

    assert_eq!(std::fs::read(&path).unwrap(), fixture.binary);
}

#[test]
fn should_read_a_rendered_lock_and_manifest_back() {
    let binary = PluginBinary {
        url: "https://example.com/v1.2.0/worker.exe".to_owned(),
        sha256: "ab".repeat(32),
    };
    let manifest = PluginManifest {
        format: PluginManifest::FORMAT,
        name: "typeport".to_owned(),
        version: "1.2.0".to_owned(),
        ecosystems: vec!["schema".to_owned(), "duplex".to_owned()],
        package_managers: Vec::new(),
        binaries: BTreeMap::from([("x86_64-pc-windows-msvc".to_owned(), binary)]),
    };
    let mut lock = PluginLock::new();

    lock.plugins.insert(
        "typeport".to_owned(),
        PluginLockEntry::new("https://example.com/reman-plugin.json", manifest.clone()),
    );

    let text = lock.render().unwrap();

    assert_eq!(PluginLock::parse(&text).unwrap(), lock);
    assert_eq!(
        PluginManifest::parse(&manifest.render().unwrap()).unwrap(),
        manifest
    );
    assert!(
        text.contains("[plugins.typeport.binaries.x86_64-pc-windows-msvc]\nurl = \"https://example.com/v1.2.0/worker.exe\"\n"),
        "{text}"
    );
}

#[test]
fn should_refuse_a_manifest_url_over_http_to_another_host() {
    let error = PluginBinary::check_url("http://example.com/reman-plugin.json")
        .err()
        .unwrap()
        .to_string();

    assert_eq!(
        error,
        "`http://example.com/reman-plugin.json` is not an HTTPS URL; HTTP is for the local host only"
    );
    assert!(PluginBinary::check_url("http://[::1]:8080/a").is_ok());
}

#[test]
fn should_place_the_cache_in_each_platform_s_folder() {
    let find = |os: &str, variables: &[(&str, &str)]| {
        let variables = variables
            .iter()
            .map(|(name, value)| ((*name).to_owned(), OsString::from(value)))
            .collect::<BTreeMap<_, _>>();

        PluginCache::from_environment(os, |name| variables.get(name).cloned())
            .map(|cache| cache.root().to_owned())
    };
    let home = [("HOME", "/home/user")];

    assert_eq!(
        find("macos", &home).unwrap(),
        PathBuf::from("/home/user/Library/Caches/reman")
    );
    assert_eq!(
        find("linux", &home).unwrap(),
        PathBuf::from("/home/user/.cache/reman")
    );
    assert_eq!(
        find(
            "linux",
            &[
                ("HOME", "/home/user"),
                ("XDG_CACHE_HOME", "/var/cache/user")
            ]
        )
        .unwrap(),
        PathBuf::from("/var/cache/user/reman")
    );
    assert_eq!(
        find(
            "linux",
            &[("HOME", "/home/user"), ("XDG_CACHE_HOME", "relative")]
        )
        .unwrap(),
        PathBuf::from("/home/user/.cache/reman"),
        "a relative XDG_CACHE_HOME is ignored"
    );
    assert_eq!(
        find(
            "windows",
            &[("LOCALAPPDATA", r"C:\Users\user\AppData\Local")]
        )
        .unwrap(),
        PathBuf::from(r"C:\Users\user\AppData\Local").join("reman")
    );
    assert_eq!(
        find("windows", &home).err().unwrap().to_string(),
        "LOCALAPPDATA is not set, so reman finds no cache folder"
    );

    let cache = PluginCache::new(PathBuf::from("/cache/reman"));
    let binary = PluginBinary {
        url: "https://example.com/download/v0.1.0/reman-typeport-worker-aarch64-apple-darwin"
            .to_owned(),
        sha256: "00".repeat(32),
    };

    assert_eq!(
        cache
            .binary_path("typeport", "0.1.0", "aarch64-apple-darwin", &binary)
            .unwrap(),
        PathBuf::from(
            "/cache/reman/plugins/typeport/0.1.0/aarch64-apple-darwin/reman-typeport-worker-aarch64-apple-darwin"
        )
    );
}

#[test]
fn should_refuse_a_plugin_with_both_a_path_and_a_source() {
    let fixture = DistributionFixture::new();
    let path = fixture.root().join("reman.toml");
    let text = std::fs::read_to_string(&path).unwrap();

    std::fs::write(
        &path,
        text.replace("source = ", "path = \"worker\"\nsource = "),
    )
    .unwrap();

    assert!(
        fixture
            .load_error()
            .ends_with("[plugins.test]: `path` and `source` exclude each other"),
        "{}",
        fixture.load_error()
    );
}
