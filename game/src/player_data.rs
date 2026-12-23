//! The port's one PlayerData store: every named field the source keeps in
//! `PlayerData` that this port implements, plus the few port-only values that
//! ride the same record, by a stable id.
//!
//! Until HKS6 the same job was spread over six stores, each with its own card
//! bytes: `persist`'s bools and levels, the script bank's 16-slot reserve, Sly's
//! bools and counters, the charm board, and the NPC conversation cursors
//! (docs/SAVE.md has the inventory). Two of them were indexed by cook order, so
//! a cook that added a field silently put old values on the wrong fields, and the
//! script reserve guarded against that by dropping all of them.
//!
//! Here a field is its id, and the id is its index in `NAMES`. Ids are append
//! only: a field that retires keeps its id and its name gains `port.retired`.
//! On the card a record carries only the fields that differ from their default,
//! as `(id, value)` pairs in id order, so a record written before a field existed
//! reads that field as its default and every other field as it was written.
//!
//! The first 32 ids are `persist`'s PlayerData bits of HKS4 and HKS5, at the same
//! numbers: the cooked pickups name an ability by that bit, and
//! `HK_WORLD_PLAYER` (which routes pin) is still that bitmask. Ids 9 to 15 and 27
//! to 31 were never written by this branch and stay reserved for the branches
//! that use them; id 24 is `shaman`, whose two bits were 24 and 25.
//!
//! `NAMES` is the original field name, so a cooked FSM's
//! `GetPlayerDataBool`/`SetPlayerDataInt` can be bound to a field at compile time
//! (`find`, used by `script.rs`). A name starting `port.` is the port's own and
//! can never match an original one. The names are only read in const context
//! and by tests, so the guest never links them.
//!
//! Every value is an `i32`, the widest the source's ints need, and a bool is 0 or
//! 1. Charms, the shop and the NPC cursors keep their own session state as they
//! did; their fields here are brought up to date from them before a save
//! (`snapshot`) and handed back to them at boot.

pub type Field = usize;

/// The first 32 ids are named where they are used, as `persist::HAS_DASH` and
/// its siblings (checked against `NAMES` at the bottom of this file).
pub const FALSE_KNIGHT_DEFEATED: Field = 0;
pub const FALSE_KNIGHT_FIRST_PLOP: Field = 1;
/// `shaman`, 0 to 6 (game/src/shaman.rs): 4 and 5 are set by an Elder Baldur's death
/// (game/src/blocker_terrain.rs), 6 once the Mound's Bone Gate is open. HKS5 kept it in bits
/// 24 and 25, which hold 0 to 3 only; HKS6 keeps the whole value. `legacy_bits` still
/// publishes the low two bits there for `HK_WORLD_PLAYER`.
pub const SHAMAN: Field = 24;
/// Ids below this were `persist`'s PlayerData bits.
pub const LEGACY_BITS: usize = 32;
/// `fireballLevel`, then `quakeLevel` and `screamLevel` (`persist::level`).
pub const FIREBALL_LEVEL: Field = 32;
/// Ids 36 to 42 are bound to the cooked script bank by name
/// (`script::FIELD_MAP`). Two of them are also written by port code:
/// `currentArea`, the area's AreaTitleController `areaID`, by the title card
/// (`title_card.rs`) as the Town's `Area Resetter` FSM writes it; and
/// `openedMapperShop` by Cornifer's panel (`mapper.rs`) as the Crossroads_06 FSM
/// does. Until the merge the port kept its own copy of each, at the retired ids
/// 22 (`HK_WORLD_PLAYER` bit 22, which now publishes `openedMapperShop`) and 35
/// (the title index plus one); `fold_retired` carries an older record's values
/// across.
pub const CURRENT_AREA: Field = 37;
pub const OPENED_MAPPER_SHOP: Field = 39;
const RETIRED_MAPPER: Field = 22;
const RETIRED_AREA_TITLE: Field = 35;
/// Sly's bools, in the order `data/shop.rs` numbers them (`Flag::Slot`). The
/// harness checks the names against the cooked `FLAG_NAMES`.
pub const SHOP_FLAGS: [Field; 12] = [43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54];
pub const HEART_PIECES: Field = 55;
pub const VESSEL_FRAGMENTS: Field = 56;
pub const MAX_HEALTH_BASE: Field = 57;
pub const MP_RESERVE_MAX: Field = 58;
pub const SIMPLE_KEYS: Field = 59;
pub const RANCID_EGGS: Field = 60;
pub const CHARM_SLOTS: Field = 61;
pub const CAN_OVERCHARM: Field = 62;
/// `gotCharm_1` to `gotCharm_64` and `equippedCharm_N` as the charm board keeps
/// them, one bit per charm (`charms.rs`), in two words each.
pub const PORT_CHARMS_OWNED: Field = 63;
pub const PORT_CHARMS_EQUIPPED: Field = 65;
/// Each talkable NPC's conversation cursor, two bits per NPC (`npc_state.rs`).
pub const PORT_NPC_CURSORS: Field = 67;
/// The Grubfather's count of rewards paid and his last one (`grubfather.rs`).
pub const GRUB_REWARDS: Field = 68;
pub const FINAL_GRUB_REWARD_COLLECTED: Field = 69;
/// `trinket1` to `trinket3`, then `ore`: the counts a shiny's `Trink 1` to
/// `Trink 3` and `Ore` states add to (`trinket`).
pub const TRINKET_1: Field = 70;
pub const ORE: Field = 73;
/// `slyRescued`: set by Sly's rescue in Room_ruinhouse (`sly.rs`); Dirtmouth's
/// door_sly needs it (`world::gate_takes`). A record written before it existed
/// reads it as unset.
pub const SLY_RESCUED: Field = 74;
/// `zoteRescuedBuzzer`: set when the Vengefly King dies with Zote down (Fungus1_20_v02's
/// `Zote Buzzer Control` `Save`); its `Encounter Control` destroys the King on a later load.
pub const ZOTE_RESCUED_BUZZER: Field = 75;
/// Elderbug's news, each said once (Town `Elderbug` `Conversation Control`, states `Sly Rescued`
/// and `Map Shop Opened`): written by his cooked choice rows (host/npc_dialogue.py), which name
/// them, so nothing else here refers to them.
pub const ELDERBUG_SPEECH_SLY: Field = 76;
pub const ELDERBUG_SPEECH_MAP_SHOP: Field = 77;
/// `minerEarly`: Myla's lines once the Knight has a spell (Crossroads_45 `Miner` `Conversation
/// Control`, `Early Choice`), counted up by her cooked choice rows.
pub const MINER_EARLY: Field = 78;
/// `hornetGreenpath`: Hornet's Greenpath sightings seen (game/src/enemies/hornet_encounter.rs).
pub const HORNET_GREENPATH: Field = find("hornetGreenpath");
const _: () = assert!(HORNET_GREENPATH < COUNT);
/// The Greenpath map (`mapGreenpath`) and the two mappers' `Encountered Bool`s and Greenpath's `Left Bool`
/// (Cornifer's `Conversation Control` variables in Crossroads_33 and Fungus1_06; `corn_crossroadsLeft` is id 38).
/// `Encounter` on his `Encounter Range` child sets the first; `Not At <area>` in a later Cornifer scene's `Init`
/// turns an encountered area's mapper into a left one (`mapper.rs`).
pub const MAP_GREENPATH: Field = 79;
pub const CORN_CROSSROADS_ENCOUNTERED: Field = 80;
pub const CORN_GREENPATH_ENCOUNTERED: Field = 81;
pub const CORN_GREENPATH_LEFT: Field = 82;
/// `corn_crossroadsLeft`, bound to the script bank by name (`script::FIELD_MAP`) and written by Cornifer's `Init`
/// (`mapper.rs`) and the False Knight's `Open Map Shop and Journal`.
pub const CORN_CROSSROADS_LEFT: Field = 38;
/// `scenesVisited` and `scenesMapped`, one bit per catalogue scene id, `MAP_SCENE_WORDS` words each
/// (`game_map.rs`). The source keeps two lists of scene names; the port's scenes are numbered, so a bit
/// per scene holds every admitted scene in a few words where a world item per scene would fill
/// `persist`'s list. Records written before these existed kept them as `persist::Kind::MapScene` items,
/// which `save::migrate` folds in here.
pub const PORT_SCENES_VISITED: Field = 83;
pub const PORT_SCENES_MAPPED: Field = 86;
pub const MAP_SCENE_WORDS: usize = 3;
/// What Iselda sells beside the quill and the maps (Room_mapper's `ShopMenuStock`): `hasPin` and `hasMarker`
/// (her `Pin Update` and `Marker Update`), then each pin's and marker's own bool, from `HAS_PIN`.
pub const HAS_PIN: Field = 89;
pub const HAS_MARKER: Field = 90;
pub const HAS_PIN_COCOON: Field = 91;
/// Salubra (Room_Charm_Shop `Charm Slug`): `metCharmSlug`, which her `Meet` sets and her `Met?` reads to open
/// her `Shop Region`; then the four notches her shelf sells, and the three one-time lines her `Choice` picks
/// (game/src/salubra.rs, data/shop.rs).
pub const MET_CHARM_SLUG: Field = 100;
pub const SALUBRA_NOTCH_1: Field = 101;
pub const SALUBRA_CONVO_COMBO: Field = 105;
/// The stag stations (game/src/stag.rs): each station's `Station Opened Bool` (`openedCrossroads`,
/// `openedGreenpath`, and Dirtmouth's `openedTown`, which a new save starts with), Dirtmouth's
/// `openedTownBuilding` (the Gate Switch inside its station), the count the bells keep, where the Stag
/// is (`stagPosition`, -1 on a new save: at no station), and `metStag`.
pub const OPENED_CROSSROADS: Field = 108;
pub const OPENED_GREENPATH: Field = 109;
pub const OPENED_TOWN_BUILDING: Field = 110;
pub const OPENED_TOWN: Field = 111;
pub const STATIONS_OPENED: Field = 112;
pub const STAG_POSITION: Field = 113;
pub const MET_STAG: Field = 114;
/// `shadeMP` and `shadeFireballLevel`: what Hero Death Anim's `Check MP` and `Set Shade` record at a death
/// and the Shade's `Init` reads (shade.rs). `shadeQuakeLevel` and `shadeScreamLevel` are not kept: no
/// first-part run owns Desolate Dive or Howling Wraiths.
pub const SHADE_MP: Field = 115;
pub const SHADE_FIREBALL_LEVEL: Field = 116;
/// Elderbug's once-only news row after a stag station opens (his `Station Opened` state writes it).
pub const ELDERBUG_SPEECH_STATION: Field = 117;
/// The Hunter and his Journal (game/src/hunter.rs, game/src/journal.rs), ids 118 to 136.
/// `metHunter` (Fungus1_08 `Hunter Eyes` `Meet`), `hasJournal` (the Journal shiny's `Journal` state) and
/// `lastJournalItem` (the page's `Get Details`, where the cursor returns when no entry is new).
pub const MET_HUNTER: Field = 118;
pub const HAS_JOURNAL: Field = 119;
pub const LAST_JOURNAL_ITEM: Field = 120;
/// `killed<Name>` and `newData<Name>` for each of the journal's name slots (data/journal.rs `NAMES`), a bit a name in
/// two words each; then `kills<Name>` as the kills taken off it (the source counts down from its new-save value,
/// `Name::target`, which a record then leaves out at zero), a byte a name, four to a word.
pub const PORT_JOURNAL_KILLED: Field = 121;
pub const PORT_JOURNAL_NEW: Field = 123;
pub const PORT_JOURNAL_KILLS: Field = 125;
/// `megaMossChargerEncountered` (Fungus1_29 `Mossy Control` `Shake`: a later visit finds the boss
/// hidden) and `megaMossChargerDefeated` (its corpse's `Save`; the boss's `DeactivateIfPlayerdataTrue`),
/// game/src/enemies/mega_moss_charger.rs.
pub const MEGA_MOSS_CHARGER_ENCOUNTERED: Field = 137;
pub const MEGA_MOSS_CHARGER_DEFEATED: Field = 138;
pub const JOURNAL_NAMES: usize = 48;
pub const JOURNAL_KILL_WORDS: usize = JOURNAL_NAMES / 4;

/// `currentInvPane`: the inventory pane Select opens on (pause.rs `Pane`), 0 Inventory, 1 Charms, 2 Journal, 3 Map.
pub const CURRENT_INV_PANE: Field = 139;
/// `metSlyShop`: Room_shop's counter introduced Sly (`Shop Region` `Intro Msg`, shop.rs).
pub const MET_SLY_SHOP: Field = 140;
/// The cooked scene triggers (game/src/scene_triggers.rs): Elderbug's `elderbug` int (Call Range sets 1 when the
/// Knight walks past him before they meet; Meeting Choice reads it) and `elderbugFirstCall` (Turn Range's call),
/// `openingCreditsPlayed` (OpeningGameplayCredits), `promptFocus` (Knight Damage `Check Focus Prompt`), and the
/// port's own `respawnOnGround`: set when a RespawnTrigger of type 0 moved the respawn (the original's
/// `respawnType` 0), cleared by a bench rest. A port field, not `respawnType` itself, so a record written before
/// it existed (a bench respawn, which reads 0) keeps waking on its bench.
pub const ELDERBUG: Field = 141;
pub const ELDERBUG_FIRST_CALL: Field = 142;
pub const OPENING_CREDITS_PLAYED: Field = 143;
pub const PROMPT_FOCUS: Field = 144;
pub const PORT_RESPAWN_ON_GROUND: Field = 145;
/// `slyConvoMapper`: Sly in Room_shop has told of the map shop (his `Conversation Control` `Mapper`), written by his
/// cooked choice rows (host/npc_dialogue.py), which name it.
pub const SLY_CONVO_MAPPER: Field = 146;
/// Jiji (game/src/jiji.rs): `jijiDoorUnlocked` (Dirtmouth's `Jiji Door` took its Simple Key; the door needs it and
/// Elderbug speaks of it once, `elderbugSpeechJiji`), `jijiMet` and `jijiShadeOffered` (his `Conversation Control`).
pub const JIJI_DOOR_UNLOCKED: Field = 147;
pub const JIJI_MET: Field = 148;
pub const JIJI_SHADE_OFFERED: Field = 149;
pub const ELDERBUG_SPEECH_JIJI: Field = 150;
/// Quirrel at the Black Egg: `metQuirrel`, and `quirrelEggTemple` counted up by his cooked choice rows
/// (host/npc_dialogue.py `FIELD_COUNTED`), which name both.
pub const MET_QUIRREL: Field = 151;
pub const QUIRREL_EGG_TEMPLE: Field = 152;
/// The Mender Bug (game/src/mender_bug.rs): `menderSignBroken` and `menderState` (2 once he is dead, which opens
/// Crossroads_04's door_Mender_House).
pub const MENDER_SIGN_BROKEN: Field = 153;
pub const MENDER_STATE: Field = 154;
/// `hunterRoared`: the Hunter has roared at the Knight, the first time his eyes opened (game/src/hunter.rs).
pub const HUNTER_ROARED: Field = 155;
/// `eggTempleVisited`: Room_temple's first visit, named by its script (data/scripts.rs).
pub const EGG_TEMPLE_VISITED: Field = 156;
/// `elderbugSpeechEggTemple`: Elderbug has spoken of the Black Egg once the temple was visited (his `Temple Visisted`),
/// written by his cooked choice rows.
pub const ELDERBUG_SPEECH_EGG_TEMPLE: Field = 157;
/// `hasPinStag`: Iselda's stag station pin (`PinStag`, offered once `metStag`), which the map's `pin_stag_station`
/// markers show by.
pub const HAS_PIN_STAG: Field = 158;
/// `seenJournalMsg` and `seenHunterMsg`: the journal update message (`Journal Msg` Half and Full) has been shown once
/// at its large size; later ones are the small one (journal.rs `show`).
pub const SEEN_JOURNAL_MSG: Field = 159;
pub const SEEN_HUNTER_MSG: Field = 160;
/// `charmBenchMsg`: Bench Control's `Charm Prompt?` has raised the charm reminder once (bench.rs).
pub const CHARM_BENCH_MSG: Field = 161;

pub const COUNT: usize = 162;
pub const NAMES: [&str; COUNT] = [
    "falseKnightDefeated",
    "falseKnightFirstPlop",
    "hasDash",
    "hasWalljump",
    "hasDoubleJump",
    "hasSuperDash",
    "hasShadowDash",
    "hasDreamNail",
    "hasCityKey",
    "port.reserved9",
    "port.reserved10",
    "port.reserved11",
    "port.reserved12",
    "port.reserved13",
    "port.reserved14",
    "port.reserved15",
    "hasMap",
    "mapCrossroads",
    "hasQuill",
    "hasPinBench",
    "metCornifer",
    "corniferIntroduced",
    "port.retired.openedMapperShop",
    "metIselda",
    "shaman",
    "port.retired.shamanHigh",
    "hornet1Defeated",
    "port.reserved27",
    "port.reserved28",
    "port.reserved29",
    "port.reserved30",
    "port.reserved31",
    "fireballLevel",
    "quakeLevel",
    "screamLevel",
    "port.retired.areaTitle",
    "seenFocusTablet",
    "currentArea",
    "corn_crossroadsLeft",
    "openedMapperShop",
    "quirrelLeftEggTemple",
    "hornet_f19",
    "hornetGreenpath",
    "gaveSlykey",
    "hasSlykey",
    "slyShellFrag1",
    "slyShellFrag2",
    "slyVesselFrag1",
    "slySimpleKey",
    "hasLantern",
    "slyRancidEgg",
    "slyShellFrag3",
    "slyShellFrag4",
    "slyVesselFrag2",
    "hasWhiteKey",
    "heartPieces",
    "vesselFragments",
    "maxHealthBase",
    "MPReserveMax",
    "simpleKeys",
    "rancidEggs",
    "charmSlots",
    "canOvercharm",
    "port.gotCharm_1to32",
    "port.gotCharm_33to64",
    "port.equippedCharm_1to32",
    "port.equippedCharm_33to64",
    "port.npcCursors",
    "grubRewards",
    "finalGrubRewardCollected",
    "trinket1",
    "trinket2",
    "trinket3",
    "ore",
    "slyRescued",
    "zoteRescuedBuzzer",
    "elderbugSpeechSly",
    "elderbugSpeechMapShop",
    "minerEarly",
    "mapGreenpath",
    "corn_crossroadsEncountered",
    "corn_greenpathEncountered",
    "corn_greenpathLeft",
    "port.scenesVisited_0to31",
    "port.scenesVisited_32to63",
    "port.scenesVisited_64to95",
    "port.scenesMapped_0to31",
    "port.scenesMapped_32to63",
    "port.scenesMapped_64to95",
    "hasPin",
    "hasMarker",
    "hasPinCocoon",
    "hasPinShop",
    "hasPinSpa",
    "hasPinDreamPlant",
    "hasPinGhost",
    "hasMarker_r",
    "hasMarker_b",
    "hasMarker_y",
    "hasMarker_w",
    "metCharmSlug",
    "salubraNotch1",
    "salubraNotch2",
    "salubraNotch3",
    "salubraNotch4",
    "salubraConvoCombo",
    "salubraConvoOvercharm",
    "salubraConvoTruth",
    "openedCrossroads",
    "openedGreenpath",
    "openedTownBuilding",
    "openedTown",
    "stationsOpened",
    "stagPosition",
    "metStag",
    "shadeMP",
    "shadeFireballLevel",
    "elderbugSpeechStation",
    "metHunter",
    "hasJournal",
    "lastJournalItem",
    "port.journalKilled_0to31",
    "port.journalKilled_32to63",
    "port.journalNewData_0to31",
    "port.journalNewData_32to63",
    "port.journalKillsTaken_0to3",
    "port.journalKillsTaken_4to7",
    "port.journalKillsTaken_8to11",
    "port.journalKillsTaken_12to15",
    "port.journalKillsTaken_16to19",
    "port.journalKillsTaken_20to23",
    "port.journalKillsTaken_24to27",
    "port.journalKillsTaken_28to31",
    "port.journalKillsTaken_32to35",
    "port.journalKillsTaken_36to39",
    "port.journalKillsTaken_40to43",
    "port.journalKillsTaken_44to47",
    "megaMossChargerEncountered",
    "megaMossChargerDefeated",
    "currentInvPane",
    "metSlyShop",
    "elderbug",
    "elderbugFirstCall",
    "openingCreditsPlayed",
    "promptFocus",
    "port.respawnOnGround",
    "slyConvoMapper",
    "jijiDoorUnlocked",
    "jijiMet",
    "jijiShadeOffered",
    "elderbugSpeechJiji",
    "metQuirrel",
    "quirrelEggTemple",
    "menderSignBroken",
    "menderState",
    "hunterRoared",
    "eggTempleVisited",
    "elderbugSpeechEggTemple",
    "hasPinStag",
    "seenJournalMsg",
    "seenHunterMsg",
    "charmBenchMsg",
];
/// A new game's value. Matches what the owners start on: `shop::State::new`'s
/// five masks and `charms::State::new`'s three notches (checked where both are
/// in scope, at the bottom of this file).
pub const fn default(field: Field) -> i32 {
    match field {
        MAX_HEALTH_BASE => 5,
        CHARM_SLOTS => 3,
        // `SetupNewPlayerData`: Dirtmouth's station is open and the Stag is at none.
        OPENED_TOWN => 1,
        STAG_POSITION => -1,
        _ => 0,
    }
}

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}
/// The field with this original name, or `COUNT` when the port has none. For
/// const context: a cooked FSM field binds here at compile time.
pub const fn find(name: &str) -> Field {
    let mut i = 0;
    while i < COUNT {
        if same(NAMES[i], name) {
            return i;
        }
        i += 1;
    }
    COUNT
}

/// The field a shiny's `Trinket Num` counts in: 1 to 3 are the relics, 14 is
/// Pale Ore (`Ore`). The others (4, the Arcane Egg; the keys and the egg, which
/// have their own grants) have none here.
pub fn trinket(number: u8) -> Option<Field> {
    match number {
        1..=3 => Some(TRINKET_1 + number as usize - 1),
        14 => Some(ORE),
        _ => None,
    }
}

/// On the card: a `u16` count, then `count` entries of a `u16` id and an `i32`
/// value, little endian, ids strictly increasing, defaults left out.
pub const ENTRY: usize = 6;
pub const MAX_SECTION: usize = 2 + COUNT * ENTRY;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerData {
    values: [i32; COUNT],
}
impl PlayerData {
    pub const fn new() -> Self {
        let mut values = [0; COUNT];
        let mut i = 0;
        while i < COUNT {
            values[i] = default(i);
            i += 1;
        }
        Self { values }
    }
    /// Back to a new game's values, in place.
    #[inline(never)]
    pub fn reset(&mut self) {
        for (id, value) in self.values.iter_mut().enumerate() {
            *value = default(id);
        }
    }
    pub fn get(&self, field: Field) -> i32 {
        self.values[field]
    }
    pub fn set(&mut self, field: Field, value: i32) {
        self.values[field] = value;
    }
    pub fn flag(&self, field: Field) -> bool {
        self.values[field] != 0
    }
    pub fn put(&mut self, field: Field, on: bool) {
        self.values[field] = i32::from(on);
    }
    /// `persist`'s HKS4/HKS5 bitmask, as `HK_WORLD_PLAYER` still publishes it.
    pub fn legacy_bits(&self) -> u32 {
        let mut bits = 0;
        for id in 0..LEGACY_BITS {
            if id != SHAMAN && self.values[id] != 0 {
                bits |= 1 << id;
            }
        }
        bits |= u32::from(self.flag(OPENED_MAPPER_SHOP)) << RETIRED_MAPPER;
        bits | (self.values[SHAMAN] as u32 & 3) << SHAMAN
    }
    /// An older record's copies onto the fields they duplicated: Cornifer's
    /// `openedMapperShop` bit ORed into the original's, and the title card's area
    /// (a title index plus one) as that title's `areaID` in `currentArea`, which
    /// it overrides because it is what the title card last announced.
    /// `area_ids` is `title_card::AREA_IDS`. Both retired ids read zero after.
    pub fn fold_retired(&mut self, area_ids: &[u8]) {
        if self.flag(RETIRED_MAPPER) {
            self.put(OPENED_MAPPER_SHOP, true);
        }
        let title = self.values[RETIRED_AREA_TITLE] as usize;
        if let Some(&id) = title.checked_sub(1).and_then(|t| area_ids.get(t)) {
            if id != 0 {
                self.values[CURRENT_AREA] = i32::from(id);
            }
        }
        self.values[RETIRED_MAPPER] = 0;
        self.values[RETIRED_AREA_TITLE] = 0;
    }
    /// The bits back onto their fields: every bit its own bool, except 24 and 25,
    /// which are `shaman`'s value.
    pub fn set_legacy_bits(&mut self, bits: u32) {
        for id in 0..LEGACY_BITS {
            self.values[id] = (bits >> id & 1) as i32;
        }
        self.values[SHAMAN] = (bits >> SHAMAN & 3) as i32;
        self.values[SHAMAN + 1] = 0;
    }
    /// The card section, into `out`; returns its length.
    pub fn encode(&self, out: &mut [u8]) -> usize {
        let mut at = 2;
        let mut count = 0u16;
        for id in 0..COUNT {
            let value = self.values[id];
            if value == default(id) {
                continue;
            }
            out[at..at + 2].copy_from_slice(&(id as u16).to_le_bytes());
            out[at + 2..at + 6].copy_from_slice(&value.to_le_bytes());
            at += ENTRY;
            count += 1;
        }
        out[..2].copy_from_slice(&count.to_le_bytes());
        at
    }
    /// The section's length when it is well formed: ids in range and strictly
    /// increasing. A checksum proves the bytes arrived, not that a build wrote
    /// them, so a section no build could write is refused like the item list is.
    /// An id past `COUNT` is a field from a newer build: refused rather than
    /// dropped, because a save at the next bench would lose it for good.
    pub fn check(bytes: &[u8]) -> Option<usize> {
        let count = u16::from_le_bytes([*bytes.first()?, *bytes.get(1)?]) as usize;
        if count > COUNT {
            return None;
        }
        let len = 2 + count * ENTRY;
        let body = bytes.get(2..len)?;
        let mut last = None;
        for entry in body.chunks_exact(ENTRY) {
            let id = u16::from_le_bytes([entry[0], entry[1]]) as usize;
            if id >= COUNT || last.is_some_and(|last| id <= last) {
                return None;
            }
            last = Some(id);
        }
        Some(len)
    }
    /// A section `check` accepted, onto a new game's values.
    // At size (dev 8 MiB fit, 12-06): once a save is loaded.
    #[cfg_attr(not(test), optimize(size))]
    pub fn decode(&mut self, bytes: &[u8]) {
        self.reset();
        let count = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
        for entry in bytes[2..2 + count * ENTRY].chunks_exact(ENTRY) {
            let id = u16::from_le_bytes([entry[0], entry[1]]) as usize;
            self.values[id] = i32::from_le_bytes([entry[2], entry[3], entry[4], entry[5]]);
        }
    }

    /// The charm board's record (`charms::State::record`) onto its fields.
    pub fn put_charms(&mut self, board: (psx_math::Mask64, psx_math::Mask64, u8, bool)) {
        let (owned, equipped, notches, can_overcharm) = board;
        self.values[PORT_CHARMS_OWNED] = owned.low() as i32;
        self.values[PORT_CHARMS_OWNED + 1] = owned.high() as i32;
        self.values[PORT_CHARMS_EQUIPPED] = equipped.low() as i32;
        self.values[PORT_CHARMS_EQUIPPED + 1] = equipped.high() as i32;
        self.values[CHARM_SLOTS] = i32::from(notches);
        self.put(CAN_OVERCHARM, can_overcharm);
    }
    /// And back, for `charms::boot`. A notch count no board could hold reads as
    /// zero, which `charms::State::restore` refuses like any other bad board.
    pub fn charms(&self) -> (psx_math::Mask64, psx_math::Mask64, u8, bool) {
        let word = |f: Field| self.values[f] as u32;
        (
            psx_math::Mask64::from_words(word(PORT_CHARMS_OWNED), word(PORT_CHARMS_OWNED + 1)),
            psx_math::Mask64::from_words(
                word(PORT_CHARMS_EQUIPPED),
                word(PORT_CHARMS_EQUIPPED + 1),
            ),
            u8::try_from(self.values[CHARM_SLOTS]).unwrap_or(0),
            self.flag(CAN_OVERCHARM),
        )
    }
    /// Sly's record (`shop::State::record`: the slot bits, then the shards, the
    /// fragments, the masks above `starting_masks`, the vessels, the keys and the
    /// eggs) onto its fields. `maxHealthBase` and `MPReserveMax` take the source's
    /// own units, masks and SOUL.
    pub fn put_shop(&mut self, shop: (u32, [u8; 6]), starting_masks: u8, soul_per_vessel: u16) {
        let (slots, [shards, fragments, extra_masks, vessels, keys, eggs]) = shop;
        for (slot, &field) in SHOP_FLAGS.iter().enumerate() {
            self.values[field] = (slots >> slot & 1) as i32;
        }
        self.values[HEART_PIECES] = i32::from(shards);
        self.values[VESSEL_FRAGMENTS] = i32::from(fragments);
        self.values[MAX_HEALTH_BASE] = i32::from(starting_masks) + i32::from(extra_masks);
        self.values[MP_RESERVE_MAX] = i32::from(vessels) * i32::from(soul_per_vessel);
        self.values[SIMPLE_KEYS] = i32::from(keys);
        self.values[RANCID_EGGS] = i32::from(eggs);
    }
    /// And back, for `shop::boot`, or None for values the record's bytes cannot
    /// hold (a reserve that is not whole vessels, fewer masks than a new game),
    /// which `shop::boot` treats as the contradictory record it is.
    pub fn shop(&self, starting_masks: u8, soul_per_vessel: u16) -> Option<(u32, [u8; 6])> {
        let byte = |f: Field| u8::try_from(self.values[f]).ok();
        let mut slots = 0u32;
        for (slot, &field) in SHOP_FLAGS.iter().enumerate() {
            slots |= u32::from(self.flag(field)) << slot;
        }
        let extra = u8::try_from(self.values[MAX_HEALTH_BASE] - i32::from(starting_masks)).ok()?;
        let reserve = self.values[MP_RESERVE_MAX];
        let per = i32::from(soul_per_vessel);
        if reserve < 0 || reserve % per != 0 {
            return None;
        }
        let vessels = u8::try_from(reserve / per).ok()?;
        Some((
            slots,
            [
                byte(HEART_PIECES)?,
                byte(VESSEL_FRAGMENTS)?,
                extra,
                vessels,
                byte(SIMPLE_KEYS)?,
                byte(RANCID_EGGS)?,
            ],
        ))
    }
}

#[cfg(not(test))]
static mut STORE: PlayerData = PlayerData::new();
/// The one store. A static for the reason `persist::store` is one: its writers
/// sit several layers inside the frame.
#[cfg(not(test))]
pub fn store() -> &'static mut PlayerData {
    unsafe { &mut *(&raw mut STORE) }
}
/// Bring the fields whose owners keep their own session state up to date: the
/// charm board, Sly's half and the NPC cursors. Before every save.
#[cfg(not(test))]
#[inline(never)]
pub fn snapshot() {
    let pd = store();
    pd.put_charms(crate::charms::record());
    pd.put_shop(crate::shop::record(), crate::shop::STARTING_MASKS, crate::shop::SOUL_PER_VESSEL);
    pd.set(PORT_NPC_CURSORS, crate::dialogue::met_bits() as i32);
}
const _: () = {
    assert!(same(NAMES[GRUB_REWARDS], "grubRewards"));
    assert!(same(NAMES[FINAL_GRUB_REWARD_COLLECTED], "finalGrubRewardCollected"));
    assert!(same(NAMES[TRINKET_1], "trinket1") && same(NAMES[TRINKET_1 + 1], "trinket2"));
    assert!(same(NAMES[TRINKET_1 + 2], "trinket3") && same(NAMES[ORE], "ore"));
    assert!(same(NAMES[SLY_RESCUED], "slyRescued"));
    assert!(same(NAMES[ZOTE_RESCUED_BUZZER], "zoteRescuedBuzzer"));
    assert!(same(NAMES[ELDERBUG_SPEECH_SLY], "elderbugSpeechSly"));
    assert!(same(NAMES[ELDERBUG_SPEECH_MAP_SHOP], "elderbugSpeechMapShop"));
    assert!(same(NAMES[ELDERBUG_SPEECH_STATION], "elderbugSpeechStation"));
    assert!(same(NAMES[MET_HUNTER], "metHunter") && same(NAMES[HAS_JOURNAL], "hasJournal"));
    assert!(same(NAMES[LAST_JOURNAL_ITEM], "lastJournalItem"));
    assert!(same(NAMES[PORT_JOURNAL_KILLED], "port.journalKilled_0to31"));
    assert!(same(NAMES[PORT_JOURNAL_NEW], "port.journalNewData_0to31"));
    assert!(same(NAMES[PORT_JOURNAL_KILLS], "port.journalKillsTaken_0to3"));
    assert!(PORT_JOURNAL_KILLS + JOURNAL_KILL_WORDS == MEGA_MOSS_CHARGER_ENCOUNTERED && JOURNAL_NAMES <= 64);
    assert!(same(NAMES[MEGA_MOSS_CHARGER_ENCOUNTERED], "megaMossChargerEncountered"));
    assert!(same(NAMES[MEGA_MOSS_CHARGER_DEFEATED], "megaMossChargerDefeated"));
    assert!(same(NAMES[CURRENT_INV_PANE], "currentInvPane") && MET_SLY_SHOP + 1 == ELDERBUG);
    assert!(same(NAMES[ELDERBUG], "elderbug") && same(NAMES[ELDERBUG_FIRST_CALL], "elderbugFirstCall"));
    assert!(same(NAMES[OPENING_CREDITS_PLAYED], "openingCreditsPlayed") && same(NAMES[PROMPT_FOCUS], "promptFocus"));
    assert!(same(NAMES[PORT_RESPAWN_ON_GROUND], "port.respawnOnGround") && PORT_RESPAWN_ON_GROUND + 1 == SLY_CONVO_MAPPER);
    assert!(same(NAMES[SLY_CONVO_MAPPER], "slyConvoMapper") && SLY_CONVO_MAPPER + 1 == JIJI_DOOR_UNLOCKED);
    assert!(same(NAMES[JIJI_DOOR_UNLOCKED], "jijiDoorUnlocked") && same(NAMES[HUNTER_ROARED], "hunterRoared"));
    assert!(same(NAMES[MENDER_STATE], "menderState") && MENDER_STATE + 1 == HUNTER_ROARED);
    assert!(HUNTER_ROARED + 1 == EGG_TEMPLE_VISITED);
    assert!(same(NAMES[EGG_TEMPLE_VISITED], "eggTempleVisited") && EGG_TEMPLE_VISITED + 1 == ELDERBUG_SPEECH_EGG_TEMPLE);
    assert!(
        same(NAMES[ELDERBUG_SPEECH_EGG_TEMPLE], "elderbugSpeechEggTemple") && ELDERBUG_SPEECH_EGG_TEMPLE + 1 == HAS_PIN_STAG
    );
    assert!(same(NAMES[HAS_PIN_STAG], "hasPinStag") && HAS_PIN_STAG + 1 == SEEN_JOURNAL_MSG);
    assert!(same(NAMES[SEEN_JOURNAL_MSG], "seenJournalMsg") && same(NAMES[SEEN_HUNTER_MSG], "seenHunterMsg"));
    assert!(SEEN_JOURNAL_MSG + 1 == SEEN_HUNTER_MSG && SEEN_HUNTER_MSG + 1 == CHARM_BENCH_MSG);
    assert!(same(NAMES[CHARM_BENCH_MSG], "charmBenchMsg") && CHARM_BENCH_MSG + 1 == COUNT);
    assert!(same(NAMES[MINER_EARLY], "minerEarly"));
    assert!(same(NAMES[MAP_GREENPATH], "mapGreenpath"));
    assert!(same(NAMES[CORN_CROSSROADS_ENCOUNTERED], "corn_crossroadsEncountered"));
    assert!(same(NAMES[CORN_GREENPATH_ENCOUNTERED], "corn_greenpathEncountered"));
    assert!(same(NAMES[CORN_GREENPATH_LEFT], "corn_greenpathLeft"));
    assert!(same(NAMES[CORN_CROSSROADS_LEFT], "corn_crossroadsLeft"));
    assert!(same(NAMES[PORT_SCENES_VISITED], "port.scenesVisited_0to31"));
    assert!(same(NAMES[PORT_SCENES_MAPPED], "port.scenesMapped_0to31"));
    assert!(PORT_SCENES_VISITED + MAP_SCENE_WORDS == PORT_SCENES_MAPPED);
    assert!(same(NAMES[HAS_PIN_COCOON], "hasPinCocoon"));
    assert!(same(NAMES[HAS_PIN], "hasPin") && same(NAMES[HAS_MARKER], "hasMarker"));
    assert!(same(NAMES[MET_CHARM_SLUG], "metCharmSlug") && same(NAMES[SALUBRA_NOTCH_1], "salubraNotch1"));
    assert!(same(NAMES[SALUBRA_CONVO_COMBO], "salubraConvoCombo"));
    assert!(same(NAMES[SALUBRA_CONVO_COMBO + 2], "salubraConvoTruth"));
    assert!(same(NAMES[OPENED_CROSSROADS], "openedCrossroads") && same(NAMES[OPENED_GREENPATH], "openedGreenpath"));
    assert!(same(NAMES[OPENED_TOWN_BUILDING], "openedTownBuilding") && same(NAMES[OPENED_TOWN], "openedTown"));
    assert!(same(NAMES[STATIONS_OPENED], "stationsOpened") && same(NAMES[STAG_POSITION], "stagPosition"));
    assert!(same(NAMES[MET_STAG], "metStag") && same(NAMES[CURRENT_INV_PANE], "currentInvPane"));
    assert!(same(NAMES[MET_SLY_SHOP], "metSlyShop"));
    assert!(same(NAMES[SHADE_MP], "shadeMP") && same(NAMES[SHADE_FIREBALL_LEVEL], "shadeFireballLevel"));
};
#[cfg(not(test))]
const _: () = {
    use crate::persist as p;
    let named = [
        (p::FALSE_KNIGHT_DEFEATED, "falseKnightDefeated"),
        (p::FALSE_KNIGHT_FIRST_PLOP, "falseKnightFirstPlop"),
        (p::HAS_DASH, "hasDash"),
        (p::HAS_WALLJUMP, "hasWalljump"),
        (p::HAS_DOUBLE_JUMP, "hasDoubleJump"),
        (p::HAS_SUPER_DASH, "hasSuperDash"),
        (p::HAS_SHADOW_DASH, "hasShadowDash"),
        (p::HAS_DREAM_NAIL, "hasDreamNail"),
        (p::HAS_CITY_KEY, "hasCityKey"),
        (p::HAS_MAP, "hasMap"),
        (p::MAP_CROSSROADS, "mapCrossroads"),
        (p::HAS_QUILL, "hasQuill"),
        (p::HAS_PIN_BENCH, "hasPinBench"),
        (p::MET_CORNIFER, "metCornifer"),
        (p::CORNIFER_INTRODUCED, "corniferIntroduced"),
        (p::OPENED_MAPPER_SHOP, "openedMapperShop"),
        (p::MET_ISELDA, "metIselda"),
        (p::MAP_GREENPATH, "mapGreenpath"),
        (p::HORNET_1_DEFEATED, "hornet1Defeated"),
        (FIREBALL_LEVEL as u32 + p::FIREBALL_LEVEL as u32, "fireballLevel"),
        (FIREBALL_LEVEL as u32 + p::QUAKE_LEVEL as u32, "quakeLevel"),
        (FIREBALL_LEVEL as u32 + p::SCREAM_LEVEL as u32, "screamLevel"),
    ];
    let mut i = 0;
    while i < named.len() {
        assert!(same(NAMES[named[i].0 as usize], named[i].1), "a persist id names another field");
        i += 1;
    }
    assert!(p::LEVELS == 4);
    assert!(default(MAX_HEALTH_BASE) == crate::shop::STARTING_MASKS as i32);
    assert!(default(CHARM_SLOTS) == crate::charms::STARTING_NOTCHES as i32);
    assert!(SHOP_FLAGS.len() == crate::shop::FLAG_COUNT);
};
