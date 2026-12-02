//! The two machines of the page wired together, as `docs/rust-rewrite/api/ui-live.md` shows.
//!
//! Each machine is replayed against the old page on its own (`vectors_ui_live.rs`,
//! `vectors_ui_board.rs`). This test checks the join: the reads that `LiveSync` asks for reach the
//! board, and what the board learns from a read goes back as `ReadDone` and `SnapshotLoaded`. It
//! is the wrapper of the page in miniature, with the timers and the requests played by hand.

use aiia_types::TasksResponse;
use aiia_ui_core::board::{self, Board, BoardConfig, PageFacts, ReadResult, StorageFacts, Timer};
use aiia_ui_core::live::{
    self, ChannelSupport, LiveConfig, LiveSync, PageEvent, ReadReason, TimerKind,
};
use serde_json::json;

struct Page {
    live: LiveSync,
    board: Board,
    /// The effects of `LiveSync` that the page itself carries out.
    live_effects: Vec<live::Effect>,
    /// The effects of `Board` that the page itself carries out.
    board_effects: Vec<board::Effect>,
}

impl Page {
    fn new(hidden: bool) -> Self {
        Self {
            live: LiveSync::new(LiveConfig {
                client_id: "tab-a".to_owned(),
                hidden,
                event_source: false,
                channel: ChannelSupport::None,
            }),
            board: Board::new(BoardConfig {
                hidden,
                deep_link: String::new(),
            }),
            live_effects: Vec::new(),
            board_effects: Vec::new(),
        }
    }

    fn on_live(&mut self, now_ms: i64, input: live::Input, random: f64) {
        for effect in self.live.handle(now_ms, input) {
            match effect {
                live::Effect::ReadTasks { reason } => {
                    self.on_board(now_ms, board::Input::ReadTasks { reason }, random);
                }
                live::Effect::AbortRead => self.on_board(now_ms, board::Input::AbortRead, random),
                other => self.live_effects.push(other),
            }
        }
    }

    fn on_board(&mut self, now_ms: i64, input: board::Input, random: f64) {
        for effect in self.board.handle(now_ms, input) {
            match effect {
                board::Effect::ReadFinished { reason, ok } => self.on_live(
                    now_ms,
                    live::Input::ReadDone {
                        reason,
                        ok,
                        random: Some(random),
                    },
                    random,
                ),
                board::Effect::SnapshotLoaded => {
                    self.on_live(now_ms, live::Input::SnapshotLoaded, random);
                }
                other => self.board_effects.push(other),
            }
        }
    }

    /// The ticket of the request that the board asked for last.
    fn last_ticket(&self) -> u64 {
        self.board_effects
            .iter()
            .rev()
            .find_map(|effect| match effect {
                board::Effect::FetchTasks { ticket } => Some(*ticket),
                _ => None,
            })
            .expect("the board asked for a request")
    }

    fn take_live_effects(&mut self) -> Vec<live::Effect> {
        std::mem::take(&mut self.live_effects)
    }
}

fn one_task_answer() -> ReadResult {
    let body: TasksResponse = serde_json::from_value(json!({
        "success": true,
        "tasks": [{
            "task_id": "t1",
            "status": "active",
            "prompt": "Which one?",
            "auto_resubmit_timeout": 240,
            "remaining_time": 200,
            "deadline": 1000.0
        }],
        "server_time": 800.0
    }))
    .expect("a list of one task");
    ReadResult::Body {
        body,
        page: PageFacts {
            showing_no_content: true,
            showing_content: false,
        },
        storage: StorageFacts::default(),
    }
}

fn poll_delay(effects: &[live::Effect]) -> Option<u64> {
    effects.iter().rev().find_map(|effect| match effect {
        live::Effect::SetTimer {
            timer: TimerKind::Poll,
            delay_ms,
            ..
        } => Some(*delay_ms),
        _ => None,
    })
}

#[test]
fn a_poll_goes_round_through_both_machines() {
    let mut page = Page::new(false);

    page.on_live(0, live::Input::StartPolling, 0.0);
    let started = page.take_live_effects();
    assert_eq!(poll_delay(&started), Some(0), "the first poll is at once");
    for event in [
        PageEvent::VisibilityChange,
        PageEvent::BeforeUnload,
        PageEvent::Online,
        PageEvent::PageShow,
    ] {
        assert!(
            started.contains(&live::Effect::Listen { event }),
            "{event:?}"
        );
    }

    // The poll timer fires: the machine asks for a read and the board turns it into a request.
    page.on_live(
        0,
        live::Input::Timer {
            timer: TimerKind::Poll,
        },
        0.0,
    );
    let ticket = page.last_ticket();

    // The server answers with one task. The board applies it, and the live link learns of both
    // the good read and the first snapshot.
    page.on_board(
        20,
        board::Input::ReadAnswered {
            ticket,
            result: one_task_answer(),
        },
        0.5,
    );
    assert_eq!(page.board.tasks().len(), 1);
    assert_eq!(page.board.active_task_id(), Some("t1"));
    assert!(page.live.state().snapshot_loaded);
    assert!(page.board_effects.contains(&board::Effect::ServiceAnswered));
    assert!(page.board_effects.contains(&board::Effect::ShowContentPage));
    assert!(page.board_effects.contains(&board::Effect::SetTimer {
        timer: Timer::Ticker,
        delay_ms: 1000,
        repeat: true,
    }));
    assert_eq!(
        poll_delay(&page.take_live_effects()),
        Some(2000),
        "a good read without a stream goes back to the base delay"
    );

    // The next poll fails. The delay grows by 1.7 and the jitter is a tenth of it times `random`.
    page.on_live(
        2020,
        live::Input::Timer {
            timer: TimerKind::Poll,
        },
        0.0,
    );
    let ticket = page.last_ticket();
    page.on_board(
        2030,
        board::Input::ReadAnswered {
            ticket,
            result: ReadResult::Failed,
        },
        0.0,
    );
    assert_eq!(poll_delay(&page.take_live_effects()), Some(3400));
}

#[test]
fn a_hidden_page_asks_for_no_request_until_the_stream_does() {
    let mut page = Page::new(true);
    page.on_board(0, board::Input::Visibility { hidden: true }, 0.0);

    page.on_board(
        10,
        board::Input::ReadTasks {
            reason: ReadReason::Manual,
        },
        0.0,
    );
    assert!(
        !page
            .board_effects
            .iter()
            .any(|effect| matches!(effect, board::Effect::FetchTasks { .. })),
        "a manual read waits for the page to be shown"
    );

    page.on_board(
        20,
        board::Input::ReadTasks {
            reason: ReadReason::Sse,
        },
        0.0,
    );
    assert!(
        page.board_effects
            .iter()
            .any(|effect| matches!(effect, board::Effect::FetchTasks { .. })),
        "a read that the stream asked for goes on"
    );
}
