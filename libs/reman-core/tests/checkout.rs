use std::path::PathBuf;

use reman_test_support::RepositoryFixture;

#[test]
fn should_read_the_bytes_of_a_binary_file_at_a_commit() {
    let fixture = RepositoryFixture::new();
    let contents = vec![0x54, 0x00, 0xdb, 0xff];

    std::fs::write(fixture.root().join("data.bin"), &contents).unwrap();
    fixture.commit();
    std::fs::remove_file(fixture.root().join("data.bin")).unwrap();

    let files = fixture
        .repository()
        .open_checkout()
        .unwrap()
        .read_file_contents(
            "HEAD",
            &[PathBuf::from("data.bin"), PathBuf::from("absent.bin")],
        )
        .unwrap();

    assert_eq!(files, [Some(contents), None]);
}
