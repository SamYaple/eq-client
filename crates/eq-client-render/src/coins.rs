//! Coins in the windows, moved as the official client moves them: a click on
//! a coin box in the purse or the bank picks coins up onto the cursor (the
//! quantity picker asks how many, a shifted click takes them all), and a
//! click with coins on the cursor puts them down in the box clicked, the
//! give window's among them, changing kind as servers do. The session keeps
//! the coins and says where they went; a window shows what it is told.
use crate::controls_base::{Button, Interaction};
use crate::{inventory::InventoryState, online::OnlineState, outbox::Outbox};
use bevy::prelude::*;
use eq_client_core::{
    ClientCommand,
    inventory::InventorySlot,
    money::{Coin, CoinPlace, CoinTransfer},
    world::ClientWorld,
};
use eq_client_core::{money::CoinCommand, stamp::Stamp};

/// The bank window's Change button: asks the banker to change the purse's
/// and the bank's coins into the fewest of the largest kinds. The official
/// client checks nothing before it asks (program read R6, 0x4dd386); the
/// session waits for the banker's answer.
#[derive(Component)]
pub(crate) struct ChangeButton;

/// Asks for a banker's change when Change is pressed.
pub(crate) fn change(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    buttons: crate::clicks::Clicks<ChangeButton>,
) {
    if buttons.any() {
        // The outbox says a refusal itself.
        let _ = outbox.post(online.world(), |stamp| {
            ClientCommand::Coins(stamp.on(CoinCommand::Change))
        });
    }
}

/// A box that holds coins of one kind in a place.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CoinBox {
    pub place: CoinPlace,
    pub coin: Coin,
}

/// The coins on the cursor, the most valuable kind first; the cursor holds
/// one kind at a time.
pub(crate) fn on_cursor(world: &ClientWorld) -> Option<(Coin, u32)> {
    let coins = world.coins_in(CoinPlace::Cursor)?;
    Coin::ALL
        .into_iter()
        .map(|coin| (coin, coins.of(coin)))
        .find(|(_, count)| *count > 0)
}

/// Sends a coin move; the session says where the coins went, or why they
/// did not go. The outbox says a refusal itself.
pub(crate) fn send(transfer: CoinTransfer, online: &mut OnlineState, outbox: &Outbox) {
    if outbox
        .post(online.world(), |stamp| {
            ClientCommand::Coins(
                Stamp {
                    session_id: stamp.session_id,
                    created: stamp.created,
                }
                .on(CoinCommand::Move { transfer }),
            )
        })
        .is_ok()
        && transfer.to == CoinPlace::Trade
        && transfer.amount > 0
    {
        online.reset_trade_acceptance();
    }
}

/// What a click on a coin box does: put down the cursor's coins, or pick
/// some up. None when it does nothing, as with an item on the cursor or a
/// box of a window that is not open.
pub(crate) fn click(
    target: CoinBox,
    world: &ClientWorld,
    bank_open: bool,
    all: bool,
) -> Option<Click> {
    let held = world.coins_in(target.place)?;
    if target.place == CoinPlace::Bank && !bank_open {
        return None;
    }
    if let Some((coin, amount)) = on_cursor(world) {
        return Some(Click::Move(CoinTransfer {
            from: CoinPlace::Cursor,
            to: target.place,
            coin,
            into: target.coin,
            amount,
        }));
    }
    // Coins given stay given until the window closes, as servers keep them.
    if world
        .inventory()
        .items()
        .contains_key(&InventorySlot::CURSOR)
        || target.place == CoinPlace::Trade
    {
        return None;
    }
    let available = held.of(target.coin);
    if available == 0 {
        return None;
    }
    Some(if all {
        Click::Move(CoinTransfer {
            from: target.place,
            to: CoinPlace::Cursor,
            coin: target.coin,
            into: target.coin,
            amount: available,
        })
    } else {
        Click::Pick(available)
    })
}

/// What a click on a coin box comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Click {
    /// Coins move now.
    Move(CoinTransfer),
    /// The quantity picker asks how many of this many to take.
    Pick(u32),
}

/// Picks coins up from a box, or puts the cursor's down in it, and carries
/// out what the quantity picker took.
pub(crate) fn input(
    keys: crate::keys::Keys,
    mut online: ResMut<OnlineState>,
    outbox: ResMut<Outbox>,
    mut inventory: ResMut<InventoryState>,
    boxes: Query<(&Interaction, &CoinBox), Changed<Interaction>>,
) {
    if let Some(transfer) = inventory.take_coins() {
        send(transfer, &mut online, &outbox);
    }
    let Some((_, target)) = boxes
        .iter()
        .find(|(interaction, _)| **interaction == Interaction::Pressed)
    else {
        return;
    };
    let all = keys
        .input
        .any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    match click(
        *target,
        online.world(),
        inventory.bank_open(online.world()),
        all,
    ) {
        Some(Click::Move(transfer)) => send(transfer, &mut online, &outbox),
        Some(Click::Pick(available)) => {
            inventory.select_coins(target.place, target.coin, available);
        }
        None => (),
    }
}

/// The coins shown in a box.
pub(crate) fn shown(world: &ClientWorld, place: CoinPlace, coin: Coin) -> String {
    world
        .coins_in(place)
        .map_or_else(String::new, |coins| coins.of(coin).to_string())
}

/// Registers the coins' clicks and change, in no order between the two,
/// after the inventory's destruction and before its colours in the frame's
/// input.
pub(crate) struct CoinsPlugin;

impl Plugin for CoinsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (input, change)
                .after(crate::inventory::destruction::input)
                .before(crate::inventory::colors::input)
                .in_set(crate::Stage::Input),
        );
    }
}

/// A skin's coin box, by its name: the purse's (`IW_Money0` platinum to
/// `IW_Money3` copper), the bank's, and the give and trade windows', which
/// a click picks up from or puts down in; and the trade window's boxes for
/// the other player's coins, which only show. Each shows its count where the
/// original draws any button's words, in the middle of the whole button
/// (0x5bb604), whether or not the skin draws a coin there: the skin's text is
/// only a sample, so it stays blank until the client has the value.
pub(crate) fn skin_box(id: &str) -> Option<crate::skinned::Bound> {
    use crate::skinned::{Bound, Shows, aligned, at};
    use crate::theme::{self, Size};
    use eq_client_assets::sidl::Align;
    let count = |shows: Shows| {
        move |inner: &mut ChildSpawnerCommands, site: &crate::skinned::Site, ink: Color| {
            aligned(
                inner,
                at(0.0, 0.0, site.area.width, site.area.height),
                Align::Center,
                (shows, theme::text("", Size::Body, ink)),
            );
        }
    };
    let numbered = |rest: &str| Coin::ALL.get(rest.parse::<usize>().ok()?).copied();
    if let Some(rest) = id.strip_prefix("TRDW_HisMoney") {
        let coin = numbered(rest)?;
        return Some(Bound::new(("Offered", coin), |_, _| ()).inside(count(Shows::Offered(coin))));
    }
    let (place, rest) = [
        ("IW_Money", CoinPlace::Purse),
        ("BW_Money", CoinPlace::Bank),
        ("GVW_MyMoney", CoinPlace::Trade),
        ("TRDW_MyMoney", CoinPlace::Trade),
    ]
    .into_iter()
    .find_map(|(prefix, place)| Some((place, id.strip_prefix(prefix)?)))?;
    let coin = numbered(rest)?;
    Some(
        Bound::new(("Coins", place, coin), move |drawn, _| {
            drawn.insert((Button, CoinBox { place, coin }));
        })
        .inside(count(Shows::Coins(place, coin))),
    )
}

/// How the bank binds its skin's buttons: Change asks the banker to change
/// the coins, and its coin boxes hold the bank's coins.
pub(crate) struct BankSkin;

impl crate::skinned::SkinWindow for BankSkin {
    fn label(
        &self,
        name: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        (name == "BW_BankerName")
            .then(|| crate::skinned::Labelled::carries(crate::skinned::Shows::Banker))
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        if id == "ChangeButton" {
            return Some(
                crate::skinned::Bound::makes("ChangesCoins", || ChangeButton).and(
                    crate::outbox::Needs::Capability(eq_client_core::Capability::BankerChange),
                ),
            );
        }
        skin_box(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::testing;
    use eq_client_core::{Coins, WorldEvent, exchange::ExchangeUpdate};

    fn world() -> OnlineState {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        testing::news(
            &mut online,
            [
                WorldEvent::Coins(Coins {
                    platinum: 2,
                    gold: 5,
                    silver: 0,
                    copper: 0,
                }),
                elsewhere(Coins::default(), Coins::default()),
            ],
        );
        online
    }

    /// The session's word on the coins outside the purse.
    fn elsewhere(cursor: Coins, given: Coins) -> WorldEvent {
        WorldEvent::CoinsElsewhere {
            cursor,
            bank: Coins::default(),
            given,
            offered: Coins::default(),
        }
    }

    fn gold(gold: u32) -> Coins {
        Coins {
            gold,
            ..Coins::default()
        }
    }

    #[test]
    fn a_click_picks_coins_up_and_a_click_with_coins_puts_them_down() {
        let mut online = world();
        let purse_gold = CoinBox {
            place: CoinPlace::Purse,
            coin: Coin::Gold,
        };
        // The picker asks how many; a shifted click takes them all.
        assert_eq!(
            click(purse_gold, online.world(), false, false),
            Some(Click::Pick(5))
        );
        let Some(Click::Move(take)) = click(purse_gold, online.world(), false, true) else {
            panic!("all of them move");
        };
        assert_eq!(
            (take.from, take.to, take.amount),
            (CoinPlace::Purse, CoinPlace::Cursor, 5)
        );
        // The session moves them and says so.
        testing::news(&mut online, [elsewhere(gold(5), Coins::default())]);
        // With coins on the cursor, a click on any box puts them down there.
        let bank_platinum = CoinBox {
            place: CoinPlace::Bank,
            coin: Coin::Platinum,
        };
        assert_eq!(click(bank_platinum, online.world(), false, false), None);
        assert_eq!(
            click(bank_platinum, online.world(), true, false),
            Some(Click::Move(CoinTransfer {
                from: CoinPlace::Cursor,
                to: CoinPlace::Bank,
                coin: Coin::Gold,
                into: Coin::Platinum,
                amount: 5,
            }))
        );
        // The give window's boxes take coins only while it is open, and give
        // none back.
        let given = CoinBox {
            place: CoinPlace::Trade,
            coin: Coin::Gold,
        };
        assert_eq!(click(given, online.world(), false, false), None);
        online.offer_trade(42);
        testing::news(
            &mut online,
            [WorldEvent::Exchange(ExchangeUpdate::Opened { with: 42 })],
        );
        let Some(Click::Move(give)) = click(given, online.world(), false, false) else {
            panic!("the cursor's coins go in");
        };
        assert_eq!(
            (give.from, give.to, give.amount),
            (CoinPlace::Cursor, CoinPlace::Trade, 5)
        );
        testing::news(&mut online, [elsewhere(Coins::default(), gold(5))]);
        assert_eq!(shown(online.world(), CoinPlace::Trade, Coin::Gold), "5");
        assert_eq!(click(given, online.world(), false, true), None);
    }
}
