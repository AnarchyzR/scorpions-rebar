//! Runs all switches with the real NVIDIA driver as if it were one from 616.56 on, where the newer
//! switch is set as well: a setting the driver's published functions refuse (issue 3). It never
//! saves, so nothing lasts, and it needs no administrator.

use games::driver::Nvidia;
use games::store::Store;
use games::switch::{Driver, LEVELS, Level, NEWER, NEWER_FROM, Value, set, state, undo};

/// The real driver in memory: says it is a newer one, and never saves.
struct Memory(Nvidia);

impl Driver for Memory {
    fn version(&self) -> u32 {
        self.0.version().max(NEWER_FROM)
    }
    fn find(&self, path: &str) -> Option<String> {
        self.0.find(path)
    }
    fn everyone(&self) -> Option<String> {
        self.0.everyone()
    }
    fn read(&self, profile: &str, id: u32) -> Option<Value> {
        self.0.read(profile, id)
    }
    fn settings(&self, profile: &str) -> Option<usize> {
        self.0.settings(profile)
    }
    fn write(&mut self, profile: &str, id: u32, value: u64) -> Result<(), String> {
        self.0.write(profile, id, value)
    }
    fn clear(&mut self, profile: &str, id: u32) -> Result<(), String> {
        self.0.clear(profile, id)
    }
    fn restore(&mut self, profile: &str, id: u32) -> Result<(), String> {
        self.0.restore(profile, id)
    }
    fn create(&mut self, profile: &str, path: &str, game: &str) -> Result<(), String> {
        self.0.create(profile, path, game)
    }
    fn delete(&mut self, profile: &str) -> Result<(), String> {
        self.0.delete(profile)
    }
    fn save(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// NVIDIA has it on, has it off, has a profile without it (two), has no profile, has a size and
/// options of its own, and has a size of 1.5 GB.
const GAMES: [&str; 7] = [
    r"C:\x\Cyberpunk2077.exe",
    r"C:\x\GTA5.exe",
    r"C:\x\RustClient.exe",
    r"C:\x\valheim.exe",
    r"C:\x\scorpions-rebar-no-such-game.exe",
    r"C:\x\RDR2.exe",
    r"C:\x\Deathloop.exe",
];

fn main() {
    let mut d = Memory(Nvidia::open().unwrap());
    println!("driver {}, taken for {}", d.0.version(), d.version());
    let first = d.0.everything();
    let mut s = Store::default();
    let switch = |d: &mut Memory, s: &mut Store, path: &str, to: Level| set(d, s, &mut |_| Ok(()), path, "Test", to, 8 << 30).unwrap_or_else(|e| panic!("{path} to {to:?}: {e}"));
    for path in GAMES {
        let was = state(&d, path);
        for to in LEVELS.into_iter().filter(|l| *l != was.level).chain([was.level]) {
            switch(&mut d, &mut s, path, to);
            let now = state(&d, path);
            let newer = now.profile.as_ref().and_then(|p| d.read(p, NEWER)).map(|v| v.now);
            println!("{path}: asked {to:?}, now {:?}, newer switch {newer:?}, profile {:?}", now.level, now.profile);
            assert_eq!(now.level, to);
            if to != was.level {
                assert_eq!(newer, Some(if to == Level::Off { 0 } else { 2 }));
            }
        }
        assert!(d.0.everything() == first, "{path}: not everything is back");
    }
    for path in GAMES {
        switch(&mut d, &mut s, path, Level::Full);
    }
    println!("undone: {:?}", undo(&mut d, &mut s, &mut |_| Ok(())));
    assert!(d.0.everything() == first && s.changes.is_empty());
    println!("all {} settings and profiles are as before; nothing was saved", first.len());
}
