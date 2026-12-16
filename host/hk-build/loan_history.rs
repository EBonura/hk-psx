//! Emit an isolated native check of warm transitions. Only checked numeric
//! fields are interpolated. No generated files or captured code are read.
use super::{list, number, Result, Value, SECTOR};

pub struct Inputs {
    pub sizes: Vec<usize>,
    pub chunks: [(usize, usize, usize); 9],
    ends: Vec<[usize; 2]>,
    art: Vec<usize>,
    modes: Vec<Vec<usize>>,
}

impl Inputs {
    pub fn new(count: usize) -> Self {
        Self {
            sizes: vec![0; count],
            chunks: [(0, 0, 0); 9],
            ends: vec![],
            art: vec![],
            modes: vec![],
        }
    }

    /// Reproduce the legacy priority order, then restore every requested
    /// owned ability. Death and wake are mutually exclusive.
    pub fn room(
        &mut self,
        end: [usize; 2],
        art: usize,
        light: usize,
        full: usize,
        retired: Option<usize>,
        packs: [usize; 9],
    ) {
        self.ends.push(end);
        self.art.push(art);
        let mut modes = Vec::new();
        for (shade, budget) in [
            (0, Some(light)),
            (1, Some(full)),
            (0, retired),
            (1, retired),
        ] {
            let Some(budget) = budget else { continue };
            for request in 0..64 {
                let mut mask = shade;
                let mut free = budget;
                for (j, m) in [3, 4, 6, 7, 5, 8].into_iter().enumerate() {
                    if request & (1 << j) == 0 {
                        continue;
                    }
                    if free >= packs[m] {
                        free -= packs[m];
                        mask |= 1 << m;
                    } else if j < 4 {
                        mask |= 1 << m
                    }
                }
                for clip in [0, 2, 4] {
                    modes.push(mask | clip)
                }
            }
        }
        self.modes.push(modes)
    }

    pub fn emit(
        &self,
        config: &Value,
        plan: &[[u8; 11]],
        addresses: [u32; 2],
        capacity: usize,
    ) -> Result<()> {
        let rooms = plan.len();
        // The module and room counts come from the transport (host/code_modules.py numbers code modules first, then
        // room art, then the nine carried packs); the generated model's arrays are sized from them.
        let count = self.sizes.len();
        let code_count = number(&config["code_count"])?;
        let packs = super::pack_start(config, code_count)?;
        if rooms != 87 || count > 64 || capacity != 45240 {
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
        println!("#![allow(unused)]");
        println!("const MODULE_COUNT:usize={count};const ART_SHADE:usize={packs};const CODE_MODULES:usize={code_count};const ROOM_COUNT:usize=87;");
        println!("const POOL_BYTES:usize=54*2048;fn pool()->usize{{0x801d6f00}}");
        println!("const MODULE_CHUNK:[usize;{count}]={indices:?};const SIZES:[u32;{count}]={:?};const RES:[u32;{count}]={reserve:?};",self.sizes);
        println!("const BASE:[usize;2]={addresses:?};const END:[[usize;2];87]={:?};const CHUNKS:&[(usize,usize,usize)]=&{:?};",self.ends,self.chunks);
        println!(
            "const ART:[u32;87]={:?};const HK_ROOM_LOANS:[[u8;11];87]={plan:?};",
            self.art
        );
        for (name, rows, ty) in [
            ("CODE_MODS", &code, "usize"),
            ("ART_MODS", &art, "usize"),
            ("MODES", &self.modes, "u32"),
        ] {
            println!("const {name}:[&[{ty}];87]=[");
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
