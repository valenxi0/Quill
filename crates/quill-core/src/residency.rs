//! When the models give their memory back, and when they return. They stay
//! loaded between dictations, because loading takes seconds.

use std::time::Duration;

/// Without a dictation for this long, the models make room for other apps.
pub const IDLE: Duration = Duration::from_secs(10 * 60);

/// Memory left on the PC and on its graphics card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    /// Another app is about to run out.
    Short,
    Enough,
    /// The models fit again, with some to spare. Well above `Short`, so
    /// loading them doesn't put them straight back out.
    Plenty,
}

impl Room {
    pub fn of(free: u64, short: u64, plenty: u64) -> Self {
        match free {
            f if f < short => Self::Short,
            f if f < plenty => Self::Enough,
            _ => Self::Plenty,
        }
    }

    pub fn tighter(self, other: Self) -> Self {
        match (self, other) {
            (Self::Short, _) | (_, Self::Short) => Self::Short,
            (Self::Enough, _) | (_, Self::Enough) => Self::Enough,
            _ => Self::Plenty,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Moment {
    /// Quill is on.
    pub on: bool,
    pub loaded: bool,
    /// `Step::PutAway` was the last step taken.
    pub put_away: bool,
    /// The PC slept or its graphics driver changed since the models loaded.
    pub stale: bool,
    pub idle: Duration,
    pub room: Room,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Stay,
    PutAway,
    Load,
    Reload,
}

pub fn next(m: &Moment) -> Step {
    if m.loaded {
        return match m {
            Moment { on: false, .. } => Step::PutAway,
            Moment { stale: true, .. } => Step::Reload,
            Moment { room: Room::Short, idle, .. } if *idle >= IDLE => Step::PutAway,
            _ => Step::Stay,
        };
    }
    if m.put_away && m.on && m.room == Room::Plenty {
        return Step::Load;
    }
    Step::Stay
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOADED: Moment = Moment { on: true, loaded: true, put_away: false, stale: false, idle: Duration::ZERO, room: Room::Plenty };
    const AWAY: Moment = Moment { loaded: false, put_away: true, ..LOADED };
    const HOURS: Duration = Duration::from_secs(5 * 60 * 60);

    #[test]
    fn models_stay_loaded_however_long_ago_the_last_dictation_was() {
        assert_eq!(next(&Moment { idle: HOURS, ..LOADED }), Step::Stay);
        assert_eq!(next(&Moment { idle: HOURS, room: Room::Enough, ..LOADED }), Step::Stay);
    }

    #[test]
    fn they_make_room_for_a_game_unless_you_are_dictating_into_it() {
        let game = Moment { room: Room::Short, ..LOADED };
        assert_eq!(next(&Moment { idle: IDLE - Duration::from_secs(1), ..game }), Step::Stay);
        assert_eq!(next(&Moment { idle: IDLE, ..game }), Step::PutAway);
    }

    #[test]
    fn they_return_once_the_game_is_closed() {
        assert_eq!(next(&Moment { room: Room::Short, ..AWAY }), Step::Stay);
        assert_eq!(next(&Moment { room: Room::Enough, ..AWAY }), Step::Stay);
        assert_eq!(next(&AWAY), Step::Load);
        // Never loaded, still downloading, or failed to load.
        assert_eq!(next(&Moment { put_away: false, ..AWAY }), Step::Stay);
    }

    #[test]
    fn turning_quill_off_frees_the_memory_and_on_brings_them_back() {
        assert_eq!(next(&Moment { on: false, ..LOADED }), Step::PutAway);
        assert_eq!(next(&Moment { on: false, ..AWAY }), Step::Stay);
        assert_eq!(next(&AWAY), Step::Load);
    }

    #[test]
    fn they_load_afresh_after_sleep_or_a_driver_update() {
        assert_eq!(next(&Moment { stale: true, ..LOADED }), Step::Reload);
        assert_eq!(next(&Moment { stale: true, on: false, ..LOADED }), Step::PutAway);
    }

    #[test]
    fn the_tightest_memory_decides() {
        assert_eq!(Room::of(5, 10, 20), Room::Short);
        assert_eq!(Room::of(10, 10, 20), Room::Enough);
        assert_eq!(Room::of(20, 10, 20), Room::Plenty);
        assert_eq!(Room::Plenty.tighter(Room::Short), Room::Short);
        assert_eq!(Room::Enough.tighter(Room::Plenty), Room::Enough);
    }
}
