# The map: Cornifer, Iselda, the quill and the pins

What the source does, where the port does it, and what is still missing. Every rule here is read from the
install (the FSM and CIL names in brackets) by the cook that owns it.

## Owning an area's map

`PlayerData.HasMapForScene` maps a scene's `mapZone` to one bool per area. The port keeps one row per cooked map
area (`data/game_map.rs` `MAP_AREAS`, `owner` is the `player_data` field id; Dirtmouth's `mapDirtmouth` is a
new-save default with no field, `OWNED_ALWAYS`). The quick map (`Quick Map`, `Check Area`) shows only the area the
Knight stands in, and only if that area is owned; otherwise `NO_MAP`.

Who sets an area bool:

| Area | Bool (id) | Cornifer | Iselda |
| --- | --- | --- | --- |
| Crossroads | `mapCrossroads` (17) | Crossroads_33, 30 Geo | 40 Geo, once `corn_crossroadsLeft` (38) |
| Greenpath | `mapGreenpath` (76) | Fungus1_06, 60 Geo | 80 Geo, once `corn_greenpathLeft` (79) |

## Cornifer (`game/src/mapper.rs`, `host/cornifer.py`)

Both of the port's Cornifers run one `Conversation Control` template; `host/cornifer.py` checks each against the
same tables and writes a `Site` row per scene. Meeting, greeting, the yes/no toll (`Set Map Price`: the `Prices`
sheet's `MAP_<AREA>` times 0.75), the first map's prompt (`Get F Map`, `Map Input`) and the introduction are
shared; the greeting, the bought line and the bools are per site. `Geo Pause and GetMap` calls `UpdateGameMap`.

Where he is: `Encounter` on his `Encounter Range` child sets `corn_<area>Encountered` (77, 78) the first time the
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
mapped, and with the quill every mapped room. Both lists are a bit per catalogue scene id in PlayerData ids 80 to 85.

Pins: a room's `pin_bench` shows while `hasPinBench` is set and the room is shown. The other pins Iselda sells are
recorded and not drawn.

## Open

- Greenpath's room art is not cooked. The map's one texture page is full (247 of 255 rows: the Shaman, the
  Roller and the orb about 135, Dirtmouth 56, the Crossroads 67 at scale 0.21); Greenpath needs about 63 more, and
  all three at the smallest scale (0.20) pack to 295. Until a page decision, a Greenpath scene has no map room.
- The other pins, markers and their placement on the map; the map's `Map Walk`.
