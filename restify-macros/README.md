# laravel-restify-macros

The derive macro of [`laravel-restify`](https://github.com/BinarCode/laravel-restify-rust): `#[derive(Schema)]`, which turns an input struct, its doc comments and its `#[validate(..)]` rules into the JSON Schema that AI agents read.

Don't add this crate yourself. `laravel-restify` re-exports the macro as `restify::Schema`, and only works with the version of this crate it names.

MIT licence.
