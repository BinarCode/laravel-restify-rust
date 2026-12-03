//! The oracle's file and image fields cassette: see `oracle/README.md`.
//!
//! The `public` disk is faked first, so the uploads go to a temporary folder that is removed when
//! the test ends.

mod oracle;

#[laravel::test(app = oracle::app)]
async fn files(app: laravel::Application) -> laravel::Result<()> {
    let _disk = laravel::storage::fake("public")?;

    oracle::replay(&app, "files").await
}
