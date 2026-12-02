//! Replays the mDNS vectors, recorded from the Python code itself:
//! `mdns_utils` (the rules), `mdns_watch` (the loop) and `mdns_lifecycle` (publishing).

mod lifecycle_replay;
mod support;
mod utils_replay;
mod watch_replay;
