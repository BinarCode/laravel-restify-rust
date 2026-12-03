//! The repository's README.md shows the example of the crate's README, which is the copy compiled
//! as a doctest. This test keeps the two the same.

/// The code of the first ```rust block of a Markdown file.
fn first_rust_block(markdown: &str) -> &str {
    let start = markdown.find("```rust\n").expect("the README has a ```rust block") + "```rust\n".len();
    let end = start + markdown[start..].find("```").expect("the ```rust block ends");
    &markdown[start..end]
}

#[test]
fn the_repository_readme_shows_the_crate_readme_example() {
    let repository = include_str!("../../README.md");
    let krate = include_str!("../../restify/README.md");

    assert_eq!(
        first_rust_block(repository),
        first_rust_block(krate),
        "README.md's example differs from restify/README.md's, which is compiled as a doctest. Copy restify/README.md's \
         example over it."
    );
}
