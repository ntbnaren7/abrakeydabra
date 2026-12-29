//! What the two machines say to each other.

use crate::keys::Usage;
use serde::{Deserialize, Serialize};

/// Raise this whenever `Message` changes in a way old builds cannot read.
pub const VERSION: u16 = 1;
pub const DEFAULT_PORT: u16 = 47810;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Os {
    Mac,
    Windows,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Message {
    /// First message each way.
    Hello {
        version: u16,
        os: Os,
        name: String,
    },
    /// "My keyboard and pointer now go to you."
    Enter,
    /// "They no longer do." The receiver lets go of everything.
    Leave,
    /// *All* keys held right now, not a single press or release. A receiver
    /// that somehow got out of step is corrected by the next message.
    Keys(Vec<Usage>),
    /// All pointer buttons held right now; bit 0 left, 1 right, 2 middle, 3 back, 4 forward.
    Buttons(u8),
    /// Relative movement in points: pixels divided by the display scaling.
    Motion {
        dx: f32,
        dy: f32,
    },
    /// Wheel movement in 1/120ths of a notch, the unit Windows uses. +y is up, +x is right.
    Scroll {
        dx: f32,
        dy: f32,
    },
    /// Carries the sender's clock, which comes back in `Pong` to time the trip.
    Ping(u64),
    Pong(u64),
    /// "The person here removed you." The receiver removes the sender too, or it
    /// would keep calling a computer that no longer answers.
    Forget,
}

/// What is said while two machines get to know each other, once both have
/// worked out the same number.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PairMessage {
    Hello {
        version: u16,
        os: Os,
        name: String,
        /// The person here clicked "Connect".
        asking: bool,
    },
    /// The person here has compared the numbers and agrees. Sent by both.
    Allow,
    Refuse,
    /// Not taking requests right now.
    Busy,
}

/// Merge neighbouring movements. If the network stalls for a moment, a hundred
/// small moves queue up; the other side only needs their sum. Only *adjacent*
/// ones merge, so a click never slides to the wrong side of a move.
pub fn coalesce(queue: Vec<Message>) -> Vec<Message> {
    let mut out: Vec<Message> = Vec::with_capacity(queue.len());
    for msg in queue {
        match (out.last_mut(), &msg) {
            (Some(Message::Motion { dx, dy }), Message::Motion { dx: x, dy: y })
            | (Some(Message::Scroll { dx, dy }), Message::Scroll { dx: x, dy: y }) => {
                *dx += x;
                *dy += y;
            }
            _ => out.push(msg),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesce_keeps_order_around_clicks() {
        let mv = |dx| Message::Motion { dx, dy: 1.0 };
        let got = coalesce(vec![mv(1.0), mv(2.0), Message::Buttons(1), mv(4.0), mv(8.0)]);
        assert_eq!(
            got,
            vec![Message::Motion { dx: 3.0, dy: 2.0 }, Message::Buttons(1), Message::Motion { dx: 12.0, dy: 2.0 },]
        );
    }
}
