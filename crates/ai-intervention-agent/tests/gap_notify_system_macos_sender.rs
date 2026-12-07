//! The desktop channel names Terminal as the sender of its banners on macOS (round 18).
//!
//! Without a name, `notify-rust` sends the banner as Finder, and `usernoted` turns it down:
//! "Legacy client com.apple.finder connecting to modern client". `show` still returns `Ok`, so the
//! channel logged "system notification shown" for a banner that nobody saw. This test sends no
//! banner, because that would make the Mac of a developer ask for the permission of Terminal. It
//! checks the name that the product gives and that this system takes it. That `show` makes this
//! call before it sends is checked in `gap_notify_system_macos_show.rs` (round 19). The effect on
//! the real notification service is in the records of round 18, taken from the unified log of a
//! Mac.
#![cfg(target_os = "macos")]

use ai_intervention_agent::notify::providers::system::{MACOS_SENDER, name_the_macos_sender};

#[test]
fn terminal_is_the_sender() {
    assert_eq!(MACOS_SENDER, "com.apple.Terminal");
}

#[test]
fn the_sender_is_taken_on_the_first_call_and_the_answer_holds_on_the_next() {
    assert_eq!(name_the_macos_sender(), Ok(()));
    assert_eq!(name_the_macos_sender(), Ok(()));
}
