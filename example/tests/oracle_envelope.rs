//! The oracle's W2 Envelope and authorization cassettes: see `oracle/README.md`.

mod oracle;

use laravel::Application;
use oracle::cassette;

cassette!(envelope);
cassette!(fields_visibility);
cassette!(policies);
cassette!(wire_formats);

/// Laravel's `405` text lists the route's methods. The framework only puts them in the `Allow` header, which it
/// adds after its error hooks run, so Restify can't write that text without matching routes itself.
#[laravel::test(app = oracle::app)]
async fn errors(app: Application) -> laravel::Result<()> {
    oracle::replay_except(
        &app,
        "errors",
        &[(
            "method-not-allowed-on-index",
            "/body/message",
            "Owner's decision: the framework answers `Method Not Allowed`, PHP lists the supported methods",
        )],
    )
    .await
}
