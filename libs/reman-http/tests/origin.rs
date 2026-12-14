use reman_http::Origin;

#[test]
fn should_reduce_a_url_to_its_origin() {
    let origins = [
        "https://API.github.com/repos/o/n?x=1",
        "https://crates.io:443/api",
        "http://127.0.0.1:8080/catalog.json",
        "http://[::1]:80/",
    ]
    .map(|url| Origin::parse(url).unwrap().as_str().to_owned());

    assert_eq!(
        origins,
        [
            "https://api.github.com",
            "https://crates.io",
            "http://127.0.0.1:8080",
            "http://[::1]"
        ]
    );
}

#[test]
fn should_refuse_plain_http_beyond_the_local_host() {
    let error = Origin::parse("http://example.com/x")
        .unwrap_err()
        .to_string();

    assert_eq!(
        error,
        "`http://example.com/x` is not HTTPS; HTTP is for the local host only"
    );
    assert!(Origin::parse("https://user@example.com/").is_err());
}
