//! Read-only summary of the statistics saved by local worlds.
use std::path::Path;

#[derive(Default)]
pub(super) struct Summary {
    pub worlds: u64,
    pub files: u64,
    pub play_ticks: u64,
    pub deaths: u64,
    pub mob_kills: u64,
    pub jumps: u64,
}

impl Summary {
    fn add_json(&mut self, json: &serde_json::Value) {
        let custom = &json["stats"]["minecraft:custom"];
        let stat = |key: &str| custom[key].as_u64().unwrap_or(0);
        self.play_ticks = self.play_ticks.saturating_add(
            custom["minecraft:play_time"].as_u64()
                .or_else(|| custom["minecraft:play_one_minute"].as_u64()).unwrap_or(0),
        );
        self.deaths = self.deaths.saturating_add(stat("minecraft:deaths"));
        self.mob_kills = self.mob_kills.saturating_add(stat("minecraft:mob_kills"));
        self.jumps = self.jumps.saturating_add(stat("minecraft:jump"));
        self.files += 1;
    }

    pub fn load(saves: &Path) -> Self {
        let mut summary = Self::default();
        for world in std::fs::read_dir(saves).into_iter().flatten().flatten() {
            let path = world.path();
            if !path.is_dir() || !(path.join("level.dat").is_file() || path.join("level.dat_old").is_file()) {
                continue;
            }
            summary.worlds += 1;
            // Vanilla and Horizon use these two layouts, respectively.
            for dir in [path.join("stats"), path.join("players/stats")] {
                for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|s| s.to_str()) != Some("json")
                        || !entry.metadata().is_ok_and(|m| m.is_file() && m.len() <= 4 * 1024 * 1024)
                    {
                        continue;
                    }
                    if let Ok(raw) = std::fs::read(&path)
                        && let Ok(json) = serde_json::from_slice::<serde_json::Value>(&raw)
                    {
                        summary.add_json(&json);
                    }
                }
            }
        }
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums_real_vanilla_statistics_and_legacy_play_time() {
        let mut s = Summary::default();
        s.add_json(&serde_json::json!({"stats":{"minecraft:custom":{"minecraft:play_time":1200,"minecraft:deaths":2}}}));
        s.add_json(&serde_json::json!({"stats":{"minecraft:custom":{"minecraft:play_one_minute":800,"minecraft:mob_kills":3}}}));
        assert_eq!((s.files, s.play_ticks, s.deaths, s.mob_kills), (2, 2000, 2, 3));
    }
}
