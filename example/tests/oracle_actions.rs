//! The oracle's W5 Actions and getters cassettes: see `oracle/README.md`.

mod oracle;

use oracle::cassette;

cassette!(actions);
cassette!(getters);
