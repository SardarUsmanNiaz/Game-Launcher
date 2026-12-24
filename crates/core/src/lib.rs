//! Everything Marquee knows how to do, with no user interface attached.

pub mod art;
pub mod db;
pub mod deals;
pub mod detect;
pub mod disk;
pub mod draw;
pub mod icon;
pub mod knowledge;
pub mod launch;
pub mod library;
pub mod meta;
pub mod names;
pub mod net;
pub mod pe;
pub mod recap;
pub mod remote;
pub mod saves;
pub mod scan;
pub mod storage;
pub mod time;
pub mod vdf;
pub mod watch;

pub use marquee_sys as sys;
