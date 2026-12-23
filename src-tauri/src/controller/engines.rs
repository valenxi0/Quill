use std::sync::Arc;
use std::time::{Duration, Instant};

use quill_core::residency::{next, Moment, Step};

use super::Controller;
use crate::platform::memory::Memory;

const LOOK_EVERY: Duration = Duration::from_secs(15);
const SLEPT: Duration = Duration::from_secs(60);

impl Controller {
    pub fn spawn_model_keeper(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || {
            let mut memory = Memory::watch();
            let mut put_away = false;
            let mut slept_or_driver_changed = false;
            loop {
                let asleep_since = Instant::now();
                std::thread::sleep(LOOK_EVERY);
                slept_or_driver_changed |= asleep_since.elapsed() > SLEPT;
                slept_or_driver_changed |= memory.card_changed();
                let (on, engine) = me.stores.settings.read(|s| (s.enabled, s.voice_dictation.engine));
                if me.phase().is_busy() || me.engines.is_loading(engine) {
                    continue;
                }
                let loaded = me.engines.any_loaded();
                let step = next(&Moment { on, loaded, put_away, slept_or_driver_changed, idle: me.engines.idle(), room: memory.room() });
                if step != Step::Stay {
                    log::info!("models: {step:?}");
                }
                if matches!(step, Step::PutAway | Step::Reload) {
                    me.engines.unload_all();
                    me.shell.state_changed();
                }
                if matches!(step, Step::Load | Step::Reload) {
                    me.warm_selected();
                }
                put_away = step == Step::PutAway || (put_away && !loaded && step == Step::Stay);
                slept_or_driver_changed = false;
            }
        });
    }

    /// Settings → "Load Engine", and the warm-up after a download.
    pub fn warm_selected(self: &Arc<Self>) {
        let (engine, hotwords) = self.stores.settings.read(|s| (s.voice_dictation.engine, s.voice_dictation.wants_hotwords()));
        self.engines.set_hotwords(hotwords);
        if !self.models.missing(engine).is_empty() {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            *me.warm_error.lock() = None;
            me.shell.state_changed();
            let result = me.engines.warm(engine);
            *me.warm_error.lock() = result.err();
            me.shell.state_changed();
        });
    }
}
