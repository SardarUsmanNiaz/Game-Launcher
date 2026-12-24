//! Play sessions as plain logic: what started, what ended, how long it was in front.
//! No Windows calls here, so every awkward case can be tested.

/// A launcher often exits seconds before the real game appears. Wait this long
/// before calling a session over; longer when it has only just begun.
pub const HANDOFF: i64 = 12;
pub const EARLY_HANDOFF: i64 = 60;
/// How long a launched game may take to show up (updates, sign-ins, slow disks).
pub const PATIENCE: i64 = 240;
/// Shorter than this is a failed start, not a play session.
pub const TOO_SHORT: i64 = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub game: String,
    pub started: i64,
    pub last_seen: i64,
    pub active: i64,
    /// Processes of this game still running.
    pub pids: Vec<u32>,
    pub focused: bool,
    counted_to: i64,
    /// Bring the app back when it ends.
    pub reopen: bool,
}

impl Session {
    pub fn total(&self) -> i64 {
        (self.last_seen - self.started).max(0)
    }
    fn count(&mut self, now: i64) {
        if self.focused {
            self.active += (now - self.counted_to).max(0);
        }
        self.counted_to = now;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub game: String,
    pub since: i64,
    pub reopen: bool,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    Ended(Session),
    /// The game was asked to start but never appeared.
    NeverStarted(Pending),
}

#[derive(Default)]
pub struct Tracker {
    pub sessions: Vec<Session>,
    pub pending: Vec<Pending>,
}

impl Tracker {
    pub fn expect(&mut self, game: &str, reopen: bool, now: i64) {
        self.pending.retain(|p| p.game != game);
        match self.sessions.iter_mut().find(|s| s.game == game) {
            Some(s) => s.reopen |= reopen,
            None => self.pending.push(Pending { game: game.into(), since: now, reopen }),
        }
    }

    /// A process belonging to `game` is running. Returns true if this began a session.
    pub fn seen(&mut self, game: &str, pid: u32, now: i64) -> bool {
        if let Some(s) = self.sessions.iter_mut().find(|s| s.game == game) {
            if !s.pids.contains(&pid) {
                s.pids.push(pid);
            }
            s.last_seen = now;
            return false;
        }
        let asked = self.pending.iter().position(|p| p.game == game).map(|i| self.pending.remove(i));
        self.sessions.push(Session {
            game: game.into(), started: now, last_seen: now, active: 0, pids: vec![pid], focused: false, counted_to: now,
            reopen: asked.is_some_and(|p| p.reopen),
        });
        true
    }

    pub fn exited(&mut self, pid: u32, now: i64) {
        for s in &mut self.sessions {
            if let Some(i) = s.pids.iter().position(|p| *p == pid) {
                s.count(now);
                s.pids.remove(i);
                s.last_seen = now;
                if s.pids.is_empty() {
                    s.focused = false;
                }
            }
        }
    }

    /// The window in front changed to one owned by `pid`.
    pub fn foreground(&mut self, pid: u32, now: i64) {
        for s in &mut self.sessions {
            s.count(now);
            s.focused = s.pids.contains(&pid);
        }
    }

    pub fn tick(&mut self, now: i64) -> Vec<Event> {
        let mut out = Vec::new();
        for s in &mut self.sessions {
            if !s.pids.is_empty() {
                s.count(now);
                s.last_seen = now;
            }
        }
        let mut i = 0;
        while i < self.sessions.len() {
            let s = &self.sessions[i];
            let wait = if s.total() < 180 { EARLY_HANDOFF } else { HANDOFF };
            // A quick quit after real play shouldn't keep anyone waiting.
            let wait = if s.active > 45 { HANDOFF.min(6) } else { wait };
            if s.pids.is_empty() && now - s.last_seen >= wait {
                out.push(Event::Ended(self.sessions.remove(i)));
            } else {
                i += 1;
            }
        }
        while let Some(i) = self.pending.iter().position(|p| now - p.since >= PATIENCE) {
            out.push(Event::NeverStarted(self.pending.remove(i)));
        }
        out
    }

    /// Something could change without a Windows event telling us, so keep looking.
    pub fn needs_polling(&self) -> bool {
        !self.pending.is_empty() || self.sessions.iter().any(|s| s.pids.is_empty())
    }
}

/// Helper programs that outlive the game and would keep a session open forever.
pub fn is_helper(exe: &str) -> bool {
    let n = exe.to_lowercase();
    ["crash", "report", "service", "webhelper", "unins", "updater", "anticheat", "battleye", "beservice", "eadesktop", "cefprocess", "subprocess", "setup"]
        .iter()
        .any(|k| n.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launcher_handing_over_to_the_game_is_one_session() {
        let mut t = Tracker::default();
        t.expect("g", true, 0);
        assert!(t.seen("g", 1, 5));
        t.exited(1, 15);
        assert!(t.tick(30).is_empty());
        assert!(!t.seen("g", 2, 40));
        t.foreground(2, 40);
        t.exited(2, 640);
        assert!(t.tick(642).is_empty());
        let [Event::Ended(s)] = &t.tick(660)[..] else { panic!() };
        assert_eq!((s.started, s.total(), s.active, s.reopen), (5, 635, 600, true));
    }

    #[test]
    fn time_in_other_windows_is_not_active_time() {
        let mut t = Tracker::default();
        t.seen("g", 7, 0);
        t.foreground(7, 0);
        t.foreground(99, 100);
        t.foreground(7, 400);
        t.exited(7, 500);
        let [Event::Ended(s)] = &t.tick(600)[..] else { panic!() };
        assert_eq!((s.total(), s.active), (500, 200));
    }

    #[test]
    fn a_game_that_never_appears_is_reported() {
        let mut t = Tracker::default();
        t.expect("g", true, 0);
        assert!(t.needs_polling());
        assert!(t.tick(PATIENCE - 1).is_empty());
        assert!(matches!(&t.tick(PATIENCE)[..], [Event::NeverStarted(p)] if p.game == "g"));
        assert!(!t.needs_polling());
    }

    #[test]
    fn quitting_after_real_play_comes_back_fast() {
        let mut t = Tracker::default();
        t.seen("g", 1, 0);
        t.foreground(1, 0);
        t.exited(1, 60);
        assert_eq!(t.tick(66).len(), 1);
    }

    #[test]
    fn two_games_at_once_are_two_sessions() {
        let mut t = Tracker::default();
        t.seen("a", 1, 0);
        t.seen("b", 2, 10);
        t.exited(1, 300);
        assert_eq!(t.tick(320).len(), 1);
        assert_eq!(t.sessions[0].game, "b");
        assert!(!t.needs_polling());
    }

    #[test]
    fn crash_handlers_do_not_count_as_the_game() {
        assert!(is_helper("UnityCrashHandler64.exe") && is_helper("EAAntiCheat.GameServiceLauncher.exe"));
        assert!(!is_helper("eldenring.exe"));
    }
}
