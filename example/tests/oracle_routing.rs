//! The oracle's P2-D cassettes: per-repository routing. See `oracle/README.md`.

mod oracle;

use oracle::cassette;

cassette!(routing);

cassette!(http_methods);
