//! Keep the cook's full Q16 table for validation at compile time. Only seven
//! of the 90 scenes need a compass override, and the grid bounds are integral.
use super::SCENE_MAP;

#[derive(Clone, Copy)]
pub(super) struct Cell {
    right: u16,
    left: u8,
    bottom: u8,
    top: u8,
    pub room: u8,
    door: u8,
}

impl Cell {
    pub const fn bounds(&self) -> [i32; 4] {
        [
            (self.left as i32) << 16,
            (self.bottom as i32) << 16,
            (self.right as i32) << 16,
            (self.top as i32) << 16,
        ]
    }

    pub fn marker(&self, player: [i32; 2]) -> [i32; 2] {
        CELLS.1.get(self.door as usize).copied().unwrap_or(player)
    }
}

const SCENES: usize = SCENE_MAP.len();
const DOORS: usize = {
    let mut i = 0;
    let mut count = 0;
    while i < SCENES {
        if SCENE_MAP[i].door.is_some() {
            count += 1;
        }
        i += 1;
    }
    assert!(count <= u8::MAX as usize);
    count
};

pub(super) static CELLS: ([Cell; SCENES], [[i32; 2]; DOORS]) = {
    let empty = Cell {
        left: 0,
        bottom: 0,
        right: 0,
        top: 0,
        room: 255,
        door: 255,
    };
    let mut cells = [empty; SCENES];
    let mut doors = [[0; 2]; DOORS];
    let mut i = 0;
    let mut next = 0;
    while i < SCENES {
        let source = &SCENE_MAP[i];
        if source.room != 255 {
            let [x0, y0, x1, y1] = source.bounds;
            let mut cell = Cell {
                left: (x0 >> 16) as u8,
                bottom: (y0 >> 16) as u8,
                right: (x1 >> 16) as u16,
                top: (y1 >> 16) as u8,
                room: source.room,
                door: 255,
            };
            let check = cell.bounds();
            assert!(check[0] == x0 && check[1] == y0 && check[2] == x1 && check[3] == y1);
            if let Some(at) = source.door {
                cell.door = next as u8;
                doors[next] = at;
                next += 1;
            }
            cells[i] = cell;
        }
        i += 1;
    }
    assert!(next == DOORS);
    (cells, doors)
};
