//! The list of `init` functions that start the page, in the order that they run.
//!
//! Each slice adds one line of its own and changes nothing else in this file. Put the line where
//! the comment of the slice stands, so that two slices never edit the same line. A slice that
//! needs a seam of an earlier one asks the context for it when it runs a handler, not in `init`,
//! so the order below matters only for start-up work that touches the page.
//!
//! ```text
//! Init { name: "live", run: crate::tasks_sync::init },
//! ```

use crate::boot::Init;
use crate::foundation;
use crate::tabs;

pub const INITS: &[Init] = &[
    Init {
        name: "foundation",
        run: foundation::init,
    },
    // S2 live updates
    Init {
        name: "live",
        run: crate::tasks_sync::init,
    },
    // S3 tabs and composer parking
    Init {
        name: "tabs",
        run: tabs::init,
    },
    // S4 countdown, submit and shortcuts
    Init {
        name: "submit",
        run: crate::submit::init,
    },
    // S5 composer widgets
    Init {
        name: "composer-widgets",
        run: crate::composer_widgets::init,
    },
    // S6 images
    Init {
        name: "images",
        run: crate::images::init,
    },
    // S7 rendering and task details
    Init {
        name: "description",
        run: crate::description::init,
    },
    // S8 notifications and iOS hint
    Init {
        name: "notifications",
        run: crate::notifications::init,
    },
    // S9 settings dialog
    Init {
        name: "settings",
        run: crate::settings::init,
    },
    // S10 theme, Lottie, tri-state, help
    Init {
        name: "theme",
        run: crate::theme::init,
    },
    Init {
        name: "tri-state",
        run: crate::tri_state::init,
    },
    Init {
        name: "shortcut-help",
        run: crate::shortcut_help::init,
    },
    Init {
        name: "animations",
        run: crate::animations::init,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foundation_runs_first_and_every_name_is_unique() {
        assert_eq!(INITS[0].name, "foundation");
        let mut names: Vec<&str> = INITS.iter().map(|init| init.name).collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }
}
