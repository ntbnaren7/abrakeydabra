//! Everything that does not touch an operating system: key codes, routing
//! decisions, the wire protocol and encryption. Keeping it OS-free means all
//! of it can be tested on any machine, without permissions or a second laptop.

pub mod apply;
pub mod geometry;
pub mod keys;
pub mod protocol;
pub mod router;
pub mod secure;
pub mod session;
