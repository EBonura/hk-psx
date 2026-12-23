//! Emit an isolated native check of warm transitions. Only checked numeric
//! fields are interpolated. No generated files or captured code are read.
use super::{list, number, Result, Value, SECTOR};

pub struct Inputs {
    pub sizes: Vec<usize>,
    pub chunks: [(usize, usize, usize); 9],
    ends: Vec<[usize; 2]>,
    ids: Vec<usize>,
    art: Vec<usize>,
}

impl Inputs {
    pub fn new(count: usize) -> Self {
        Self {
            sizes: vec![0; count],
            chunks: [(0, 0, 0); 9],
            ends: vec![],
            ids: vec![],
            art: vec![],
        }
    }

    /// One room's arena ends and art reservation. What the room's carried packs are, in every state the guest
    /// can ask for, the history replays from the guest's own `fx_fit`, `carry` and `wanted`.
    pub fn room(&mut self, id: usize, end: [usize; 2], art: usize) {
        self.ids.push(id);
        self.ends.push(end);
        self.art.push(art);
    }

    /// The room count every source must agree on, and the arenas every room must fit. `scenes` is the cooked scene
    /// list the proof hashes (packed-scenes.json, its metadata and coverage certificates, one row each); `plan` is
    /// the placement planned from those rows and linked into the guest's HK_ROOM_LOANS, which `verify` has compared
    /// byte for byte; `arenas` are the linked guest's scene and coverage buffer sizes; `capacity` is the coverage
    /// arena the table was planned against (loan_layout.rs `plan`). A room missing from the history, an extra row in the table, or an arena figure that
    /// disagrees refuses the model rather than resizing it.
    pub fn room_count(
        &self,
        scenes: usize,
        plan: &[[u8; 11]],
        arenas: [u32; 2],
        capacity: usize,
        fit: usize,
    ) -> Result<usize> {
        let rooms = scenes;
        if rooms == 0
            || plan.len() != rooms
            || self.ends.len() != rooms
            || self.ids.len() != rooms
            || self.art.len() != rooms
            || fit != rooms
        {
            return Err("room counts differ between the scene data, the loan table and the history".into());
        }
        if arenas[1] as usize != capacity || capacity == 0 || arenas[0] == 0 {
            return Err("the linked coverage buffer differs from the planned coverage arena".into());
        }
        if let Some(i) = self
            .ends
            .iter()
            .position(|e| e[0] > arenas[0] as usize || e[1] > arenas[1] as usize)
        {
            return Err(format!("scene {i}: its banks pass the linked arenas").into());
        }
        Ok(rooms)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit(
        &self,
        config: &Value,
        scenes: usize,
        plan: &[[u8; 11]],
        addresses: [u32; 2],
        arenas: [u32; 2],
        capacity: usize,
        fit: &[u32],
        fit_sectors: &[u8],
    ) -> Result<()> {
        let rooms = self.room_count(scenes, plan, arenas, capacity, fit.len())?;
        // The module and room counts come from the transport (host/code_modules.py numbers code modules first, then
        // room art, then the nine carried packs) and the cooked scene list; the generated model's arrays are sized
        // from them.
        let count = self.sizes.len();
        let code_count = number(&config["code_count"])?;
        let packs = super::pack_start(config, code_count)?;
        if count > 64 {
            return Err("unsupported warm model layout".into());
        }
        let mut code = vec![Vec::new(); rooms];
        let mut art = code.clone();
        let mut indices = vec![255usize; count];
        let mut reserve = vec![0; count];
        for (index, chunk) in list(&config["chunks"])?.iter().enumerate() {
            let ids = list(&chunk["modules"])?
                .iter()
                .map(number)
                .collect::<Result<Vec<_>>>()?;
            match chunk["kind"].as_str() {
                Some("code") => {
                    let row = &mut code[number(&chunk["scene_index"])?];
                    *row = ids;
                    row.sort_by_key(|&m| std::cmp::Reverse(self.sizes[m]));
                }
                Some("art") => art[number(&chunk["scene_index"])?] = ids,
                Some("data") if ids[0] >= packs => indices[ids[0]] = index,
                _ => {}
            }
        }
        for &(m, raw, compressed) in &self.chunks {
            if raw != self.sizes[m] + 20 || indices[m] == 255 {
                return Err("missing carried transport".into());
            }
            reserve[m] =
                super::sectors(raw, if compressed == 0 { raw } else { compressed }) * SECTOR;
        }

        // Compile the guest implementation, not a second allocator. Refuse
        // to generate a test if its source boundary has moved.
        let guest = include_str!("../../game/src/modules.rs");
        let part = |start: &str, end: &str| -> Result<&str> {
            let (_, body) = guest
                .split_once(start)
                .ok_or("missing guest allocation function")?;
            let body = body
                .split_once(end)
                .ok_or("missing guest allocation boundary")?
                .0;
            let start_at = guest.find(start).unwrap();
            Ok(&guest[start_at..start_at + start.len() + body.len()])
        };
        let reservation = part("fn reserve_bytes(", "/// A package inside")?;
        let window = part("const fn window_of(", "/// The pool's top bytes")?;
        let allocation = part("fn gap_in(", "fn bind(")?;
        let (_, lease) = guest
            .split_once("static mut OPEN_SCENE:")
            .ok_or("missing guest loan functions")?;
        // The grants outside lease(): which optional packs the guest asks for (`fx_fit`, on this image's
        // HK_FX_FIT and HK_FX_PACK_SECTORS) and how a carried pack becomes wanted in a scene (`carry`, `wanted`).
        let carried = part("const CARRY_SLOTS", "/// Per manifest scene")?;
        let fx_fit = part("pub fn fx_fit(", "/// Ask for carried data module")?;
        let carry = part("pub fn carry(", "/// Every module")?;
        let wanted = part("fn wanted(", "/// The data modules of")?;
        // The caller's bit order (game/src/frame.rs `carry_ability_art`), which the replay repeats.
        let frame = include_str!("../../game/src/frame.rs");
        let names = ["ART_FX", "ART_FX_SPELL", "ART_THORNS", "ART_WOMB", "ART_SPELL", "ART_LATE"];
        for (k, name) in names.iter().enumerate() {
            let line = format!("crate::modules::carry(crate::modules::{name}, here.filter(|_| wants & {} != 0));", 1 << k);
            if frame.matches(&line).count() != 1 {
                return Err(format!("frame.rs no longer carries {name} for wants bit {k}").into());
            }
        }
        if !frame.contains("crate::modules::fx_fit(scene, shade_scene == Some(scene), wants)") {
            return Err("frame.rs no longer asks fx_fit with the Shade's scene".into());
        }
        let retire = list(&config["retire"])?.iter().try_fold(0u64, |bits, id| {
            let id = number(id)?;
            if id >= count {
                return Err("retired module out of range".into());
            }
            Ok::<u64, Box<dyn std::error::Error>>(bits | 1 << id)
        })?;
        if fit.len() != rooms || fit_sectors.len() != 6 {
            return Err("grant tables differ from the room count".into());
        }
        // Every room replays 2 Shade states x 64 wants x 3 clips, and a room carrying a module retired after its boss
        // replays them again retired (loan_model.rs modes()). The model asserts it checked exactly this many.
        let boss_rooms = code.iter().filter(|row| row.iter().any(|&m| m < 64 && retire >> m & 1 != 0)).count();
        let grant_states = 2 * 64 * 3 * (rooms + boss_rooms);
        // In the log beside the model (stdout is the model): a room losing its retire flag, or one dropping out of
        // the scene list, shows as a changed figure here.
        eprintln!("warm model: {rooms} rooms, {boss_rooms} boss rooms, {grant_states} grant states expected");
        println!("#![allow(unused)]");
        println!("const MODULE_COUNT:usize={count};const ART_SHADE:usize={packs};const CODE_MODULES:usize={code_count};const ROOM_COUNT:usize={rooms};const GRANT_STATES:usize={grant_states};");
        println!("const POOL_BYTES:usize=54*2048;fn pool()->usize{{0x801d6f00}}");
        println!("const ARENA_BYTES:[usize;2]={arenas:?};");
        println!("const SCENE_IDS:[usize;ROOM_COUNT]={:?};", self.ids);
        println!("mod particle_lease {{ {} }}", include_str!("../../game/src/particle_lease.rs"));
        println!("const MODULE_CHUNK:[usize;{count}]={indices:?};const SIZES:[u32;{count}]={:?};const RES:[u32;{count}]={reserve:?};",self.sizes);
        println!("const BASE:[usize;2]={addresses:?};const END:[[usize;2];{rooms}]={:?};const CHUNKS:&[(usize,usize,usize)]=&{:?};",self.ends,self.chunks);
        println!(
            "const ART:[u32;{rooms}]={:?};const HK_ROOM_LOANS:[[u8;11];{rooms}]={plan:?};",
            self.art
        );
        println!("const ART_DEATH:usize=ART_SHADE+1;const ART_WAKE:usize=ART_SHADE+2;const ART_FX:usize=ART_SHADE+3;const ART_FX_SPELL:usize=ART_SHADE+4;const ART_SPELL:usize=ART_SHADE+5;const ART_THORNS:usize=ART_SHADE+6;const ART_WOMB:usize=ART_SHADE+7;const ART_LATE:usize=ART_SHADE+8;");
        println!("static mut HK_FX_FIT:[u32;{rooms}]={fit:?};static mut HK_FX_PACK_SECTORS:[u8;6]={fit_sectors:?};");
        println!("const RETIRE_AFTER_BOSS:Mods=Mods({retire});static mut CURRENT:usize=usize::MAX;static mut RETIRED:Mods=Mods::EMPTY;");
        println!("{carried}\n{fx_fit}\n{carry}\n{wanted}");
        for (name, rows, ty) in [
            ("CODE_MODS", &code, "usize"),
            ("ART_MODS", &art, "usize"),
        ] {
            println!("const {name}:[&[{ty}];{rooms}]=[");
            for row in rows {
                println!("&{row:?},")
            }
            println!("];");
        }
        println!("{reservation}\n{window}\n{allocation}\nstatic mut OPEN_SCENE:{lease}");
        println!("{}", include_str!("loan_model.rs"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(rooms: usize) -> Inputs {
        let mut h = Inputs::new(4);
        for _ in 0..rooms {
            h.room(h.ids.len(), [400_000, 45_000], 2048);
        }
        h
    }
    const ARENAS: [u32; 2] = [423_936, 45_264];

    #[test]
    fn every_source_agrees_on_the_room_count() {
        let plan = vec![[255u8; 11]; 3];
        assert_eq!(history(3).room_count(3, &plan, ARENAS, 45_264, 3).unwrap(), 3);
        // A room missing from the history.
        assert!(history(2).room_count(3, &plan, ARENAS, 45_264, 3).is_err());
        // One extra room in the linked table.
        assert!(history(3).room_count(3, &vec![[255u8; 11]; 4], ARENAS, 45_264, 3).is_err());
        // The scene data and the grant table each disagreeing.
        assert!(history(3).room_count(4, &plan, ARENAS, 45_264, 3).is_err());
        assert!(history(3).room_count(3, &plan, ARENAS, 45_264, 2).is_err());
        assert!(history(0).room_count(0, &[], ARENAS, 45_264, 0).is_err());
    }

    #[test]
    fn the_coverage_figure_and_every_room_match_the_linked_arenas() {
        let plan = vec![[255u8; 11]; 3];
        // A cooked coverage arena other than the linked buffer.
        assert!(history(3).room_count(3, &plan, ARENAS, 45_240, 3).is_err());
        assert!(history(3).room_count(3, &plan, [423_936, 45_240], 45_264, 3).is_err());
        // A room whose coverage or scene bank passes its arena.
        let mut over = history(3);
        over.ends[1] = [400_000, 45_268];
        assert!(over.room_count(3, &plan, ARENAS, 45_264, 3).is_err());
        let mut scene = history(3);
        scene.ends[2] = [423_940, 45_000];
        assert!(scene.room_count(3, &plan, ARENAS, 45_264, 3).is_err());
    }
}
