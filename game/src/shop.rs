//! The shops: what is on the shelf, what it costs and what a purchase hands over.
//! Sly's in Room_shop, Iselda's in Room_mapper and Salubra's in Room_Charm_Shop run the same code over their
//! own `Counter` row (the trigger, the prompt and the stock lists) and one
//! table of items.
//!
//! The source spreads one purchase across four places and this module is all
//! four. `ShopMenuStock::Start` picks the base or the alternate list from two
//! PlayerData bools. `BuildItemList` decides which rows of that list reach the
//! shelf: an item is listed while its own bool is unset, its
//! `requiredPlayerDataBool` is empty or set, and its `removalPlayerDataBool` is
//! empty or unset. `ShopMenuStock::CanBuy` decides what can be afforded, from
//! `geo` and `charmsOwned`. `ShopItemStats::OnEnable` is the only price
//! modifier in the shop: with `dungDiscount` and Defender's Crest worn it takes
//! `(int)(cost * 0.8f)`. The `Confirm Control` FSM is the transaction itself,
//! and it runs in one fixed order: set the item bool, call
//! `HeroController.TakeGeo(Cost)`, play the thank-you, then branch on the
//! special type. That order is why a purchase here can never take Geo without
//! recording what it was for.
//!
//! Prices are the trap this module exists to not walk into. `ShopItemStats`
//! serializes a `cost` field and `Awake` throws it away, reparsing the real
//! price from the encrypted `Prices` language sheet. Eleven of Sly's fourteen
//! serialized costs are stale: the Lumafly Lantern serializes 1500 and sells
//! for 1800, the Rancid Egg serializes 500 and sells for 60, and three of the
//! four mask shards serialize the first one's 150. The cooked table carries the
//! sheet value, and `host/shops.py` refuses to cook if it cannot read the sheet.
//!
//! Where it stands: `Room_shop` is admitted, so Sly's `Counter::region` is the strip of
//! floor in front of the counter that Sly's own `Shop Region` FSM watches. That
//! FSM is the counter-side twin of `npc_control`, so the port answers it the
//! same way it answers an NPC: the prompt goes up inside the trigger, UP opens
//! the shelf and the shelf owns the pad until CIRCLE closes it.
//!
//! The counter's own talk is here: `Intro Msg` once per keeper (Sly's
//! `metSlyShop`, Iselda's `metIselda`) before the shelf, `Stock?`'s `NO STOCK`
//! conversation in place of an empty shelf, and `Confirm Control`'s
//! purchase question before a sale. `Shop Region`'s walk to the counter is the approach's (npc_state.rs), and the
//! window's borders, figurehead and item sprites are shop_art.rs's.
//!
//! The two fuse branches now land on the hero. `Heart Container Control` calls
//! `AddToMaxHealth(1)` and `Vessel Fragment Control` calls
//! `AddToMaxMPReserve(33)`, and both write PlayerData rather than the hero: the
//! source recomputes `maxHealth` from `maxHealthBase` plus the equipped charms
//! every time either moves. `State` is that PlayerData and `vitals` below is
//! that recompute, composed ahead of the charms by `cheats::Settings::params`.
use crate::charms;
use hk_sim::VitalParams;

/// One cooked stock row. `lines` is its localized description, already wrapped
/// by the host against the same glyph advances the guest draws with.
pub struct Item {
    pub name: &'static str,
    /// The description, its lines split by `\n` (host/shops.py): one string, where a slice a line cost resident bytes.
    pub text: &'static str,
    /// `ShopItemStats.cost` after `Awake` reparses it from the `Prices` sheet.
    pub cost: u16,
    /// The PlayerData bool the purchase sets, which is also what stops the item
    /// being listed a second time.
    pub sets: Flag,
    /// `requiredPlayerDataBool`: the shelf hides the row until this is set.
    pub requires: Option<Flag>,
    /// `removalPlayerDataBool`: the shelf drops the row once this is set.
    pub removed_by: Option<Flag>,
    pub delivery: Delivery,
    /// `CanBuy` refuses below this many charms owned.
    pub charms_required: u8,
    pub dung_discount: bool,
}
/// A PlayerData bool as the guest can actually read it.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub enum Flag {
    /// A `gotCharm_N` bool. `charms::State` already holds that set, so a charm
    /// row points at the charm instead of keeping a second copy of its bool.
    Charm(usize),
    /// One of Sly's own bools, in the bitmask `State` below owns (saved through
    /// `player_data::SHOP_FLAGS`).
    Slot(usize),
    /// Any other shop's bool: a `player_data` field by id (`hasQuill`,
    /// `hasPinBench`, `mapGreenpath`, ...).
    Field(u8),
}
/// One shop counter: `Shop Region`'s trigger, prompt marker and label in its
/// scene (Q16 world units), and its `ShopMenuStock` lists, as indices into
/// `ITEMS`.
pub struct Counter {
    pub scene: usize,
    pub region: [i32; 4],
    pub marker: [i32; 2],
    pub prompt: &'static str,
    pub base: &'static [u8],
    pub alternate: &'static [u8],
    /// `ShopMenuStock::Start` swaps in the alternate list when either is set.
    pub alternate_when: &'static [Flag],
    /// The bool without which the `Shop Region` is switched off: Salubra's `Met?` hides hers until
    /// `metCharmSlug`, and her first conversation opens the shelf itself (`To Shop`, `request_shelf`).
    pub needs: Option<Flag>,
}
/// The `Special Type?` branch of `Confirm Control`, for the six types Sly's
/// stock uses. The other twelve belong to shops in scenes the port has not
/// admitted and are deliberately absent rather than stubbed.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub enum Delivery {
    /// Type 0: the bool the transaction already set is the whole delivery.
    Item,
    /// Type 1: `Heart Container Control` counts shards and fuses four to a mask.
    MaskShard,
    /// Type 2: sets `hasCharm` and increments `charmsOwned`.
    Charm(usize),
    /// Type 3: `Vessel Fragment Control` fuses three fragments to a vessel.
    VesselFragment,
    /// Type 10: increments `simpleKeys`.
    SimpleKey,
    /// Type 11: increments `rancidEggs`.
    RancidEgg,
    /// Type 9: `Got Map?`. With `hasMap` already set, `Update Map`
    /// (`UpdateGameMap`); otherwise `Get F Map` sets it and raises the first
    /// map's prompt, which waits for confirm or cancel (`Map Input`).
    Map,
    /// Type 16: `Pin Update` sets this field (`hasPin`).
    Pin(u8),
    /// Type 8: `Notch` increments `charmSlots` (Salubra's notches), which the charm board keeps.
    Notch,
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/shop.rs"));

/// `Flag::Field`: the guest's PlayerData store.
#[cfg(not(test))]
mod fields {
    pub fn get(field: u8) -> bool {
        crate::player_data::store().flag(usize::from(field))
    }
    pub fn set(field: u8) {
        crate::player_data::store().put(usize::from(field), true);
    }
}
/// `Flag::Field` in the native tests, which link no PlayerData store: one
/// bitmask per test thread.
#[cfg(test)]
pub mod fields {
    use std::cell::Cell;
    std::thread_local!(static FIELDS: Cell<[u64; 4]> = const { Cell::new([0; 4]) });
    pub fn get(field: u8) -> bool {
        FIELDS.with(|f| f.get()[usize::from(field >> 6)] >> (field & 63) & 1 != 0)
    }
    pub fn set(field: u8) {
        FIELDS.with(|f| {
            let mut v = f.get();
            v[usize::from(field >> 6)] |= 1 << (field & 63);
            f.set(v)
        });
    }
    pub fn clear() {
        FIELDS.with(|f| f.set([0; 4]));
    }
}
/// The counter in this scene, if it has one.
pub fn counter_of(scene: usize) -> Option<usize> {
    COUNTERS.iter().position(|c| c.scene == scene)
}

/// Why the shop refused, in the terms the source refuses in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `BuildItemList` never put this row on the shelf.
    NotListed,
    /// `CanBuy`: `geo < GetCost()`.
    TooPoor,
    /// `CanBuy`: `charmsOwned < charmsRequired`.
    NotEnoughCharms,
}
impl Refusal {
    /// The port's own wording, as the charm refusals are: the source greys the
    /// row out and says nothing, so there is no line to take from a sheet.
    pub const fn message(self) -> &'static str {
        match self {
            Refusal::NotListed => "Sold out",
            Refusal::TooPoor => "Not enough Geo",
            Refusal::NotEnoughCharms => "Too few charms",
        }
    }
}

/// What one purchase handed over, above the bool the transaction always sets.
/// The shop counts shards and fragments because the source's own fuse FSMs do,
/// and a fuse moves the PlayerData `State` below holds. `masks` and
/// `soul_reserve` are what that fuse awarded this purchase, for a caller that
/// wants to react to the moment; the standing values come from `vitals`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Delivered {
    pub charm: Option<usize>,
    /// A map's `Got Map?`: `first_map` took `Get F Map` (it set `hasMap`, the
    /// prompt follows), `update_map` took `Update Map`.
    pub first_map: bool,
    pub update_map: bool,
    pub masks: u8,
    pub soul_reserve: u16,
    pub simple_keys: u8,
    pub rancid_eggs: u8,
    /// A notch was added to the board.
    pub notch: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt {
    /// What `TakeGeo` took, after the Defender's Crest discount.
    pub paid: u16,
    pub delivered: Delivered,
}

/// `(int)(cost * 0.8f)`. The guest has no floats and divides instead;
/// `host/shops.py` checks the two agree on every shipped price at cook time,
/// because 0.8f rounds up and so never lands just below an exact fifth.
pub fn discounted(cost: u16) -> u16 {
    cost / 5 * 4 + cost % 5 * 4 / 5
}
/// `PlayerData.charmsOwned`, which is the size of the `gotCharm_N` set rather
/// than a stored number. `charms::State` derives it the same way.
pub fn charms_owned(charms: &charms::State) -> u32 {
    (1..=charms::CHARM_COUNT)
        .filter(|&n| charms.owns(n))
        .count() as u32
}

/// The shop half of PlayerData: the `FLAG_COUNT` bools the cook indexed and the
/// counters the delivery branches increment. There is deliberately no `Default`:
/// a new save starts on five masks, not zero, and `new` is the only origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    slots: u32,
    /// `heartPieces` and `vesselFragments`, which reset on each fuse.
    pub mask_shards: u8,
    pub vessel_fragments: u8,
    /// `maxHealthBase` in masks, so a shard purchase can stop at the cap.
    pub masks: u8,
    /// `MPReserveMax`, in whole vessels rather than in SOUL. Counting fuses is
    /// what `Vessel Fragment Control` actually does; multiplying by
    /// `SOUL_PER_VESSEL` is this module's own arithmetic and cannot drift into
    /// a reserve that is not a whole number of vessels. The source's own clamp
    /// on `MPReserveMax` was not read, so nothing here restates one: the bound
    /// is the stock, one fuse per `FRAGMENTS_PER_VESSEL` fragments sold.
    pub vessels: u8,
    pub simple_keys: u8,
    pub rancid_eggs: u8,
}
impl State {
    pub const fn new() -> Self {
        Self {
            slots: 0,
            mask_shards: 0,
            vessel_fragments: 0,
            masks: STARTING_MASKS,
            vessels: 0,
            simple_keys: 0,
            rancid_eggs: 0,
        }
    }
    /// `PlayerData.MPReserveMax`: the SOUL the fused vessels hold above the
    /// Knight's own `maxMP`.
    pub fn soul_reserve(&self) -> u16 {
        u16::from(self.vessels).saturating_mul(SOUL_PER_VESSEL)
    }
    pub fn item(index: usize) -> &'static Item {
        &ITEMS[index]
    }
    /// `PlayerData::GetBool` for the one bool shape the shop reads.
    pub fn bool_set(&self, flag: Flag, charms: &charms::State) -> bool {
        match flag {
            Flag::Charm(charm) => charms.owns(charm),
            Flag::Slot(slot) => self.slots & 1 << slot != 0,
            Flag::Field(field) => fields::get(field),
        }
    }
    fn set_bool(&mut self, flag: Flag, charms: &mut charms::State) {
        match flag {
            Flag::Charm(charm) => charms.give(charm),
            Flag::Slot(slot) => self.slots |= 1 << slot,
            Flag::Field(field) => fields::set(field),
        }
    }
    /// `ShopMenuStock::Start`: the alternate list once either key bool is set.
    /// `UpdateStock` rechecks only the first, which is why the two are separate
    /// bools rather than one; the shop is rebuilt on entry either way.
    pub fn stock(&self, counter: &Counter, charms: &charms::State) -> &'static [u8] {
        if counter
            .alternate_when
            .iter()
            .any(|&f| self.bool_set(f, charms))
        {
            counter.alternate
        } else {
            counter.base
        }
    }
    /// `BuildItemList`, per row. An item with no `playerDataBoolName` would
    /// never leave the shelf, and none of Sly's stock is shaped that way, so
    /// every cooked row carries one.
    pub fn listed(&self, index: usize, charms: &charms::State) -> bool {
        let item = Self::item(index);
        !self.bool_set(item.sets, charms)
            && item.requires.map_or(true, |f| self.bool_set(f, charms))
            && item.removed_by.map_or(true, |f| !self.bool_set(f, charms))
    }
    /// The rows of the current list that are on the shelf, in source order.
    pub fn shelf<'a>(
        &'a self,
        counter: &Counter,
        charms: &charms::State,
    ) -> impl Iterator<Item = usize> + 'a {
        let owned = *charms;
        self.stock(counter, charms)
            .iter()
            .map(|&i| i as usize)
            .filter(move |&i| self.listed(i, &owned))
    }
    /// `ShopItemStats::OnEnable`: `runningCost` is the sheet price, discounted
    /// while the row is marked and Defender's Crest is worn.
    pub fn price(&self, index: usize, charms: &charms::State) -> u16 {
        let item = Self::item(index);
        if item.dung_discount && charms.equipped(DISCOUNT_CHARM) {
            discounted(item.cost)
        } else {
            item.cost
        }
    }
    /// `ShopMenuStock::CanBuy`, plus the shelf test the source gets for free by
    /// only ever offering rows `BuildItemList` put there.
    pub fn can_buy(&self, index: usize, geo: u32, charms: &charms::State) -> Result<u16, Refusal> {
        if !self.listed(index, charms) {
            return Err(Refusal::NotListed);
        }
        let price = self.price(index, charms);
        if geo < u32::from(price) {
            return Err(Refusal::TooPoor);
        }
        if charms_owned(charms) < u32::from(Self::item(index).charms_required) {
            return Err(Refusal::NotEnoughCharms);
        }
        Ok(price)
    }
    /// One mask shard, bought or picked up; the masks the fuse awarded.
    pub fn add_mask_shard(&mut self) -> u8 {
        self.mask_shards += 1;
        if self.mask_shards < SHARDS_PER_MASK {
            return 0;
        }
        self.mask_shards = 0;
        // `Heart Container Control` awards AddToMaxHealth(1); the cap is the
        // source's own maxHealthCap, not a port limit.
        if self.masks >= MASK_CAP {
            return 0;
        }
        self.masks += 1;
        1
    }
    /// One vessel fragment, bought or picked up; the SOUL reserve it fused.
    pub fn add_vessel_fragment(&mut self) -> u16 {
        self.vessel_fragments += 1;
        if self.vessel_fragments < FRAGMENTS_PER_VESSEL {
            return 0;
        }
        self.vessel_fragments = 0;
        // `Vessel Fragment Control` awards AddToMaxMPReserve(33).
        self.vessels = self.vessels.saturating_add(1);
        SOUL_PER_VESSEL
    }
    /// `Confirm Control` in its own order: set the item bool, take the Geo,
    /// then run the special-type branch. A refusal moves nothing at all.
    pub fn buy(
        &mut self,
        index: usize,
        geo: &mut u32,
        charms: &mut charms::State,
    ) -> Result<Receipt, Refusal> {
        let paid = self.can_buy(index, *geo, charms)?;
        let item = Self::item(index);
        self.set_bool(item.sets, charms);
        *geo -= u32::from(paid);
        let mut delivered = Delivered::default();
        match item.delivery {
            Delivery::Item => {}
            Delivery::MaskShard => delivered.masks = self.add_mask_shard(),
            Delivery::Charm(charm) => {
                // The bool the transaction already set is `gotCharm_N`, so the
                // charm is owned before this branch runs; `charmsOwned` is the
                // count of that set and needs nothing stored here.
                delivered.charm = Some(charm);
            }
            Delivery::VesselFragment => delivered.soul_reserve = self.add_vessel_fragment(),
            Delivery::SimpleKey => {
                self.simple_keys += 1;
                delivered.simple_keys = 1;
            }
            Delivery::RancidEgg => {
                self.rancid_eggs += 1;
                delivered.rancid_eggs = 1;
            }
            Delivery::Map => {
                if fields::get(HAS_MAP_FIELD) {
                    delivered.update_map = true;
                } else {
                    fields::set(HAS_MAP_FIELD);
                    delivered.first_map = true;
                }
            }
            Delivery::Pin(field) => fields::set(field),
            Delivery::Notch => {
                charms.notches = charms.notches.saturating_add(1);
                delivered.notch = true;
            }
        }
        Ok(Receipt { paid, delivered })
    }
    /// The save record, as `save::Save` carries it. Charms are absent on
    /// purpose: the charm half of a purchase is already in `charms::State`'s
    /// own record.
    ///
    /// Masks are stored as the count above `STARTING_MASKS` rather than as
    /// `maxHealthBase` itself, and that is a record decision rather than a
    /// semantic one. `tools/migrate_cards.py` carries an older fixture forward
    /// by copying what it had and leaving every new byte zero, which is only
    /// correct when zero is what the old save genuinely held. A pre-shop save
    /// bought nothing and stood on the starting five, so zero extra masks is
    /// true of it and a zero `maxHealthBase` would not be. Keeping the offset
    /// here is what lets that tool stay ignorant of the fields it moves.
    pub fn record(&self) -> (u32, [u8; 6]) {
        (
            self.slots,
            [
                self.mask_shards,
                self.vessel_fragments,
                self.masks.saturating_sub(STARTING_MASKS),
                self.vessels,
                self.simple_keys,
                self.rancid_eggs,
            ],
        )
    }
    /// Refuse a record that contradicts itself rather than half-decoding it.
    pub fn restore(slots: u32, counters: [u8; 6]) -> Option<Self> {
        let [mask_shards, vessel_fragments, extra_masks, vessels, simple_keys, rancid_eggs] =
            counters;
        let named = if FLAG_COUNT >= 32 {
            u32::MAX
        } else {
            (1u32 << FLAG_COUNT) - 1
        };
        let masks = STARTING_MASKS.checked_add(extra_masks)?;
        // A shard count that reached the fuse would already have fused, so a
        // record holding one is a record that never ran the delivery branch.
        if slots & !named != 0
            || mask_shards >= SHARDS_PER_MASK
            || vessel_fragments >= FRAGMENTS_PER_VESSEL
            || masks > MASK_CAP
        {
            return None;
        }
        Some(Self {
            slots,
            mask_shards,
            vessel_fragments,
            masks,
            vessels,
            simple_keys,
            rancid_eggs,
        })
    }
}

/// The shop's half of PlayerData, in the one place both the transaction and the
/// panel read it. `charms::state()` is the same shape and for the same reason:
/// `Confirm Control`'s write has to land where the shelf reads, and a second
/// copy passed down from `main` would be a copy that could disagree.
static mut STATE: State = State::new();
pub fn state() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
}
/// The profile's shop half of PlayerData, or a fresh one when the record does
/// not validate. Returns whether the record was taken, the way `charms::boot`
/// does. Must run before the first `Vitals`, because a mask a shard fuse
/// bought raises `max_health` the same way Fragile Heart does.
pub fn boot(saved: Option<(u32, [u8; 6])>) -> bool {
    let restored = saved.and_then(|(slots, counters)| State::restore(slots, counters));
    *state() = restored.unwrap_or_else(State::new);
    publish(state());
    restored.is_some()
}
/// The PlayerData a route can read back. Without these a fused mask is
/// invisible to a replay: `HK_SHOP_PURCHASES` says a row was bought and
/// nothing says what the fuse branch did with it, and the two counters are
/// what a run that stops partway through a set has to show instead.
#[no_mangle]
pub static mut HK_SHOP_MASKS: u32 = 0;
#[no_mangle]
pub static mut HK_SHOP_SHARDS: u32 = 0;
#[no_mangle]
pub static mut HK_SHOP_SOUL_RESERVE: u32 = 0;
#[no_mangle]
pub static mut HK_SHOP_FRAGMENTS: u32 = 0;
/// Takes the state it mirrors rather than reaching for the static: `Screen`
/// is handed the `State` to move, and a publisher that read the global instead
/// would be reporting a different board from the one the purchase landed in.
fn publish(s: &State) {
    unsafe {
        HK_SHOP_MASKS = u32::from(s.masks);
        HK_SHOP_SHARDS = u32::from(s.mask_shards);
        HK_SHOP_SOUL_RESERVE = u32::from(s.soul_reserve());
        HK_SHOP_FRAGMENTS = u32::from(s.vessel_fragments);
    }
    // `maxHealthBase` and the reserve feed the cached parameters.
    crate::hero_params::invalidate();
}
pub fn record() -> (u32, [u8; 6]) {
    state().record()
}
/// A pickup's piece of PlayerData: a shard, a fragment or a Rancid Egg.
pub fn pick_up(apply: impl FnOnce(&mut State)) {
    let s = state();
    apply(s);
    publish(s);
}
/// `PlayerData.maxHealthBase` composed onto the cooked no-charm parameters.
/// `hero_params` calls this ahead of `charms::hero`, which is the source's own
/// order: `PlayerData::MaxHealth` recomputes `maxHealth` as `maxHealthBase`
/// plus the equipped charm bonuses, so a charm bonus is added to the mask total
/// and never the other way round.
pub fn vitals(base: VitalParams) -> VitalParams {
    player_data(state(), base)
}
/// `PlayerData.MPReserveMax`, which `hero_params` puts in `HeroParams::reserve`. The
/// vessel stays `maxMP`: the reserve is a second pool behind it (`hk_sim::Vitals`).
pub fn soul_reserve() -> u16 {
    state().soul_reserve()
}
fn player_data(s: &State, mut base: VitalParams) -> VitalParams {
    // Composed once per change by `hero_params`; see the note over
    // `charms::compose` for why that matters.
    base.max_health = u16::from(s.masks);
    base
}

/// The hero body inside `Shop Region`'s own trigger, which is the
/// `Trigger2dEvent` its `Out Of Range`/`In Range` pair answers.
pub fn in_region(counter: &Counter, body: [i32; 4]) -> bool {
    let r = counter.region;
    r[0] <= body[2] && r[2] >= body[0] && r[1] <= body[3] && r[3] >= body[1]
}

/// One tick of the counter against the live wallet, returning the Geo the
/// purchase took. `wallet` is only what `CanBuy` compares against; the caller
/// moves the real wallet once, with `geo::World::take`, which is the port's
/// `HeroController::TakeGeo`. Keeping the deduction outside is what stops the
/// shelf and the wallet from both claiming to have charged for the same row.
///
/// Out of line and compiled for size: inlined into `frame::interact` it was 6.9 KB of resident code, and
/// outside the shops it does little (dev 8 MiB fit, 12-05). It lives in the shop's code module (host/code_modules.py
/// `shop`, which every counter's scene carries): `frame::interact` calls it only while that module is resident and
/// `idle` otherwise.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn tick(
    screen: &mut Screen,
    scene: usize,
    body: [i32; 4],
    eligible: bool,
    bits: u16,
    wallet: u32,
) -> u32 {
    let mut balance = wallet;
    let here = counter_of(scene);
    if let Some(counter) = here.filter(|_| !screen.open) {
        screen.counter = counter;
    }
    let active = COUNTERS[screen.counter]
        .needs
        .map_or(true, |f| state().bool_set(f, crate::charms::state()));
    // `DO SHOP OPEN` from the counter's own NPC (Salubra's `To Shop`): only for this scene's counter.
    screen.request = take_request() && here == Some(screen.counter) && active;
    #[cfg(not(test))]
    if screen.talk.is_some() {
        crate::dialogue::speech_input(&mut screen.previous, bits);
    }
    let event = screen.step(
        active && here == Some(screen.counter) && in_region(&COUNTERS[screen.counter], body),
        eligible,
        bits,
        &mut balance,
        state(),
        crate::charms::state(),
    );
    // Iselda's shelf: `Shop Anim`'s `Shop Start` and `shop_control`'s `Iselda` speak as it opens. Only
    // Room_mapper's bank holds the clips, so Sly's counter stays as quiet as before.
    #[cfg(not(test))]
    if event.closed {
        // SHOP STOP: `Talk Shop End`, `Shop End`.
        crate::npc_pose::play_in_scene(crate::npc_pose::SHOP_END);
    }
    #[cfg(not(test))]
    if event.opened {
        crate::npc_pose::play_in_scene(crate::npc_pose::SHOP_START);
        crate::scene_sfx::voice(&[crate::scene_sfx::ISELDA_SHOP_OPEN]);
        crate::scene_sfx::voice(&[crate::scene_sfx::ISELDA_SHOP_TALK_02]);
        // Salubra's `Extra Anim` answers the `Shop Region`'s SHOP START with `Salubra_Shop_Greet`; only
        // Room_Charm_Shop's bank holds it.
        crate::scene_sfx::voice(&[crate::scene_sfx::SALUBRA_SHOP_GREET]);
    }
    // `Item List Control`'s one-shots: a move is a select, the question going up or down a submit, a refusal
    // `Can't Buy`'s reject and a purchase `Thankyou`'s (both only in the shops' banks). Sly speaks as his shelf
    // opens (`Shop Open Voice`); only Room_shop's bank holds it.
    #[cfg(not(test))]
    {
        use crate::scene_sfx as sfx;
        if event.moved {
            crate::audio::ui_select();
        }
        if event.confirm || event.talk.is_some() {
            crate::audio::ui_confirm();
        }
        if event.refused {
            sfx::voice(&[sfx::SHOP_REJECT]);
        }
        if event.bought.is_some() {
            sfx::voice(&[sfx::SHOP_THANKYOU]);
        }
        if event.opened && screen.talk.is_none() {
            sfx::voice(&[sfx::SLY_SHOP_OPEN]);
        }
        match event.card {
            Some(Card::Shard(n, fused)) => crate::menu_text::shard_screen(n, fused),
            Some(Card::Vessel(n, fused)) => crate::menu_text::vessel_screen(n, fused),
            Some(Card::CharmTute) => crate::menu_text::charm_tute(),
            None => {}
        }
    }
    #[cfg(not(test))]
    if let Some(receipt) = event.bought {
        // `Update Map`: UpdateGameMap; `Get F Map` changed what is owned. `Pin Update` and a charm need
        // nothing more here (the map reads the pin fields as it draws).
        if receipt.delivered.update_map {
            crate::game_map::update_game_map();
        } else if receipt.delivered.first_map {
            crate::game_map::publish();
        }
        if receipt.delivered.charm.is_some() || receipt.delivered.notch {
            crate::charms::publish();
        }
        crate::persist::publish();
    }
    event.bought.map_or(0, |receipt| u32::from(receipt.paid))
}

/// `DO SHOP OPEN`: the counter's NPC asks for the shelf as its conversation ends (Salubra's `To Shop`). The next
/// `tick` in the same scene opens it without an UP, wherever the Knight stands in front of her.
static mut REQUEST: bool = false;
/// A counter's own conversation is up (the text panel needs its ornaments).
pub fn talking() -> bool {
    unsafe { HK_SHOP_TALK != 0 }
}
pub fn request_shelf() {
    unsafe {
        REQUEST = true;
    }
}
fn take_request() -> bool {
    unsafe { core::mem::replace(&mut *(&raw mut REQUEST), false) }
}
/// `tick` for a tick the shop module is not resident (no counter in this scene): the request is dropped as `tick`
/// drops it away from its counter, and the screen idles. Never pays.
pub fn idle(screen: &mut Screen, bits: u16) {
    let _ = take_request();
    screen.idle(bits, state(), crate::charms::state());
}

/// What one tick of the shelf did, in the terms `Shop Region` transitions in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Event {
    /// `Take Control`: the shelf went up and the Knight stopped being the
    /// player's to move.
    pub opened: bool,
    /// `Confirm Control` ran end to end. The Geo it took is `Receipt::paid`.
    pub bought: Option<Receipt>,
    /// `Regain Control`.
    pub closed: bool,
    /// `Move Up` / `Move Down`, or the confirm's cursor.
    pub moved: bool,
    /// `Can't Buy`: the press was refused (the two reject one-shots).
    pub refused: bool,
    /// `Menu Down` -> `Activate confirm`: the confirm went up, or back down to the list.
    pub confirm: bool,
    /// A conversation opened over the counter: the counter's intro or its sold-out lines (`TALKS` index).
    pub talk: Option<u8>,
    /// The screen the purchase raises after the shelf closes for it (`Close Shop Window`).
    pub card: Option<Card>,
}
/// What a purchase shows once the shelf has closed for it: the shard screen (shards held after it, or fused), the
/// fragment screen, or the first charm's tutorial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Card {
    Shard(u8, bool),
    Vessel(u8, bool),
    CharmTute,
}
/// The conversations a counter speaks itself: Sly's, Iselda's and Salubra's sold-out lines, Sly's second one
/// (`gaveSlykey`), then Sly's and Iselda's introductions (`Intro Msg`).
pub const TALK_NOSTOCK: [u8; 3] = [0, 1, 2];
pub const TALK_SLY_NOSTOCK_2: u8 = 3;
pub const TALK_INTRO: [Option<u8>; 3] = [Some(4), Some(5), None];
fn talk_pages(talk: u8) -> &'static [&'static [&'static str]] {
    match talk {
        0..=3 => crate::menu_text::NOSTOCK[usize::from(talk)],
        _ => crate::menu_text::INTROS[usize::from(talk - 4)],
    }
}
/// The bool each counter's `Intro Msg` waits on: `metSlyShop` and `metIselda`.
const INTRO_FIELD: [u8; 3] = [crate::player_data::MET_SLY_SHOP as u8, crate::player_data::find("metIselda") as u8, 0];
const GAVE_SLYKEY: u8 = crate::player_data::find("gaveSlykey") as u8;
const _: () = assert!(
    (crate::player_data::find("metIselda") as usize) < crate::player_data::COUNT
        && (crate::player_data::find("gaveSlykey") as usize) < crate::player_data::COUNT
);

/// The shelf as the player moves over it: a cursor, the last refusal and the
/// prompt marker that stands over the counter before any of it opens.
///
/// The source's own list scrolls a spawned row per item and `ShopItemStats`
/// colours a row it cannot afford; this keeps the cursor and the refusal, and
/// `presentation::panel` draws them in the port's shared text panel.
/// What a route can see of the counter. Without these the shop is a feature no
/// replay can prove: it has no position of its own to assert, because the Knight
/// stands still while the shelf is up, and a purchase moves only the wallet,
/// which a Geo rock also moves.
#[no_mangle]
pub static mut HK_SHOP_OPENED: u32 = 0;
#[no_mangle]
pub static mut HK_SHOP_CLOSED: u32 = 0;
#[no_mangle]
pub static mut HK_SHOP_PURCHASES: u32 = 0;
#[no_mangle]
pub static mut HK_SHOP_GEO_SPENT: u32 = 0;
/// The shelf is up right now, which is what says a close actually closed.
#[no_mangle]
pub static mut HK_SHOP_OPEN: u32 = 0;
/// The prompt is showing, so the trigger was reached even on a run that never
/// presses UP.
#[no_mangle]
pub static mut HK_SHOP_PROMPT: u32 = 0;
/// The `COUNTERS` row the shelf or its prompt is for, plus one (1 Sly, 2 Iselda, 3 Salubra); 0 when none is up.
#[no_mangle]
pub static mut HK_SHOP_COUNTER: u32 = 0;
/// `Get F Map`'s prompt is over the shelf.
#[no_mangle]
pub static mut HK_SHOP_FIRST_MAP: u32 = 0;
/// The purchase question is up (`Confirm Control`).
#[no_mangle]
pub static mut HK_SHOP_CONFIRM: u32 = 0;
/// A counter conversation is up: its `TALKS` index plus one, and its page.
#[no_mangle]
pub static mut HK_SHOP_TALK: u32 = 0;
#[no_mangle]
pub static mut HK_SHOP_TALK_PAGE: u32 = 0;
/// The `ITEMS` row under the shelf's cursor, plus one; 0 when no shelf is up.
#[no_mangle]
pub static mut HK_SHOP_ITEM: u32 = 0;

pub struct Screen {
    pub open: bool,
    /// The `COUNTERS` row the shelf (or its prompt) is for.
    pub counter: usize,
    /// `Get F Map` raised the first map's prompt over the shelf (`Map Input`).
    pub first_map: bool,
    pub row: usize,
    pub message: Option<Refusal>,
    pub last: Option<Receipt>,
    /// `In Range`: the hero body is inside the trigger and the prompt is up.
    pub prompt: bool,
    /// `DO SHOP OPEN` this tick (`tick` sets it from `request_shelf`).
    pub request: bool,
    /// Opened by `DO SHOP OPEN` rather than from the trigger: the source's `Re Init` walks the Knight to the
    /// counter, which the port does not, so this shelf does not close for the Knight standing outside the strip.
    anchored: bool,
    /// `Confirm Control`: the item waiting on Confirm (`confirm_yes`) or Cancel.
    pub confirm: Option<usize>,
    pub confirm_yes: bool,
    /// A conversation over the counter and its page; `talk_shelf` opens the shelf when it ends.
    pub talk: Option<(u8, u8)>,
    talk_shelf: bool,
    /// Ticks the shelf has been up (`UP_TICKS` and no further), and what is left of its way down.
    age: u8,
    down: u8,
    previous: u16,
    release: bool,
}
// The charm panel's own pad bits, taken from it rather than restated: a shop
// list and a charm list that disagreed about which button confirms would be a
// bug no test of either one on its own could see.
use crate::charms::{CIRCLE as BACK, CROSS as CONFIRM, DOWN, UP};
/// The nail, which the shelf never reads but must not release into. Held with
/// the rest below so a press that closed the shop cannot also swing it, which
/// is the same hold `npc_state::Convo` keeps for the conversation panel.
#[path = "page_buttons.rs"]
mod page_buttons;
#[cfg(test)]
const NAIL: u16 = 0x8000;
const ACTIONS: u16 = UP | DOWN | page_buttons::CONTINUE;
impl Screen {
    pub const fn new() -> Self {
        Self {
            open: false,
            counter: 0,
            first_map: false,
            row: 0,
            message: None,
            last: None,
            prompt: false,
            request: false,
            anchored: false,
            confirm: None,
            confirm_yes: true,
            talk: None,
            talk_shelf: false,
            age: 0,
            down: 0,
            previous: 0,
            release: false,
        }
    }
    /// Whether the shop window is on screen: the shelf (not a conversation over the counter), or it fading out.
    pub fn window(&self) -> bool {
        (self.open && self.talk.is_none()) || self.down != 0
    }
    /// True while the shelf, or the press that closed it, owns the pad.
    pub fn consumes_actions(&self) -> bool {
        self.open || self.release
    }
    /// Put the shelf away and hold whatever was pressed until it is released,
    /// the way `dialogue::cancel` does for a conversation panel.
    fn cancel(&mut self) {
        self.down = if self.open && self.talk.is_none() { DOWN_TICKS } else { 0 };
        self.open = false;
        self.anchored = false;
        self.first_map = false;
        self.confirm = None;
        self.talk = None;
        self.prompt = false;
        self.message = None;
        self.release = self.previous & ACTIONS != 0;
    }
    /// One tick of `Shop Region`. `in_region` is the hero body inside the
    /// counter trigger, `eligible` is the same grounded-and-unlocked test the
    /// NPC prompt answers, and `bits` is the held pad word rather than a
    /// pressed one, because the release hold has to watch a button stay down.
    /// Mirrors the live flags a replay reads, then runs the step. `step_inner`
    /// has several exits and catching each one separately is how one of them
    /// ends up not mirroring.
    pub fn step(
        &mut self,
        in_region: bool,
        eligible: bool,
        bits: u16,
        geo: &mut u32,
        state: &mut State,
        charms: &mut charms::State,
    ) -> Event {
        let event = self.step_inner(in_region, eligible, bits, geo, state, charms);
        self.mirror(state, charms);
        // A purchase is the only thing that moves the PlayerData above, so the
        // counters are republished here rather than every frame the counter is
        // on screen. `boot` publishes the record's own values.
        if event.bought.is_some() {
            publish(state);
        }
        event
    }
    /// The live flags a replay reads. Resident and out of line: the shop module's `step` and the resident `idle`
    /// both end with it.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn mirror(&self, state: &State, charms: &charms::State) {
        unsafe {
            HK_SHOP_OPEN = u32::from(self.open);
            HK_SHOP_PROMPT = u32::from(self.prompt);
            HK_SHOP_COUNTER = if self.open || self.prompt {
                self.counter as u32 + 1
            } else {
                0
            };
            HK_SHOP_FIRST_MAP = u32::from(self.first_map);
            HK_SHOP_CONFIRM = u32::from(self.confirm.is_some());
            HK_SHOP_TALK = self.talk.map_or(0, |(t, _)| u32::from(t) + 1);
            HK_SHOP_TALK_PAGE = self.talk.map_or(0, |(_, p)| u32::from(p) + 1);
            HK_SHOP_ITEM = if self.open && self.talk.is_none() {
                state.shelf(&COUNTERS[self.counter], charms).nth(self.row).map_or(0, |i| i as u32 + 1)
            } else {
                0
            };
        }
    }
    /// What `step` does in a scene without a counter (in_region false, no `DO SHOP OPEN`), for a tick the shop
    /// module is not resident: the pad memory and the release hold move on, a shelf not anchored to its counter
    /// closes (a scene change takes it, as `step_inner` does), and the flags are mirrored.
    pub fn idle(&mut self, bits: u16, state: &State, charms: &charms::State) {
        self.request = false;
        self.down = 0;
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
        if !self.open {
            self.prompt = false;
        } else if !self.anchored {
            self.cancel();
            unsafe {
                HK_SHOP_CLOSED += 1;
            }
        }
        self.mirror(state, charms);
    }
    fn step_inner(
        &mut self,
        in_region: bool,
        eligible: bool,
        bits: u16,
        geo: &mut u32,
        state: &mut State,
        charms: &mut charms::State,
    ) -> Event {
        let pressed = bits & !self.previous;
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
        let mut event = Event::default();
        self.down = self.down.saturating_sub(1);
        if !self.open {
            self.age = 0;
            self.prompt = in_region && eligible && !self.release;
            // `In Range` listens for either vertical press, like npc_control. `DO SHOP OPEN` needs neither.
            let requested = core::mem::take(&mut self.request);
            if requested || (self.prompt && pressed & (UP | DOWN) != 0) {
                self.anchored = requested;
                self.open = true;
                self.row = 0;
                unsafe {
                    HK_SHOP_OPENED += 1;
                }
                self.message = None;
                self.last = None;
                self.prompt = false;
                self.confirm = None;
                event.opened = true;
                // `Intro Msg`: the counter introduces its keeper once (`metSlyShop`, `metIselda`); `Stock?`'s
                // `NO STOCK`: an empty shelf is a conversation instead (`Choose Convo`).
                let intro = TALK_INTRO[self.counter].filter(|_| !fields::get(INTRO_FIELD[self.counter]));
                if let Some(talk) = intro {
                    fields::set(INTRO_FIELD[self.counter]);
                    #[cfg(not(test))]
                    crate::dialogue::met_at_counter(COUNTERS[self.counter].scene);
                    self.talk = Some((talk, 0));
                    self.talk_shelf = true;
                } else if state.shelf(&COUNTERS[self.counter], charms).count() == 0 {
                    let talk = if self.counter == 0 && fields::get(GAVE_SLYKEY) {
                        TALK_SLY_NOSTOCK_2
                    } else {
                        TALK_NOSTOCK[self.counter]
                    };
                    self.talk = Some((talk, 0));
                    self.talk_shelf = false;
                }
                event.talk = self.talk.map(|(t, _)| t);
            }
            return event;
        }
        let counter = &COUNTERS[self.counter];
        // The conversation runs to CONVO_FINISH before handing control to the shelf.
        if let Some((talk, page)) = self.talk {
            let last = page as usize + 1 >= talk_pages(talk).len();
            if (!in_region && !self.anchored) || (pressed & page_buttons::CONTINUE != 0 && last && !self.talk_shelf) {
                self.cancel();
                event.closed = true;
                unsafe {
                    HK_SHOP_CLOSED += 1;
                }
            } else if pressed & page_buttons::CONTINUE != 0 {
                self.talk = if last { None } else { Some((talk, page + 1)) };
                event.moved = true;
            }
            return event;
        }
        // `Map Input`: ListenForMenuActions, submit or cancel, then `Prompt Down` and back to the shelf.
        if self.first_map {
            if !in_region && !self.anchored {
                self.cancel();
                event.closed = true;
                unsafe {
                    HK_SHOP_CLOSED += 1;
                }
            } else if pressed & (CONFIRM | BACK) != 0 {
                self.first_map = false;
            }
            return event;
        }
        let here = in_region || self.anchored;
        // The window and the list come up before a press counts.
        if self.age < UP_TICKS && here {
            self.age += 1;
            return event;
        }
        let rows = state.shelf(counter, charms).count();
        // `BuildItemList` spawns no row when nothing is listed, so a shelf the
        // player has emptied closes rather than standing there blank. Leaving
        // the trigger closes it too: the Knight cannot walk out while the shelf
        // owns him, so the only way out of it is a death, a hazard respawn or a
        // scene change, and each of those should take the shelf with it the way
        // `dialogue::cancel` takes a conversation.
        if rows == 0 || !here || (pressed & BACK != 0 && self.confirm.is_none()) {
            self.cancel();
            event.closed = true;
            unsafe {
                HK_SHOP_CLOSED += 1;
            }
            return event;
        }
        // `Confirm Control`: Up and Down move between Confirm and Cancel, Circle is Cancel.
        if let Some(index) = self.confirm {
            if pressed & (UP | DOWN) != 0 {
                self.confirm_yes = !self.confirm_yes;
                event.moved = true;
            } else if pressed & BACK != 0 || (pressed & CONFIRM != 0 && !self.confirm_yes) {
                self.confirm = None;
                event.confirm = true;
            } else if pressed & CONFIRM != 0 {
                self.confirm = None;
                let first_charm = charms_owned(charms) == 0;
                match state.buy(index, geo, charms) {
                    Ok(receipt) => {
                        self.last = Some(receipt);
                        self.message = None;
                        event.bought = Some(receipt);
                        self.first_map = receipt.delivered.first_map;
                        unsafe {
                            HK_SHOP_PURCHASES += 1;
                            HK_SHOP_GEO_SPENT += u32::from(receipt.paid);
                        }
                        // The bought row left the shelf, so keeping the cursor
                        // where it was would move it onto whatever slid up.
                        self.row = self.row.saturating_sub(1);
                        // `Heart Piece`, `Vessel Fragment` and the first `Charm`: `Close Shop Window`, then the
                        // piece's screen or the charm tutorial.
                        event.card = match State::item(index).delivery {
                            Delivery::MaskShard => Some(Card::Shard(state.mask_shards, receipt.delivered.masks > 0)),
                            Delivery::VesselFragment => {
                                Some(Card::Vessel(state.vessel_fragments, receipt.delivered.soul_reserve > 0))
                            }
                            Delivery::Charm(_) if first_charm => Some(Card::CharmTute),
                            _ => None,
                        };
                        if event.card.is_some() {
                            self.cancel();
                            event.closed = true;
                            unsafe {
                                HK_SHOP_CLOSED += 1;
                            }
                        }
                    }
                    Err(refusal) => {
                        self.message = Some(refusal);
                        event.refused = true;
                    }
                }
            }
            return event;
        }
        // A purchase shortens the shelf under the cursor, and so does arriving
        // with a bought row already gone.
        self.row = self.row.min(rows - 1);
        if pressed & DOWN != 0 {
            self.row = (self.row + 1) % rows;
            self.message = None;
            event.moved = rows > 1;
        } else if pressed & UP != 0 {
            self.row = (self.row + rows - 1) % rows;
            self.message = None;
            event.moved = rows > 1;
        }
        // `Check Can Buy`: a row the wallet or the charm count cannot meet is refused before the question.
        if pressed & CONFIRM != 0 {
            let index = state
                .shelf(counter, charms)
                .nth(self.row)
                .expect("cursor is inside the shelf");
            match state.can_buy(index, *geo, charms) {
                Ok(_) => {
                    self.confirm = Some(index);
                    self.confirm_yes = true;
                    self.message = None;
                    event.confirm = true;
                }
                Err(refusal) => {
                    self.message = Some(refusal);
                    event.refused = true;
                }
            }
        }
        event
    }
}

/// Rows of the shelf shown over and under the chosen one. `Item List Control` slides the list so the chosen item sits
/// on the `selector` (list y 0.17 + item x 1.5 against the selector's 0.22, `yDistance` 1.5), and the window's masks
/// cut the list at y 2.90 (`shop_mask_top`, 72 px at 38.5 px a unit, x1.539, centred at 4.34) and -4.88
/// (`shop_mask_bottom`, 64 px at 38.27, x1.539, centred at -6.16): one row shows above the chosen one and three under it.
pub const ROWS_ABOVE: usize = 1;
pub const ROWS_BELOW: usize = 3;
/// Rows of the shelf on screen at once, which is what the panel's glyph budget counts. An arrow stands where more
/// follow.
pub const VISIBLE: usize = ROWS_ABOVE + 1 + ROWS_BELOW;
/// The shelf's way up, in ticks: `Shop Menu`'s `shop_control` fades the window up (0.15 s), then the list (0.1 s), and
/// `Activate` waits 0.2 s more before a press counts.
const UP_TICKS: u8 = 27;
/// The window fading out behind a shelf that closed.
const DOWN_TICKS: u8 = 12;
/// Drawn glyphs, which is what the shared panel budget counts: `dialogue::text`
/// spends a slot per non-space byte.
const fn glyphs(text: &str) -> usize {
    let (bytes, mut i, mut drawn) = (text.as_bytes(), 0, 0);
    while i < bytes.len() {
        if bytes[i] != b' ' && bytes[i] != b'\n' {
            drawn += 1;
        }
        i += 1;
    }
    drawn
}
const fn widest_description() -> usize {
    let (mut i, mut most) = (0, 0);
    while i < ITEM_COUNT {
        let total = glyphs(ITEMS[i].text);
        if total > most {
            most = total;
        }
        i += 1;
    }
    most
}
const fn widest_footer() -> usize {
    // Every refusal replaces the footer, so the budget holds the widest of them.
    let all = [
        Refusal::NotListed,
        Refusal::TooPoor,
        Refusal::NotEnoughCharms,
    ];
    let (mut i, mut most) = (0, 0);
    while i < all.len() {
        let width = glyphs(all[i].message());
        if width > most {
            most = width;
        }
        i += 1;
    }
    most
}
/// The `n` widest names together: no shelf shows the same row twice.
const fn widest_names(n: usize) -> usize {
    let (mut taken, mut total, mut k) = ([false; ITEM_COUNT], 0, 0);
    while k < n && k < ITEM_COUNT {
        let (mut i, mut best, mut at) = (0, 0, ITEM_COUNT);
        while i < ITEM_COUNT {
            let width = glyphs(ITEMS[i].name);
            if !taken[i] && (at == ITEM_COUNT || width > best) {
                best = width;
                at = i;
            }
            i += 1;
        }
        taken[at] = true;
        total += best;
        k += 1;
    }
    total
}
/// Digits of the dearest row's price (a discount only lowers one).
const fn widest_price() -> usize {
    let (mut i, mut most) = (0, 0);
    while i < ITEM_COUNT {
        let (mut cost, mut digits) = (ITEMS[i].cost, 1);
        while cost >= 10 {
            cost /= 10;
            digits += 1;
        }
        if digits > most {
            most = digits;
        }
        i += 1;
    }
    most
}
/// An upper bound on one frame of the window: the widest description, the widest name or the refusal that takes its
/// place, and `VISIBLE` rows of a coin, the dearest price and a charm's pegs.
const fn widest_ne() -> usize {
    let (mut i, mut most) = (0, 0);
    while i < crate::menu_text::NOTCH_NE.len() {
        let (mut line, mut total) = (0, 0);
        while line < crate::menu_text::NOTCH_NE[i].len() {
            total += glyphs(crate::menu_text::NOTCH_NE[i][line]);
            line += 1;
        }
        if total > most {
            most = total;
        }
        i += 1;
    }
    most + 2 + glyphs(crate::menu_text::CHARMS_REMAINING)
}
const fn max(a: usize, b: usize) -> usize {
    if a > b {
        a
    } else {
        b
    }
}
/// The most notches a charm on a shelf costs, drawn as a peg each after its name.
const NOTCH_PEGS: usize = 6;
/// The window's own pieces: its two borders, the figurehead and the two arrows.
const PIECES: usize = 9;
const PANEL_GLYPHS: usize = max(widest_description(), widest_ne())
    + max(widest_names(1), widest_footer())
    + VISIBLE * (1 + widest_price() + NOTCH_PEGS)
    + PIECES;
/// `dialogue::prepare` has already drawn the HUD wallet by the time the panel
/// composes, and `dialogue::text` panics rather than truncating, so the two
/// together have to fit. A longer cooked description would fail here instead of
/// on whichever row a player happened to select.
const HUD_GLYPHS: usize = glyphs("Geo") + 10;
const _: () = assert!(PANEL_GLYPHS + HUD_GLYPHS <= crate::dialogue::CAP);

#[cfg(not(test))]
mod presentation {
    use super::*;
    use crate::dialogue::{panel_number, panel_prompt, panel_text, panel_width, ramp};
    use crate::shop_art as art;
    /// The shelf, or the prompt marker that stands over the counter before it
    /// opens. Composes after `dialogue::prepare`, which leaves the box count at
    /// zero whenever no tablet, conversation or bench prompt is up, so the
    /// frame below is the only one on screen. It has already drawn the wallet
    /// inside this box, at the HUD's own place, so the shelf does not draw a
    /// second copy of the number the player is about to spend.
    // Never inlined: `main` is one 611-line function whose generated code sits
    // against the 128 KB a MIPS PC16 branch reaches, and absorbing a body this
    // size pushes a branch out of range. The assembler reports only "out of
    // range PC16 fixup" when that happens, naming nothing.
    #[inline(never)]
    pub fn prepare(screen: &Screen, camera: (i32, i32), paused: bool) {
        if paused {
            return;
        }
        let counter = &COUNTERS[screen.counter];
        if !screen.open && screen.down == 0 {
            if screen.prompt {
                panel_prompt(camera, counter.marker, counter.prompt);
            }
            return;
        }
        // `Get F Map`'s prompt, over the shelf until `Map Input` hears confirm or cancel.
        if screen.first_map {
            crate::mapper::first_map_prompt();
            return;
        }
        // The counter's own conversation (its intro, or sold out) in the conversation panel.
        if let Some((talk, page)) = screen.talk {
            let pages = talk_pages(talk);
            crate::dialogue::panel_lines(pages[usize::from(page)], usize::from(page) + 1 < pages.len());
            return;
        }
        let state = state();
        let charms = crate::charms::state();
        let at = screen.counter;
        let closing = !screen.open;
        // The window, then the list a tenth of a second behind it (`shop_control`); both go down together.
        let (window, list) = if closing {
            let left = ramp(screen.down, 0, DOWN_TICKS);
            (left, left)
        } else {
            (ramp(screen.age, 0, 9), ramp(screen.age, 9, 6))
        };
        crate::dialogue::soft_board(
            [LEFT - 4, LEFT + 10, LEFT + WIDE - 10, LEFT + WIDE + 4],
            [TOP - 6, TOP + 18, 216, 240],
            (200 * u16::from(window) / 128) as u8,
        );
        crate::dialogue::set_fade(window);
        if art::prepared() {
            // `InvAnimateUpAndDown`: the borders unfurl over 0.45 s as the window comes up, the figurehead 0.35 s later.
            let unfurled = if closing { window } else { ramp(screen.age, 0, UP_TICKS) };
            art::border(0, LEFT, TOP, WIDE, unfurled);
            art::border(1, LEFT, BOTTOM, WIDE, unfurled);
            if closing || screen.age >= HEAD_TICKS {
                art::head(at, MIDDLE, TOP + 22);
            }
        }
        crate::dialogue::set_fade(list);
        if let Some(index) = screen.confirm {
            confirm(at, index, u32::from(state.price(index, charms)), screen.confirm_yes);
        } else if let Some(index) = rows(state, charms, counter, at, screen.row) {
            let item = State::item(index);
            let title = screen.message.map_or(item.name, |refusal| refusal.message());
            if screen.message.is_some() {
                panel_text(DESC_MID - panel_width(title) / 2, NAME_Y, title);
            } else {
                crate::dialogue::caps_text(DESC_MID - crate::dialogue::caps_width(title) / 2, NAME_Y, title, 0x80);
            }
            let short = u32::from(item.charms_required).saturating_sub(charms_owned(charms));
            // `Charms Required?`: below the count, the `_NE` description and how many more (`CHARMS_REMAINING`).
            let ne = [5u8, 10, 18, 25].iter().position(|&n| n == item.charms_required).filter(|_| short > 0);
            if let Some(k) = ne {
                not_enough(k, short);
            } else {
                for (i, line) in hk_sim::ascii::split(item.text, b'\n').enumerate() {
                    panel_text(TEXT_X, TEXT_Y + i as i16 * PITCH, line);
                }
            }
        }
        crate::dialogue::set_fade(128);
    }
    /// The source's window (`Shop Menu`, 11.84 units) holds the list on its left and the chosen item's name and
    /// description on its right: `Item desc` is 6.04 units wide (51% of the window) and starts 5.25 units in, the list
    /// keeping the rest. The panel font is larger against the screen than the source's text, so a description column
    /// that keeps nine lines (host/shops.py DESC_WIDTH, DESC_LINES) is 160 px, and the window keeps the source's split
    /// around it at the width the screen allows. Its borders are the cooked ones, widened (`art::border`).
    const WIDE: i16 = 312;
    const LEFT: i16 = (320 - WIDE) / 2;
    const MIDDLE: i16 = LEFT + WIDE / 2;
    const TOP: i16 = 20;
    const BOTTOM: i16 = 240 - art::BORDER_BOTTOM_H;
    const HEAD_TICKS: u8 = 21;
    /// The description column: its left edge, width and middle.
    const DESC_W: i16 = 160;
    const TEXT_X: i16 = LEFT + WIDE - 10 - DESC_W;
    const DESC_MID: i16 = TEXT_X + DESC_W / 2;
    const PITCH: i16 = 12;
    /// The rails inside the cooked borders (data/shop_art.rs): the top one 17 rows into its piece, under the notch, and
    /// the bottom one 26 rows into its piece, above the pendant; only the corner curls hang past them.
    const INNER_TOP: i16 = TOP + 17;
    const INNER_BOTTOM: i16 = BOTTOM + 26;
    /// The name near the top rail, as `Item name` is, and the description's nine lines under it.
    const NAME_Y: i16 = INNER_TOP + 15;
    const TEXT_Y: i16 = NAME_Y + 20;
    /// The list column (left of the description) and its middle; the chosen row's line and the rows' pitch. The source's
    /// `selector` is not level with `Item name`: it sits 3.24 units under it (`Item name` centred at y 3.46, the
    /// selector at 0.22), 2.16 of the list's 1.5 unit pitches, so the chosen row is two pitches under the name, level
    /// with the description's first lines (`Item desc` tops at y 1.09).
    const LIST_LEFT: i16 = LEFT + 10;
    const LIST_RIGHT: i16 = TEXT_X - 8;
    const LIST_MID: i16 = (LIST_LEFT + LIST_RIGHT) / 2;
    const ROW_PITCH: i16 = 20;
    const ROW_Y: i16 = NAME_Y + 2 * ROW_PITCH;
    const ABOVE: i16 = ROWS_ABOVE as i16;
    const BELOW: i16 = ROWS_BELOW as i16;
    const _: () = assert!(
        TEXT_Y + 9 * PITCH < INNER_BOTTOM - 4
            && ROW_Y - ABOVE * ROW_PITCH - 11 > INNER_TOP
            && ROW_Y + (BELOW + 1) * ROW_PITCH + (art::ARROW_H as i16) < INNER_BOTTOM
    );
    /// `Activate confirm`: the item, its price, `SHOP_PURCHASE_CONFIRM` over Confirm and Cancel.
    #[inline(never)]
    fn confirm(counter: usize, index: usize, price: u32, on_yes: bool) {
        let [ask, yes, no] = crate::menu_text::PURCHASE_CONFIRM;
        let name = State::item(index).name;
        if art::prepared() {
            art::icon(counter, index, MIDDLE - 16, 56, 32, 0x80);
        }
        crate::dialogue::caps_text(MIDDLE - crate::dialogue::caps_width(name) / 2, 96, name, 0x80);
        cost(MIDDLE - 18, 114, price);
        panel_text(MIDDLE - panel_width(ask) / 2, 140, ask);
        for (i, label) in [yes, no].iter().enumerate() {
            let y = 164 + i as i16 * 18;
            if (i == 0) == on_yes {
                crate::dialogue::glow(MIDDLE - 50, MIDDLE + 50, y, 16, crate::dialogue::faded(0x50));
            }
            panel_text(MIDDLE - panel_width(label) / 2, y, label);
        }
    }
    /// The coin and a price.
    fn cost(x: i16, y: i16, price: u32) {
        crate::dialogue::coin(x, y + 1);
        panel_number(x + 15, y, price);
    }
    /// The chosen row and its neighbours, the glow the `selector` stands for and the arrows over and under them where
    /// more follow. Returns the chosen item. Its own call, given the state rather than reading the static, for the
    /// reason `row` gives.
    #[inline(never)]
    fn rows(
        state: &State,
        charms: &crate::charms::State,
        counter: &Counter,
        at: usize,
        cursor: usize,
    ) -> Option<usize> {
        crate::dialogue::glow(LIST_LEFT + 4, LIST_RIGHT - 4, ROW_Y - 2, ROW_PITCH, crate::dialogue::faded(0x50));
        let mut selected = None;
        let mut below = false;
        for (n, index) in state.shelf(counter, charms).enumerate() {
            let step = n as i16 - cursor as i16;
            if step == 0 {
                selected = Some(index);
            }
            if (-ABOVE..=BELOW).contains(&step) {
                row(at, ROW_Y + step * ROW_PITCH, index, state.price(index, charms), step == 0);
            }
            below |= step > BELOW;
        }
        if art::prepared() {
            if cursor > ROWS_ABOVE {
                art::arrow(at, 0, LIST_MID, ROW_Y - ABOVE * ROW_PITCH - 11);
            }
            if below {
                art::arrow(at, 1, LIST_MID, ROW_Y + (BELOW + 1) * ROW_PITCH - 3);
            }
        }
        selected
    }
    /// One shelf row: the item's sprite, the listed price, so Defender's Crest would show its discount rather than the
    /// sheet value the row was cooked with, and a charm's notch cost (`Notch Display?`, a peg a notch). Kept out of
    /// `rows`'s loop: inlined there, the loop's codegen hoists a `.data` HI16 into a branch delay slot that the
    /// shared module publisher pairs with the wrong LO16 ("HI16 target bounds").
    #[inline(never)]
    fn row(counter: usize, y: i16, index: usize, price: u16, chosen: bool) {
        let item = State::item(index);
        if art::prepared() {
            art::icon(counter, index, LIST_MID - 60, y, 16, if chosen { 0x80 } else { 0x50 });
        }
        cost(LIST_MID - 36, y, u32::from(price));
        if let Delivery::Charm(c) = item.delivery {
            for k in 0..usize::from(crate::charms::State::charm(c).cost).min(NOTCH_PEGS) {
                crate::dialogue::panel_text_gain(LIST_MID + 12 + k as i16 * 8, y, "o", 0x60);
            }
        }
    }
    /// `Charms Required?`'s `_NE` description, then how many more charms (`CHARMS_REMAINING`) on its last line.
    #[inline(never)]
    fn not_enough(k: usize, short: u32) {
        let mut y = TEXT_Y;
        for line in crate::menu_text::NOTCH_NE[k].iter().filter(|l| !l.is_empty()) {
            panel_text(TEXT_X, y, line);
            y += PITCH;
        }
        panel_number(TEXT_X, y, short);
        let mut digits = [0u8; psx_math::fmt::U32_DEC_MAX];
        let n = psx_math::fmt::u32_dec(&mut digits, short);
        panel_text(TEXT_X + panel_width(n) + panel_width(" "), y, crate::menu_text::CHARMS_REMAINING);
    }
}
#[cfg(not(test))]
pub use presentation::prepare;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charms::State as Charms;
    const SLY: usize = 0;

    /// The cooked row that sets a named PlayerData bool, so a test names an
    /// item the way the source does rather than by a position that could move.
    fn find(field: &str) -> usize {
        let slot = FLAG_NAMES
            .iter()
            .position(|&n| n == field)
            .unwrap_or_else(|| panic!("{field} is not a cooked shop bool"));
        (0..ITEM_COUNT)
            .find(|&i| ITEMS[i].sets == Flag::Slot(slot))
            .unwrap_or_else(|| panic!("no shop row sets {field}"))
    }
    /// A rich Knight who has met both keepers, so a counter opens on its shelf rather than its `Intro Msg`.
    fn rich() -> (u32, State, Charms) {
        fields::set(INTRO_FIELD[SLY]);
        fields::set(INTRO_FIELD[ISELDA]);
        (100_000, State::new(), Charms::new())
    }

    #[test]
    fn the_shelf_is_what_build_item_list_would_have_spawned() {
        let (_, state, charms) = rich();
        // Sly opens on the base list, and the second mask shard is behind the
        // first, so it is not on the shelf until the first is bought.
        assert_eq!(state.stock(&COUNTERS[SLY], &charms), BASE_STOCK);
        assert!(
            !state.listed(find("slyShellFrag2"), &charms),
            "a required bool must gate its row"
        );
        assert!(state.listed(find("slyShellFrag1"), &charms));
        assert_eq!(
            state.shelf(&COUNTERS[SLY], &charms).count(),
            BASE_STOCK.len() - 1
        );
        assert!(state
            .shelf(&COUNTERS[SLY], &charms)
            .all(|i| BASE_STOCK.contains(&(i as u8))));
    }

    #[test]
    fn the_alternate_list_arrives_with_slys_key() {
        let (_, state, charms) = rich();
        let mut owned = Charms::new();
        assert_eq!(state.stock(&COUNTERS[SLY], &charms), BASE_STOCK);
        for &flag in ALTERNATE_WHEN {
            let mut with = state;
            with.set_bool(flag, &mut owned);
            assert_eq!(
                with.stock(&COUNTERS[SLY], &charms),
                ALTERNATE_STOCK,
                "{flag:?} did not swap the list"
            );
        }
        assert!(ALTERNATE_STOCK.len() > BASE_STOCK.len());
        // Everything the base list sold is still sold; the key only adds rows.
        for index in BASE_STOCK {
            assert!(ALTERNATE_STOCK.contains(index));
        }
    }

    #[test]
    fn a_purchase_pays_the_sheet_price_and_leaves_the_shelf() {
        let (mut geo, mut state, mut charms) = rich();
        let lantern = find("hasLantern");
        assert_eq!(
            State::item(lantern).cost,
            1800,
            "the Lantern serializes 1500 and sells for 1800"
        );
        let receipt = state
            .buy(lantern, &mut geo, &mut charms)
            .expect("affordable");
        assert_eq!(receipt.paid, 1800);
        assert_eq!(geo, 100_000 - 1800);
        assert!(
            !state.listed(lantern, &charms),
            "a bought item is never listed again"
        );
        assert_eq!(
            state.buy(lantern, &mut geo, &mut charms),
            Err(Refusal::NotListed)
        );
        assert_eq!(geo, 100_000 - 1800, "a refused purchase moves no Geo");
    }

    #[test]
    fn insufficient_funds_refuse_before_anything_moves() {
        let (_, mut state, mut charms) = rich();
        let lantern = find("hasLantern");
        let mut geo = 1799;
        assert_eq!(
            state.buy(lantern, &mut geo, &mut charms),
            Err(Refusal::TooPoor)
        );
        assert_eq!(geo, 1799);
        assert!(state.listed(lantern, &charms));
        geo = 1800;
        assert!(state.buy(lantern, &mut geo, &mut charms).is_ok());
        assert_eq!(geo, 0, "exactly the price is enough, as CanBuy's >= says");
    }

    #[test]
    fn a_charm_purchase_lands_in_the_charm_inventory() {
        let (mut geo, mut state, mut charms) = rich();
        let row = (0..ITEM_COUNT)
            .find(|&i| matches!(ITEMS[i].delivery, Delivery::Charm(_)))
            .expect("Sly sells charms");
        let Delivery::Charm(charm) = State::item(row).delivery else {
            unreachable!()
        };
        assert!(!charms.owns(charm));
        let receipt = state.buy(row, &mut geo, &mut charms).expect("affordable");
        assert_eq!(receipt.delivered.charm, Some(charm));
        assert!(
            charms.owns(charm),
            "the transaction's own bool is gotCharm_N"
        );
        assert_eq!(
            charms_owned(&charms),
            1,
            "charmsOwned counts the set it just joined"
        );
        // And the row is gone, because its bool and the charm's are the same one.
        assert!(!state.listed(row, &charms));
    }

    /// Every row of a list with a given delivery, in source order.
    fn rows_delivering(list: &'static [u8], kind: Delivery) -> impl Iterator<Item = usize> {
        list.iter()
            .map(|&i| i as usize)
            .filter(move |&i| State::item(i).delivery == kind)
    }

    #[test]
    fn shards_and_fragments_fuse_on_the_counts_the_source_fuses_on() {
        let (mut geo, mut state, mut charms) = rich();
        state.set_bool(ALTERNATE_WHEN[0], &mut charms);
        let shards = rows_delivering(ALTERNATE_STOCK, Delivery::MaskShard).count() as u8;
        assert_eq!(
            shards, SHARDS_PER_MASK,
            "Sly sells a whole mask across four rows"
        );
        let mut masks = 0;
        for (bought, row) in rows_delivering(ALTERNATE_STOCK, Delivery::MaskShard).enumerate() {
            masks += state
                .buy(row, &mut geo, &mut charms)
                .expect("affordable")
                .delivered
                .masks;
            let last = bought as u8 + 1 == SHARDS_PER_MASK;
            assert_eq!(
                masks,
                u8::from(last),
                "a mask arrives only on the fourth shard"
            );
            assert_eq!(state.mask_shards, if last { 0 } else { bought as u8 + 1 });
        }
        assert_eq!(state.masks, STARTING_MASKS + 1);
        let fragments = rows_delivering(ALTERNATE_STOCK, Delivery::VesselFragment).count() as u8;
        // Sly sells two of the three a vessel needs, so nothing fuses here.
        assert_eq!(fragments, FRAGMENTS_PER_VESSEL - 1);
        let mut soul = 0;
        for row in rows_delivering(ALTERNATE_STOCK, Delivery::VesselFragment) {
            soul += state
                .buy(row, &mut geo, &mut charms)
                .expect("affordable")
                .delivered
                .soul_reserve;
        }
        assert_eq!(soul, 0);
        assert_eq!(state.vessel_fragments, FRAGMENTS_PER_VESSEL - 1);
    }

    #[test]
    fn the_discount_truncates_the_way_the_float_cast_does() {
        // The cast truncates, so 999 discounts to 799 and not to 800. The cook
        // is what checks this against the float for every shipped price; these
        // pin the integer identity itself, including at the ends of the range.
        assert_eq!(discounted(100), 80);
        assert_eq!(discounted(999), 799);
        assert_eq!(discounted(1), 0);
        assert_eq!(discounted(u16::MAX), 52428);
        // Sly marks nothing with dungDiscount, so no price in this shop moves.
        assert!(!(0..ITEM_COUNT).any(|i| State::item(i).dung_discount));
        let (_, state, charms) = rich();
        for index in 0..ITEM_COUNT {
            assert_eq!(state.price(index, &charms), State::item(index).cost);
        }
    }

    /// One frame at the counter, with the pad word held rather than pressed.
    fn tick(
        screen: &mut Screen,
        bits: u16,
        geo: &mut u32,
        state: &mut State,
        charms: &mut Charms,
    ) -> Event {
        // The window is up: `the_window_comes_up_before_a_press_counts` is what covers the wait.
        screen.age = UP_TICKS;
        screen.step(true, true, bits, geo, state, charms)
    }
    /// CONFIRM on the row, then CONFIRM on `Confirm` in the question it raises.
    fn buy(screen: &mut Screen, geo: &mut u32, state: &mut State, charms: &mut Charms) -> Event {
        tick(screen, 0, geo, state, charms);
        let asked = tick(screen, CONFIRM, geo, state, charms);
        if screen.confirm.is_none() {
            return asked;
        }
        tick(screen, 0, geo, state, charms);
        tick(screen, CONFIRM, geo, state, charms)
    }
    /// Standing in the trigger and pressing UP, which is the whole way in.
    fn open(screen: &mut Screen, geo: &mut u32, state: &mut State, charms: &mut Charms) -> Event {
        tick(screen, 0, geo, state, charms);
        tick(screen, UP, geo, state, charms)
    }

    #[test]
    fn the_counter_trigger_raises_the_prompt_and_down_opens_the_shelf() {
        let (mut geo, mut state, mut charms) = rich();
        let mut screen = Screen::new();
        // Out of the trigger there is no prompt, and UP there opens nothing.
        assert!(
            !screen
                .step(false, true, UP, &mut geo, &mut state, &mut charms)
                .opened
        );
        assert!(!screen.prompt && !screen.open);
        // Inside it but not free to act: `can_inspect` is what the NPC prompt
        // answers too, so a Knight mid-attack or mid-fall gets no prompt.
        screen.step(true, false, 0, &mut geo, &mut state, &mut charms);
        assert!(!screen.prompt);
        screen.step(true, true, 0, &mut geo, &mut state, &mut charms);
        assert!(screen.prompt && !screen.open);
        assert!(tick(&mut screen, DOWN, &mut geo, &mut state, &mut charms).opened);
        assert!(screen.open && !screen.prompt && screen.consumes_actions());
    }

    #[test]
    fn the_window_comes_up_before_a_press_counts() {
        let (mut geo, mut state, mut charms) = rich();
        let mut screen = Screen::new();
        open(&mut screen, &mut geo, &mut state, &mut charms);
        screen.age = 0;
        for tick in 0..UP_TICKS {
            let bits = if tick % 2 == 0 { BACK } else { 0 };
            assert!(!screen.step(true, true, bits, &mut geo, &mut state, &mut charms).closed);
        }
        screen.step(true, true, 0, &mut geo, &mut state, &mut charms);
        assert!(screen.window());
        assert!(screen.step(true, true, BACK, &mut geo, &mut state, &mut charms).closed);
        for _ in 0..DOWN_TICKS {
            assert!(screen.window());
            screen.step(true, true, 0, &mut geo, &mut state, &mut charms);
        }
        assert!(!screen.window());
    }

    #[test]
    fn the_cooked_trigger_is_the_one_the_hero_body_can_stand_in() {
        // Q16 world units, the same as world::Gate. The strip is the floor in
        // front of the counter, so a hero body standing on that floor overlaps
        // it and one standing a room away does not.
        let sly = &COUNTERS[SLY];
        assert_eq!(sly.scene, 45);
        assert_eq!(counter_of(45), Some(SLY));
        assert_eq!(counter_of(46), None);
        let region = sly.region;
        assert!(region[0] < region[2] && region[1] < region[3]);
        let at = |x: i32, y: i32| [x - 16384, y - 91136, x + 16384, y - 7168];
        let middle = (region[0] + region[2]) / 2;
        // The Room_shop floor is at world y 5, so a Knight standing on it has
        // his feet there and his body reaches up past the strip.
        assert!(in_region(sly, at(middle, 5 * 65536 + 91136)));
        assert!(!in_region(sly, at(region[0] - 65536, 5 * 65536 + 91136)));
        // And a Knight four world units above the floor is over it, not in it.
        assert!(!in_region(sly, at(middle, 9 * 65536 + 91136)));
        // Iselda's counter is Room_mapper's, scene 67.
        assert_eq!(counter_of(67), Some(1));
    }

    #[test]
    fn the_cursor_survives_the_row_it_bought_and_a_cancel_closes() {
        let (mut geo, mut state, mut charms) = rich();
        let mut screen = Screen::new();
        open(&mut screen, &mut geo, &mut state, &mut charms);
        let rows = state.shelf(&COUNTERS[SLY], &charms).count();
        tick(&mut screen, DOWN, &mut geo, &mut state, &mut charms);
        assert_eq!(screen.row, 1);
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        tick(&mut screen, UP, &mut geo, &mut state, &mut charms);
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        tick(&mut screen, UP, &mut geo, &mut state, &mut charms);
        assert_eq!(screen.row, rows - 1, "up from the first row wraps");
        screen.row = 0;
        geo = 0;
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        let refused = tick(&mut screen, CONFIRM, &mut geo, &mut state, &mut charms);
        assert_eq!(screen.message, Some(Refusal::TooPoor));
        assert!(refused.bought.is_none() && screen.last.is_none());
        assert_eq!(
            state.shelf(&COUNTERS[SLY], &charms).count(),
            rows,
            "a refusal sells nothing"
        );
        geo = 100_000;
        let bought = state
            .shelf(&COUNTERS[SLY], &charms)
            .next()
            .expect("a first row");
        // The question first: Circle takes it back to the shelf and buys nothing.
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        tick(&mut screen, CONFIRM, &mut geo, &mut state, &mut charms);
        assert!(screen.confirm.is_some() && screen.open);
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        tick(&mut screen, BACK, &mut geo, &mut state, &mut charms);
        assert!(screen.confirm.is_none() && screen.open && screen.last.is_none());
        let sale = buy(&mut screen, &mut geo, &mut state, &mut charms);
        assert!(sale.bought.is_some() && screen.message.is_none());
        // A mask shard closes the shelf for its screen (`Close Shop Window`).
        assert!(sale.closed && matches!(sale.card, Some(Card::Shard(1, false))) && !screen.open);
        assert!(!state.listed(bought, &charms));
        // The first row is the first mask shard, and buying it sets the bool
        // the second shard requires, so one row leaves the shelf and the next
        // one arrives on the same frame. That is the source's own chain, not a
        // cursor bug, so the count is unchanged rather than one shorter.
        assert_eq!(bought, find("slyShellFrag1"));
        assert!(state.listed(find("slyShellFrag2"), &charms));
        assert_eq!(state.shelf(&COUNTERS[SLY], &charms).count(), rows);
        // A row with nothing behind it does shorten the shelf.
        let egg = state
            .shelf(&COUNTERS[SLY], &charms)
            .position(|i| i == find("slyRancidEgg"))
            .expect("on sale");
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        open(&mut screen, &mut geo, &mut state, &mut charms);
        screen.row = egg;
        buy(&mut screen, &mut geo, &mut state, &mut charms);
        assert_eq!(state.shelf(&COUNTERS[SLY], &charms).count(), rows - 1);
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        assert!(tick(&mut screen, BACK, &mut geo, &mut state, &mut charms).closed);
        assert!(!screen.open);
    }

    #[test]
    fn the_press_that_closed_the_shelf_cannot_also_reopen_it_or_swing_the_nail() {
        let (mut geo, mut state, mut charms) = rich();
        let mut screen = Screen::new();
        open(&mut screen, &mut geo, &mut state, &mut charms);
        // Closing with CIRCLE and the nail held: both stay consumed until every
        // action button is released, so standing in the trigger does not put
        // the shelf straight back up and the close does not reach the nail.
        assert!(tick(&mut screen, BACK | NAIL, &mut geo, &mut state, &mut charms).closed);
        assert!(screen.consumes_actions() && !screen.open);
        assert!(!tick(&mut screen, UP | NAIL, &mut geo, &mut state, &mut charms).opened);
        assert!(!screen.prompt, "the prompt waits for the release too");
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        assert!(!screen.consumes_actions() && screen.prompt);
        assert!(tick(&mut screen, UP, &mut geo, &mut state, &mut charms).opened);
    }

    #[test]
    fn an_emptied_shelf_closes_instead_of_standing_there_blank() {
        let (mut geo, mut state, mut charms) = rich();
        let mut screen = Screen::new();
        open(&mut screen, &mut geo, &mut state, &mut charms);
        // Buy the base list out. Each purchase can add the row behind it, so
        // this keeps going until BuildItemList would spawn nothing.
        for _ in 0..BASE_STOCK.len() * 2 {
            if state.shelf(&COUNTERS[SLY], &charms).count() == 0 {
                break;
            }
            if !screen.open {
                tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
                open(&mut screen, &mut geo, &mut state, &mut charms);
            }
            screen.row = 0;
            buy(&mut screen, &mut geo, &mut state, &mut charms);
        }
        assert_eq!(state.shelf(&COUNTERS[SLY], &charms).count(), 0);
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        assert!(!screen.open, "an empty shelf is a closed shop");
        // `Stock?`'s `NO STOCK`: coming back to it is Sly's sold-out conversation, which Cross pages through
        // and closes on its last page.
        let event = open(&mut screen, &mut geo, &mut state, &mut charms);
        assert_eq!(event.talk, Some(TALK_NOSTOCK[SLY]));
        for _ in 0..talk_pages(TALK_NOSTOCK[SLY]).len() {
            tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
            tick(&mut screen, CONFIRM, &mut geo, &mut state, &mut charms);
        }
        assert!(!screen.open && screen.talk.is_none());
    }

    #[test]
    fn circle_and_nail_advance_the_intro_but_circle_still_cancels_the_shelf() {
        for key in [BACK, NAIL, 8, 1] {
            fields::clear();
            let (mut geo, mut state, mut charms) = (100_000, State::new(), Charms::new());
            let mut screen = Screen::new();
            screen.counter = ISELDA;
            open(&mut screen, &mut geo, &mut state, &mut charms);
            let intro = TALK_INTRO[ISELDA].unwrap();
            for page in 0..talk_pages(intro).len() {
                assert_eq!(screen.talk, Some((intro, page as u8)));
                tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
                for _ in 0..3 {
                    tick(&mut screen, key, &mut geo, &mut state, &mut charms);
                    assert!(screen.open);
                }
            }
            assert!(screen.talk.is_none());
            for _ in 0..=UP_TICKS {
                tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
            }
            assert!(tick(&mut screen, BACK, &mut geo, &mut state, &mut charms).closed);
            assert_eq!(geo, 100_000);
        }
    }

    #[test]
    fn a_keeper_introduces_herself_once_and_the_shelf_follows() {
        fields::clear();
        let (mut geo, mut state, mut charms) = (100_000, State::new(), Charms::new());
        let mut screen = Screen::new();
        screen.counter = ISELDA;
        let event = open(&mut screen, &mut geo, &mut state, &mut charms);
        assert_eq!(event.talk, TALK_INTRO[ISELDA]);
        assert!(fields::get(INTRO_FIELD[ISELDA]), "the intro marks metIselda as it starts");
        for _ in 0..talk_pages(TALK_INTRO[ISELDA].unwrap()).len() {
            assert!(screen.talk.is_some());
            tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
            tick(&mut screen, CONFIRM, &mut geo, &mut state, &mut charms);
        }
        assert!(screen.open && screen.talk.is_none(), "the last page opens the shelf");
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        tick(&mut screen, BACK, &mut geo, &mut state, &mut charms);
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        assert_eq!(open(&mut screen, &mut geo, &mut state, &mut charms).talk, None);
    }

    #[test]
    fn the_panel_fits_the_shared_glyph_budget_with_room_left() {
        // The const assertion above is what fails a build; this reports the
        // headroom, because a cooked description is what would eat it.
        assert!(
            PANEL_GLYPHS + HUD_GLYPHS <= crate::dialogue::CAP,
            "{PANEL_GLYPHS} glyphs against {}",
            crate::dialogue::CAP
        );
        // Iselda's "Forgotten Crossroads" is the widest row name now.
        assert_eq!(widest_names(1), glyphs("Forgotten Crossroads"));
        assert!(VISIBLE <= BASE_STOCK.len());
    }

    #[test]
    fn a_record_that_contradicts_itself_is_refused() {
        let (mut geo, mut state, mut charms) = rich();
        state
            .buy(find("slyRancidEgg"), &mut geo, &mut charms)
            .expect("affordable");
        state
            .buy(find("slyShellFrag1"), &mut geo, &mut charms)
            .expect("affordable");
        let (slots, counters) = state.record();
        let back = State::restore(slots, counters).expect("round trip");
        assert_eq!(back, state);
        assert_eq!(back.rancid_eggs, 1);
        // A shard count that should already have fused, and a bool with no name.
        assert_eq!(
            State::restore(slots, [SHARDS_PER_MASK, 0, 0, 0, 0, 0]),
            None
        );
        assert_eq!(State::restore(1 << FLAG_COUNT, counters), None);
        assert_eq!(
            State::restore(slots, [0, 0, MASK_CAP - STARTING_MASKS + 1, 0, 0, 0]),
            None
        );
        assert_eq!(
            State::restore(slots, [0, 0, u8::MAX, 0, 0, 0]),
            None,
            "an extra-mask count that overflows the starting total is not a mask total"
        );
    }

    #[test]
    fn a_migrated_record_reads_back_as_a_shop_nobody_has_visited() {
        // `tools/migrate_cards.py` copies what an older record carried and
        // leaves every byte the new fields need at zero, so the zero record is
        // the one every committed card fixture will arrive as. It has to mean
        // "bought nothing, standing on the starting five", not "no masks".
        let fresh = State::restore(0, [0; 6]).expect("a migrated record must load");
        assert_eq!(fresh, State::new());
        assert_eq!(fresh.masks, STARTING_MASKS);
        assert_eq!(
            fresh.record(),
            (0, [0; 6]),
            "and it has to write back unchanged"
        );
    }

    const BASE: hk_sim::VitalParams = hk_sim::VitalParams {
        max_health: STARTING_MASKS as u16,
        max_soul: 99,
        nail_damage: 5,
        soul_per_hit: 11,
        invulnerable_ticks: 79,
        hazard_invulnerable_ticks: 40,
        recoil_ticks: 12,
        freeze_ticks: 19,
        death_ticks: 171,
        recoil_speed: 983040,
    };

    #[test]
    fn a_fused_mask_reaches_the_parameters_the_hero_is_built_from() {
        let (mut geo, mut state, mut charms) = rich();
        assert_eq!(
            player_data(&state, BASE).max_health,
            u16::from(STARTING_MASKS),
            "an untouched board is the cooked maxHealthBase"
        );
        state.set_bool(ALTERNATE_WHEN[0], &mut charms);
        for row in rows_delivering(ALTERNATE_STOCK, Delivery::MaskShard) {
            state.buy(row, &mut geo, &mut charms).expect("affordable");
        }
        assert_eq!(state.masks, STARTING_MASKS + 1);
        assert_eq!(
            player_data(&state, BASE).max_health,
            u16::from(STARTING_MASKS) + 1,
            "four shards are a mask the hero actually carries"
        );
        // And the shards alone are not: three of four move nothing.
        let mut partial = State::new();
        partial.mask_shards = SHARDS_PER_MASK - 1;
        assert_eq!(
            player_data(&partial, BASE).max_health,
            u16::from(STARTING_MASKS)
        );
    }

    #[test]
    fn a_fused_vessel_adds_a_reserve_and_a_loose_fragment_does_not() {
        // Sly stocks two of the three a vessel needs, so this is the state no
        // purchase in this shop can reach; `vessels` is still what a fuse
        // moves, and the ceiling is still what it has to move.
        let mut state = State::new();
        state.vessel_fragments = FRAGMENTS_PER_VESSEL - 1;
        assert_eq!(state.soul_reserve(), 0);
        state.vessels = 1;
        state.vessel_fragments = 0;
        assert_eq!(state.soul_reserve(), SOUL_PER_VESSEL);
        // The vessel itself stays `maxMP`; the reserve is its own pool.
        assert_eq!(player_data(&state, BASE).max_soul, BASE.max_soul);
        // The reserve is whole vessels, which is why it is counted rather than
        // accumulated: a record can hold no partial one.
        let (slots, counters) = state.record();
        assert_eq!(
            State::restore(slots, counters)
                .expect("round trip")
                .soul_reserve(),
            SOUL_PER_VESSEL
        );
    }

    #[test]
    fn the_whole_shelf_is_a_bigger_geo_sink_than_the_admitted_slice() {
        // 1,177 Geo per clear of the admitted scenes against 230 of sinks is the
        // measured economy those scenes ship with. Sly alone is the other half.
        let total: u32 = ALTERNATE_STOCK
            .iter()
            .map(|&i| u32::from(ITEMS[i as usize].cost))
            .sum();
        assert_eq!(total, 9260);
        assert!(total > 230 * 40);
    }

    const ISELDA: usize = 1;
    // player_data ids (game/src/player_data.rs NAMES).
    const MAP_CROSSROADS: u8 = 17;
    const HAS_QUILL: u8 = 18;
    const HAS_PIN_BENCH: u8 = 19;
    const CORN_CROSSROADS_LEFT: u8 = 38;
    const MAP_GREENPATH: u8 = 79;
    const CORN_GREENPATH_LEFT: u8 = 82;
    const HAS_PIN: u8 = 89;
    /// Iselda's row that sets this field.
    fn iselda(field: u8) -> usize {
        COUNTERS[ISELDA]
            .base
            .iter()
            .map(|&i| i as usize)
            .find(|&i| ITEMS[i].sets == Flag::Field(field))
            .unwrap_or_else(|| panic!("Iselda sells nothing that sets field {field}"))
    }

    #[test]
    fn iselda_sells_the_quill_and_the_bench_pin_on_a_fresh_save() {
        fields::clear();
        let (mut geo, mut state, mut charms) = rich();
        let shelf: Vec<usize> = state.shelf(&COUNTERS[ISELDA], &charms).collect();
        let (quill, pin) = (iselda(HAS_QUILL), iselda(HAS_PIN_BENCH));
        assert!(shelf.contains(&quill) && shelf.contains(&pin));
        // Wayward Compass is hers too.
        assert!(shelf.iter().any(|&i| ITEMS[i].sets == Flag::Charm(2)));
        // A Cornifer who has not left keeps his map off her shelf.
        assert!(!shelf.contains(&iselda(MAP_CROSSROADS)));
        assert!(!shelf.contains(&iselda(MAP_GREENPATH)));
        // ITEM_QUILL and PIN_BENCH on the Prices sheet.
        assert_eq!((ITEMS[quill].cost, ITEMS[pin].cost), (120, 100));
        let receipt = state.buy(quill, &mut geo, &mut charms).expect("affordable");
        assert_eq!(receipt.paid, 120);
        assert!(fields::get(HAS_QUILL));
        state.buy(pin, &mut geo, &mut charms).expect("affordable");
        // `Pin Update`: the pin's own bool and hasPin.
        assert!(fields::get(HAS_PIN_BENCH) && fields::get(HAS_PIN));
        assert!(!state.listed(quill, &charms) && !state.listed(pin, &charms));
        // Sly's shelf is untouched by any of it.
        assert_eq!(state.stock(&COUNTERS[SLY], &charms), BASE_STOCK);
    }

    #[test]
    fn a_left_cornifer_puts_his_map_on_her_shelf_and_the_first_map_raises_the_prompt() {
        fields::clear();
        let (mut geo, mut state, mut charms) = rich();
        fields::set(CORN_CROSSROADS_LEFT);
        let crossroads = iselda(MAP_CROSSROADS);
        assert!(state.listed(crossroads, &charms));
        // MAP_CROSSROADS on the Prices sheet: Cornifer charges three quarters of it.
        assert_eq!(ITEMS[crossroads].cost, 40);
        let receipt = state
            .buy(crossroads, &mut geo, &mut charms)
            .expect("affordable");
        assert!(receipt.delivered.first_map && !receipt.delivered.update_map);
        assert!(fields::get(MAP_CROSSROADS) && fields::get(HAS_MAP_FIELD));
        fields::set(CORN_GREENPATH_LEFT);
        let receipt = state
            .buy(iselda(MAP_GREENPATH), &mut geo, &mut charms)
            .expect("affordable");
        assert!(receipt.delivered.update_map && !receipt.delivered.first_map);
    }

    #[test]
    fn the_first_map_prompt_holds_the_shelf_until_confirm_or_cancel() {
        fields::clear();
        fields::set(CORN_CROSSROADS_LEFT);
        let (mut geo, mut state, mut charms) = rich();
        let mut screen = Screen::new();
        screen.counter = ISELDA;
        tick(&mut screen, UP, &mut geo, &mut state, &mut charms);
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        assert!(screen.open);
        let crossroads = iselda(MAP_CROSSROADS);
        while state.shelf(&COUNTERS[ISELDA], &charms).nth(screen.row) != Some(crossroads) {
            tick(&mut screen, DOWN, &mut geo, &mut state, &mut charms);
            tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        }
        let event = buy(&mut screen, &mut geo, &mut state, &mut charms);
        assert!(event.bought.is_some() && screen.first_map);
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        // Down does nothing while the prompt is up.
        let row = screen.row;
        tick(&mut screen, DOWN, &mut geo, &mut state, &mut charms);
        tick(&mut screen, 0, &mut geo, &mut state, &mut charms);
        assert!(screen.first_map && screen.row == row);
        tick(&mut screen, CONFIRM, &mut geo, &mut state, &mut charms);
        assert!(!screen.first_map && screen.open);
    }
}
