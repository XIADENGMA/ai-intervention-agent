//! The desktop channel names Terminal as the sender of its banners on macOS (round 18).
//!
//! Without a name, `notify-rust` sends the banner as Finder, and `usernoted` turns it down:
//! "Legacy client com.apple.finder connecting to modern client". `show` still returns `Ok`, so the
//! channel logged "system notification shown" for a banner that nobody saw. These tests send no
//! banner, because that would make the Mac of a developer ask for the permission of Terminal. They
//! check the name that the product gives, that the library gets that name, what the product says
//! when the library refuses it, and that this system takes it. That `show` makes this call before
//! it sends is checked in `gap_notify_system_macos_show.rs` (round 19). The effect on the real
//! notification service is in the records of round 18, taken from the unified log of a Mac.
//!
//! The library takes one name for the whole process. Only the last test here uses the real
//! library, and it asks the library by hand only after the product has returned. The other tests
//! pass a call of their own to the product and leave the library alone, so none of them can take
//! the name from the product's call.
#![cfg(target_os = "macos")]

use ai_intervention_agent::notify::providers::system::{
    MACOS_SENDER, name_the_macos_sender, name_the_macos_sender_through,
};
use notify_rust::error::{ApplicationError, MacOsError};

#[test]
fn terminal_is_the_sender() {
    assert_eq!(MACOS_SENDER, "com.apple.Terminal");
}

/// The name reaches the call that the product makes, whatever call that is.
#[test]
fn the_library_gets_the_name_of_the_sender() {
    let mut asked = None;
    let result = name_the_macos_sender_through(|name| {
        asked = Some(name.to_owned());
        Ok(())
    });
    assert_eq!(result, Ok(()));
    assert_eq!(asked.as_deref(), Some(MACOS_SENDER));
}

/// A refusal comes back as one sentence about the sender and one about the library, in that
/// order. The text of the library ends with "using default", and this program uses no default:
/// it sends no banner. So the library's words follow a label that says whose they are.
#[test]
fn a_refusal_is_told_with_the_words_of_the_library_marked_as_its_own() {
    let refusal =
        || MacOsError::Application(ApplicationError::CouldNotSet(MACOS_SENDER.to_owned()));
    let library_words = refusal().to_string();
    let result = name_the_macos_sender_through(|_| Err(refusal()));
    assert_eq!(
        result,
        Err(format!(
            "macOS did not take {MACOS_SENDER} as the sender of the banner, so no banner is \
             sent. The library says: {library_words}"
        ))
    );
}

/// The call that the product makes with the real library: it works, a second call gives the same
/// answer, and the library has really been asked. The library takes one name per process, so a
/// call by hand after the product's finds the name taken. If the product had not called the
/// library, the call by hand would be the first, and it would succeed.
#[test]
fn the_sender_is_taken_on_the_first_call_and_the_answer_holds_on_the_next() {
    assert_eq!(name_the_macos_sender(), Ok(()));
    assert_eq!(name_the_macos_sender(), Ok(()));
    let by_hand = notify_rust::set_application(MACOS_SENDER);
    assert!(
        matches!(
            by_hand,
            Err(MacOsError::Application(ApplicationError::AlreadySet(_)))
        ),
        "the library was not asked to name the sender: {by_hand:?}"
    );
}
