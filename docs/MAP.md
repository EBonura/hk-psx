# The map: Cornifer, Iselda, the quill and the pins

What the source does, where the port does it, and what is still missing. Every rule here is read from the
install (the FSM and CIL names in brackets) by the cook that owns it.

## Owning an area's map

`PlayerData.HasMapForScene` maps a scene's `mapZone` to one bool per area. The port keeps one row per cooked map
area (`data/game_map.rs` `MAP_AREAS`, `owner` is the `player_data` field id; Dirtmouth's `mapDirtmouth` is a
new-save default with no field, `OWNED_ALWAYS`). The quick map (`Quick Map`, `Check Area`) shows only the area the
Knight stands in, and only if that area is owned; otherwise `NO_MAP`.

### Walking with the quick map open

Hold L1 for six simulation ticks with a map owned. After the opening delay, left and right move the Knight
at four world units per second using normal floor and wall collision. Turning in place costs seven ticks.
An attack, jump or dash cannot take over from the map. Release L1 to resume normal movement. Walking off
a ledge closes the map, and a hit requires a fresh button press.

The Knight’s Map Control FSM on object 3916 sets Walk Speed to 4.0 and drives SetVelocity2d in Walk Left
and Walk Right. Map Open has three frames at 12 Hz and Map Turn has two at 18 Hz on object 3917.
The fixed 60 Hz simulation rounds the latter up to seven ticks. This covers movement timing only.
Run `cargo test --offline --locked --manifest-path shared/hk-sim/Cargo.toml --test quick_map_walk`
for the input sequence and terrain checks.

Who sets an area bool:

| Area | Bool (id) | Cornifer | Iselda |
| --- | --- | --- | --- |
| Crossroads | `mapCrossroads` (17) | Crossroads_33, 30 Geo | 40 Geo, once `corn_crossroadsLeft` (38) |
| Greenpath | `mapGreenpath` (79) | Fungus1_06, 60 Geo | 80 Geo, once `corn_greenpathLeft` (82) |

## Cornifer (`game/src/mapper.rs`, `host/cornifer.py`)

Both of the port's Cornifers run one `Conversation Control` template; `host/cornifer.py` checks each against the
same tables and writes a `Site` row per scene. Meeting, greeting, the yes/no toll (`Set Map Price`: the `Prices`
sheet's `MAP_<AREA>` times 0.75), the first map's prompt (`Get F Map`, `Map Input`) and the introduction are
shared; the greeting, the bought line and the bools are per site. `Geo Pause and GetMap` calls `UpdateGameMap`.

Where he is: `Encounter` on his `Encounter Range` child sets `corn_<area>Encountered` (80, 81) the first time the
hero body enters it. As any Cornifer scene loads, `Init`'s `Not At <area>` chain sets `corn_<area>Left` for every
other area whose mapper was encountered, and `Check Active` removes this scene's Cornifer if his own is set
(`mapper::enter`, through `dialogue::npc_enter_scene` and `npc_gone`). The False Knight's `Open Map Shop and
Journal` sets `corn_crossroadsLeft` and `openedMapperShop` too (`enemies.rs`).

Not reproduced: the `Hum` child's `Cornifer_Hum` (the scene has one loop voice and his own AudioSource's
`cornifer_scribbling_loop` is the louder), the title card, his talk clips, the `Cornifer Card` a left mapper leaves.

## Iselda (`game/src/shop.rs`, `host/shops.py`)

Room_mapper is scene 67, behind Dirtmouth's `door_mapper`, which `Check Opened` shows once `openedMapperShop` is
set (`host/regions.py` `RUNTIME_GATES`). Her conversation is the NPC chain (`Meet`, `Convo 1`, `Repeat`) with her
three talk clips; her shelf is the shop code Sly's uses, over her own `Counter` row. Her rows set `player_data`
fields (`Flag::Field`); `Got Map?` either raises the first map's prompt (`Get F Map`, which sets `hasMap`) or calls
`UpdateGameMap`; `Pin Update` sets `hasPin`, `Marker Update` `hasMarker`.

On a fresh save her shelf holds Wayward Compass (220), the Quill (120), the Bench, Cocoon, Vendor and Hot Spring
pins (100 each) and the Scarab and Shell markers (100); Token (100) and Gleaming (210) markers once `hasDash`,
Whispering Root (150) and Warrior's Grave (180) pins once `hasDreamNail`, and a mapper's map once he has left.
Rows gated on a field the port does not keep (the other areas' maps, the Stagway and Tram pins) are left out of
the table and listed in `.hkpsx/shop-table.json` `left_out`.

## Filling the map (`game/src/game_map.rs`)

`SceneManager.Start` (`AddSceneMapped`) adds the loaded scene to `scenesVisited` unless its manager sets
`manualMapTrigger` or sits in map zone 21 or 50 (`MAP_AUTO_VISIT`, cooked per scene). `UpdateGameMap` (a bench
rest, Cornifer's purchase, a map bought from Iselda while one is held) moves every visited scene whose area is
owned into `scenesMapped`, and only with the quill. `SetupMap` then shows Cornifer's charted rooms, rough until
mapped, and with the quill every mapped room. Both lists are a bit per catalogue scene id in PlayerData ids 83 to 88.

Pins: each pin child's `FSM` (`Check`) shows it while its `Pin Type Bool` is set, its `Specific Bool` is empty or set
and its `Completed Bool` (if any) is not; the room must be shown. Cooked: the bench pins, the Hot Spring pin
(Crossroads_30), the Grubfather's vendor pin (Crossroads_38), Iselda's (Town, `metIselda`, set by her shop's
`Intro Msg`) and Sly's (Town, `metSlyShop`, set by his). The others read a field the port does not keep (`jijiMet`,
`hasPinStag`, `hasPinTram`, ...) and are listed in `.hkpsx/game-map.json` `pins_refused`.

## The Map pane

The pause inventory's fourth pane (`pause.rs`, L1/R1 or the pane arrows) shows one owned area at a time, with the
pins and the compass marker (Wayward Compass, only in the Knight's own area), and Left/Right step through the owned
areas. It needs `hasMap` (`game_map::pane_owned`). The source's whole-world view and zoom are not reproduced: the
port draws each area's rooms at the scale the map screen already uses.

## The pages

The map has two texture pages. Static page 18 (`MAP_PAGE`) holds Dirtmouth's and the Crossroads' rooms, the marker,
the pins, the Shaman, the Roller and the orb (249 of 255 rows at scale 0.21), streamed once before the title and read
back after the False Knight's arena. Static page 17 (`MAP_PAGE_2`) holds Greenpath's 20 rooms (63 rows) under their
own palette. No VRAM is free for a page of its own, so page 17 is shared with the scenes of eighteen or more pages
(Dirtmouth, Crossroads_04, the Mound, the arena); its 8,096 bytes are linked and uploaded again from RAM at the next
gate into a smaller scene (`game_map::restore_second`), so no load reads the disc for it. Cost for the fit-phase
ledger: 8,096 B of resident data, no VRAM beyond page 17's sharing.

## Open

- Purchased markers cannot be placed. The cocoon pin needs `scenesEncounteredCocoon`.
- The Knight still uses standard movement art and footsteps while reading the map.
