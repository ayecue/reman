use super::Fixture;

pub fn create_upload_diamond() -> Fixture {
    let fixture = Fixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!("{}\n[languages.rust]\npublish = true\n", Fixture::ROOT_FILE),
        )
        .write_diamond();
    fixture
        .write_file(
            "rs/right/Cargo.toml",
            "[package]\nname = \"right\"\nversion = \"0.1.0\"\npublish = false\n\n[dependencies]\ncore = { path = \"../core\" }\n",
        )
        .write_release_record()
        .commit();

    fixture
}
