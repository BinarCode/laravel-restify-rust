//! The oracle's W3 writes and bulk cassettes: see `oracle/README.md`.

mod oracle;

use oracle::cassette;

cassette!(writes);
cassette!(validation);
cassette!(field_gates);
cassette!(bulk);
