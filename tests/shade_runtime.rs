// Compile the real Hollow Shade runtime against the cooked art and hk_sim.
// Presentation is stubbed; the record, spawn rule and frame table are real.
mod charms {
    pub const NAIL_PIVOTS: [[i32; 2]; 4] = [[-655, -26870], [5243, -28574], [0, 45220], [10486, -104202]];
}
#[path="../game/src/world_polygons.rs"] mod world;
#[path="../game/src/clash.rs"] mod clash;
pub mod disc{pub const SCENE_TEXTURE_CAPACITY:usize=1152;}
pub const KNIGHT_SCALE:i32=0;
#[path="../game/src/shade.rs"]pub mod shade;
#[path="../game/src/unpack.rs"]pub mod unpack;
