//! The skin's merchant window (`EQUI_MerchantWnd.xml`): the merchant's
//! wares in its grid or list, and the item chosen to buy or to sell, with its
//! picture, name and price, which its Buy and Sell buttons act on.
use super::{Action, Chosen, TradeState};
use crate::theme;
use bevy::prelude::*;
use eq_client_core::{
    inventory::{InventoryItem, InventorySlot},
    world::ClientWorld,
};

/// How tall each of the list's rows is: as tall as the icon its first
/// column shows. The official client's row height is not checked yet.
const ROW_HEIGHT: f32 = 20.0;

/// Identity of the received ware actually drawn under a selection press.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WareChoice {
    slot: u32,
    session: u64,
    merchant: u16,
    revision: u64,
}

impl WareChoice {
    pub(super) fn read(world: &ClientWorld, slot: u32) -> Option<Self> {
        Some(Self {
            slot,
            session: world.session_id()?,
            merchant: world.merchant()?.merchant_id,
            revision: world.merchant_slot_revision(slot)?,
        })
    }

    pub(super) fn current(self, world: &ClientWorld) -> bool {
        world.in_world() && Self::read(world, self.slot) == Some(self)
    }

    pub(super) fn selects(self, world: &ClientWorld, slot: u32) -> bool {
        self.slot == slot && self.current(world)
    }
}

/// The skin's list of the merchant's wares: each column's width, and the
/// rows last drawn.
#[derive(Component, Debug)]
pub(crate) struct MerchantRows {
    columns: Vec<f32>,
    drawn: Option<Vec<Row>>,
    /// Inputs last projected; None also covers a newly created window.
    checked: Option<Inputs>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Inputs {
    stock: u64,
    chosen: Option<Chosen>,
}

/// A catalog cell in a merchant window, using its wire stock slot rather
/// than a player inventory slot or a row's position in a sorted list.
#[derive(Component, Debug)]
#[require(crate::clicks::OnPress)]
pub(crate) struct MerchantSlot {
    pub(crate) slot: u32,
    checked: Option<u64>,
}

impl MerchantSlot {
    /// The classic merchant grid's `EQTypes` 6000..6079 name stock slots 0..79.
    pub(crate) fn from_eq_type(number: u32) -> Option<Self> {
        let slot = number.checked_sub(6000).filter(|slot| *slot < 80)?;
        Some(Self {
            slot,
            checked: None,
        })
    }
}

impl MerchantRows {
    pub(crate) const fn new(columns: Vec<f32>) -> Self {
        Self {
            columns,
            drawn: None,
            checked: None,
        }
    }
}

/// A row as drawn: the ware's list slot, its icon and name, how many the
/// merchant has (none for as many as wanted), its price in copper, and
/// whether it is the one chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    slot: u32,
    ware: Option<WareChoice>,
    icon: Option<u32>,
    name: String,
    quantity: u32,
    price: u32,
    chosen: bool,
}

/// The merchant's wares, in the order of their list slots.
fn rows(world: &ClientWorld, trade: &TradeState) -> Vec<Row> {
    let chosen = trade.chosen();
    world
        .merchant()
        .map(|merchant| {
            merchant
                .stock
                .values()
                .map(|ware| Row {
                    slot: ware.slot,
                    ware: WareChoice::read(world, ware.slot),
                    icon: ware.item.details.icon,
                    name: ware.item.details.name.clone(),
                    quantity: ware.quantity,
                    price: trade.ware_price(world, ware.price),
                    chosen: chosen == Some(Chosen::Ware(ware.slot)),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A price's coins, from platinum down to copper.
const fn coins(copper: u32) -> [u32; 4] {
    [
        copper / 1000,
        copper / 100 % 10,
        copper / 10 % 10,
        copper % 10,
    ]
}

/// Fills the skin's list or grid with the merchant's wares, again whenever they or
/// the choice change: each row the ware's icon, its name, how many the
/// merchant has, and its price in the columns for each coin. A click on a
/// row chooses it.
pub(crate) fn fill(
    mut commands: Commands,
    online: Res<crate::online::OnlineState>,
    trade: Res<TradeState>,
    mut art: crate::sheets::Art,
    mut lists: Query<(Entity, &mut MerchantRows, Option<&Children>)>,
    mut slots: Query<(Entity, &mut MerchantSlot, &Node, Option<&Children>)>,
    content: Query<(), With<crate::skinned::SlotContent>>,
) {
    let input = Inputs {
        stock: online.world().merchant_revision(),
        chosen: trade.chosen(),
    };
    // Newly drawn cells have no checked input, even if stock arrived first.
    if lists.iter().all(|(_, list, _)| list.checked == Some(input))
        && slots
            .iter()
            .all(|(_, slot, _, _)| slot.checked == Some(input.stock))
    {
        return;
    }
    fill_lists(
        &mut commands,
        &mut art,
        online.world(),
        &trade,
        input,
        &mut lists,
    );
    fill_slots(
        &mut commands,
        &mut art,
        online.world(),
        input.stock,
        &mut slots,
        &content,
    );
}

/// Retains the existing listbox projection alongside the optional catalog grid.
fn fill_lists(
    commands: &mut Commands,
    art: &mut crate::sheets::Art,
    world: &ClientWorld,
    trade: &TradeState,
    input: Inputs,
    lists: &mut Query<(Entity, &mut MerchantRows, Option<&Children>)>,
) {
    if lists.iter().all(|(_, list, _)| list.checked == Some(input)) {
        return;
    }
    let wanted = rows(world, trade);
    for (entity, mut list, children) in lists.iter_mut() {
        if list.checked == Some(input) {
            continue;
        }
        list.checked = Some(input);
        if list.drawn.as_ref() == Some(&wanted) {
            continue;
        }
        for child in children.into_iter().flatten() {
            commands.entity(*child).despawn();
        }
        for row in &wanted {
            let line = commands
                .spawn((
                    Button,
                    Action::Choose(row.slot),
                    // A ware is chosen as the press begins, as a list row is.
                    crate::clicks::OnPress,
                    crate::outbox::Needs::Capability(super::needs(Action::Choose(row.slot))),
                    Node {
                        height: px(ROW_HEIGHT),
                        flex_shrink: 0.0,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(if row.chosen {
                        theme::BUTTON
                    } else {
                        Color::NONE
                    }),
                    ChildOf(entity),
                ))
                .id();
            if let Some(ware) = row.ware {
                commands.entity(line).insert(ware);
            }
            let mut widths = list.columns.iter();
            if let Some(width) = widths.next() {
                let cell = commands
                    .spawn((
                        Node {
                            width: px(*width),
                            height: px(ROW_HEIGHT),
                            flex_shrink: 0.0,
                            justify_content: JustifyContent::Center,
                            ..default()
                        },
                        ChildOf(line),
                    ))
                    .id();
                if let Some(icon) = row.icon.and_then(|icon| art.item(icon)) {
                    commands.spawn((
                        icon,
                        Node {
                            width: px(ROW_HEIGHT),
                            height: px(ROW_HEIGHT),
                            ..default()
                        },
                        ChildOf(cell),
                    ));
                }
            }
            let [platinum, gold, silver, copper] = coins(row.price);
            let quantity = if row.quantity > 0 {
                row.quantity.to_string()
            } else {
                String::new()
            };
            let cells = [
                row.name.clone(),
                quantity,
                platinum.to_string(),
                gold.to_string(),
                silver.to_string(),
                copper.to_string(),
            ];
            crate::list_cells::text(commands, line, cells, widths.copied());
        }
        list.drawn = Some(wanted.clone());
    }
}

/// Projects only catalog contents into the authored cells, retaining their backgrounds.
fn fill_slots(
    commands: &mut Commands,
    art: &mut crate::sheets::Art,
    world: &ClientWorld,
    stock: u64,
    slots: &mut Query<(Entity, &mut MerchantSlot, &Node, Option<&Children>)>,
    content: &Query<(), With<crate::skinned::SlotContent>>,
) {
    for (entity, mut slot, node, children) in slots.iter_mut() {
        if slot.checked == Some(stock) {
            continue;
        }
        slot.checked = Some(stock);
        for child in children.into_iter().flatten() {
            if content.contains(*child) {
                commands.entity(*child).despawn();
            }
        }
        let ware = world
            .merchant()
            .and_then(|merchant| merchant.stock.get(&slot.slot));
        if let Some(ware) = ware {
            commands.entity(entity).insert((
                Action::Choose(ware.slot),
                crate::outbox::Needs::Capability(super::needs(Action::Choose(ware.slot))),
            ));
            if let Some(choice) = WareChoice::read(world, ware.slot) {
                commands.entity(entity).insert(choice);
            } else {
                commands.entity(entity).remove::<WareChoice>();
            }
        } else {
            // A removed or empty cell is neither a purchase nor an inventory
            // operation, and cannot retain its previous selection action.
            commands
                .entity(entity)
                .remove::<(Action, crate::outbox::Needs, WareChoice)>();
        }
        crate::skinned::draw_item(commands, art, entity, node, ware.map(|ware| &ware.item));
    }
}

/// The item chosen in the skin's merchant window, and the price the
/// merchant asks for it when it is one of its wares, or what it pays for one
/// of a carried item where that is known.
pub(crate) fn chosen<'a>(
    trade: &TradeState,
    world: &'a ClientWorld,
) -> Option<(&'a InventoryItem, Option<u32>)> {
    match trade.chosen()? {
        Chosen::Ware(slot) => world
            .merchant()?
            .stock
            .get(&slot)
            .map(|ware| (&ware.item, Some(trade.ware_price(world, ware.price)))),
        Chosen::Carried(slot) => world
            .inventory()
            .items()
            .get(&InventorySlot(slot))
            .map(|item| (item, trade.sale_price(world, item))),
    }
}

/// The skin's box for the chosen item's picture, with where in it the
/// picture goes.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct ChosenPicture {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) size: f32,
}

/// The chosen item's picture in its box.
#[derive(Component)]
pub(crate) struct ChosenIcon;

/// What the chosen item's box last showed: its icon and name, if anything.
type Shown<'s> = Local<'s, Option<Option<(Option<u32>, String)>>>;

/// Draws the chosen item's picture in the skin's box, named on hover, when
/// the choice or the items change.
pub(crate) fn picture(
    mut commands: Commands,
    online: Res<crate::online::OnlineState>,
    trade: Res<TradeState>,
    mut art: crate::sheets::Art,
    (mut last, added): (Shown, Query<(), Added<ChosenPicture>>),
    boxes: Query<(Entity, &ChosenPicture, Option<&Children>)>,
    old: Query<(), With<ChosenIcon>>,
) {
    let item = chosen(&trade, online.world());
    let shown = item.map(|(item, _)| (item.details.icon, item.details.name.clone()));
    if last.as_ref() == Some(&shown) && added.is_empty() {
        return;
    }
    *last = Some(shown.clone());
    for (entity, place, children) in &boxes {
        for child in children.into_iter().flatten() {
            if old.contains(*child) {
                commands.entity(*child).despawn();
            }
        }
        let Some((icon, name)) = &shown else {
            commands.entity(entity).remove::<crate::tooltip::Tooltip>();
            continue;
        };
        commands
            .entity(entity)
            .insert(crate::tooltip::Tooltip(name.clone()));
        if let Some(image) = icon.and_then(|icon| art.item(icon)) {
            commands.spawn((
                ChosenIcon,
                image,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(place.x),
                    top: px(place.y),
                    width: px(place.size),
                    height: px(place.size),
                    ..default()
                },
                ChildOf(entity),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_splits_into_its_coins() {
        assert_eq!(coins(12_345), [12, 3, 4, 5]);
        assert_eq!(coins(7), [0, 0, 0, 7]);
    }

    #[test]
    fn merchant_rows_follow_stock_selection_and_local_closure() {
        use crate::online::{OnlineState, testing};
        use eq_client_core::{
            WorldEvent,
            merchant::{MerchantItem, MerchantUpdate},
        };
        let mut app = crate::testing::app();
        app.add_systems(Update, fill);
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        let item = crate::preview::items().remove(0);
        testing::news(
            &mut online,
            [
                WorldEvent::Merchant(MerchantUpdate::Opened {
                    merchant_id: 8,
                    accepted: true,
                    rate: 1.0,
                }),
                WorldEvent::Merchant(MerchantUpdate::Item(Box::new(MerchantItem {
                    slot: 3,
                    item,
                    price: 10,
                    quantity: 2,
                }))),
            ],
        );
        app.insert_resource(online);
        app.world_mut()
            .resource_mut::<TradeState>()
            .preview("Corpse", "Merchant");
        let list = app.world_mut().spawn(MerchantRows::new(vec![50.0; 7])).id();
        app.update();
        let first = app.world().get::<Children>(list).unwrap()[0];
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Coins(eq_client_core::Coins::default())],
        );
        app.update();
        assert_eq!(app.world().get::<Children>(list).unwrap()[0], first);
        app.world_mut()
            .resource_mut::<TradeState>()
            .merchant
            .as_mut()
            .unwrap()
            .chosen = Some(Chosen::Ware(3));
        app.update();
        let selected = app.world().get::<Children>(list).unwrap()[0];
        assert_eq!(
            app.world().get::<BackgroundColor>(selected).unwrap().0,
            theme::BUTTON
        );
        let recreated = app.world_mut().spawn(MerchantRows::new(vec![50.0; 7])).id();
        app.update();
        assert_eq!(
            app.world().get::<MerchantRows>(list).unwrap().drawn,
            app.world().get::<MerchantRows>(recreated).unwrap().drawn
        );
        app.world_mut().resource_mut::<OnlineState>().close_shop();
        app.update();
        for list in [list, recreated] {
            assert!(
                app.world()
                    .get::<Children>(list)
                    .is_none_or(Children::is_empty)
            );
        }
    }
}
