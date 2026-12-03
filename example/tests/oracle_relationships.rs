//! The oracle's relationship writes and nested routes cassettes: see `oracle/README.md`.

mod oracle;

use oracle::cassette;

cassette!(relationship_writes);
cassette!(relationship_nested);
cassette!(related_many);
