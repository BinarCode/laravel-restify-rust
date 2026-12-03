//! The oracle's W4 Relationships cassettes: see `oracle/README.md`.

mod oracle;

use oracle::cassette;

cassette!(related_plain);
cassette!(related_through);
cassette!(related_nested);
cassette!(related_columns);
cassette!(related_per_page);
