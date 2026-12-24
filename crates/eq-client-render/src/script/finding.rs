//! Which control on screen a click target names.
use super::*;

/// Whether a button of the skin's character list or a chat tab is the one
/// a click names.
pub(super) fn listed_control(
    target: ClickTarget,
    (character, chat_tab): (
        Option<&crate::character_select::Action>,
        Option<&crate::chat::TabButton>,
    ),
) -> bool {
    use crate::character_select::Action;
    match target {
        ClickTarget::ChatTab(tab) => chat_tab.is_some_and(|button| button.0 == tab),
        ClickTarget::CharacterList(click) => {
            character.is_some_and(|action| match (click, action) {
                (CharacterClick::Slot(slot), Action::Choose(chosen)) => slot == *chosen,
                (CharacterClick::Enter, Action::Enter) | (CharacterClick::Quit, Action::Quit) => {
                    true
                }
                _ => false,
            })
        }
        _ => false,
    }
}

/// The Raid window's action a scripted click names.
pub(super) const fn raid(click: RaidClick) -> crate::raid::RaidAction {
    use crate::raid::RaidAction;
    match click {
        RaidClick::Disband => RaidAction::Disband,
        RaidClick::Lock(locked) => RaidAction::Lock(locked),
        RaidClick::Move(group) => RaidAction::Move(group),
        RaidClick::MakeLeader => RaidAction::MakeLeader,
        RaidClick::Looter(allowed) => RaidAction::Looter(allowed),
    }
}

/// Whether a control of the Training window, the confirmation dialog, a
/// skinned window's title bar or its Done button is the one a click names.
pub(super) fn dialog_control(
    target: ClickTarget,
    (skill_row, train, closes, answer, title_box): (
        Option<&crate::training::SkillRow>,
        bool,
        Option<&crate::skinned::Closes>,
        Option<&crate::confirm::AnswerButton>,
        Option<&crate::skinned::TitleBox>,
    ),
    trade: Option<&crate::trade::Action>,
) -> bool {
    match target {
        ClickTarget::Done(key) => done_button(key, closes, trade, title_box),
        ClickTarget::TitleBox(key, close) => title_box
            .is_some_and(|title_box| title_box.window.key() == key && title_box.close == close),
        ClickTarget::Answer(yes) | ClickTarget::Sacrifice { accept: yes, .. } => {
            answer.is_some_and(|answer| answer.0 == yes)
        }
        ClickTarget::Training(TrainingClick::Row(index)) => {
            skill_row.is_some_and(|row| row.index == index)
        }
        ClickTarget::Training(TrainingClick::Language(language)) => skill_row.is_some_and(|row| {
            row.subject == eq_client_core::training::TrainingSubject::Language(language)
        }),
        ClickTarget::Training(TrainingClick::Skill(skill)) => skill_row.is_some_and(|row| {
            row.subject == eq_client_core::training::TrainingSubject::Skill(skill)
        }),
        ClickTarget::Training(TrainingClick::Train) => train,
        ClickTarget::Training(TrainingClick::Done) => {
            closes.is_some_and(|closes| closes.0 == crate::windows::WindowId::Training)
        }
        _ => false,
    }
}

/// Whether a control of the track window, the skills picker or the task
/// windows is the one a click names: a row of a list, or Track.
pub(super) fn tracking_control(
    target: ClickTarget,
    (row, track, pick, task): (
        Option<&crate::tracking::TrackRow>,
        bool,
        Option<&crate::abilities::picker::PickRow>,
        Option<&crate::task_offer::TaskRow>,
    ),
) -> bool {
    match target {
        ClickTarget::TrackRow(index) => row.is_some_and(|row| row.index == index),
        ClickTarget::Track => track,
        ClickTarget::SkillRow(index) => pick.is_some_and(|row| row.index == index),
        ClickTarget::TaskRow(list, index) => {
            task == Some(&crate::task_offer::TaskRow { list, index })
        }
        _ => false,
    }
}

/// Whether a spellbook control is the one a click names: a list row, a
/// skin place, a page arrow or an ordering button.
pub(super) fn book_control(
    target: ClickTarget,
    (row, place, turns, edit): (
        Option<&crate::spellbook::BookEntry>,
        Option<&crate::spellbook::BookPlace>,
        Option<&crate::spellbook::TurnsPages>,
        Option<&crate::book_delete::Action>,
    ),
) -> bool {
    match target {
        ClickTarget::BookRow(number) => row.is_some_and(|row| row.0 == number),
        ClickTarget::BookPlace(number) => place.is_some_and(|place| place.0 == number),
        ClickTarget::BookPage(forward) => turns.is_some_and(|turns| turns.0 == forward),
        ClickTarget::BookEdit(wanted) => edit.is_some_and(|action| *action == book(wanted)),
        _ => false,
    }
}

/// The spellbook button a scripted `book_edit` names.
pub(super) const fn book(edit: BookEdit) -> crate::book_delete::Action {
    use crate::book_delete::Action;
    match edit {
        BookEdit::Earlier => Action::Earlier,
        BookEdit::Later => Action::Later,
        BookEdit::Delete => Action::Select,
        BookEdit::Confirm => Action::Confirm,
        BookEdit::Cancel => Action::Cancel,
    }
}

/// The loot or merchant window's action a scripted click names.
pub(super) const fn trading(click: TradeClick) -> crate::trade::Action {
    use crate::trade::Action;
    match click {
        TradeClick::Take(place) => Action::Take { place, auto: false },
        TradeClick::TakeAll => Action::TakeAll,
        TradeClick::EndLoot => Action::EndLoot,
        TradeClick::Buy(slot) => Action::Buy(slot),
        TradeClick::Sell(slot) => Action::Sell(slot),
        TradeClick::EndShop => Action::EndShop,
        TradeClick::Choose(slot) => Action::Choose(slot),
        TradeClick::BuyChosen => Action::BuyChosen,
        TradeClick::SellChosen => Action::SellChosen,
    }
}

/// Whether a control is the button in a window's own body that closes it:
/// one that only closes the window, or the loot or merchant window's Done,
/// which ends the loot or the shopping as it closes. The title bar's close
/// box closes it too, but is `close_box`'s.
pub(super) fn done_button(
    key: &str,
    closes: Option<&crate::skinned::Closes>,
    trade: Option<&crate::trade::Action>,
    title_box: Option<&crate::skinned::TitleBox>,
) -> bool {
    use crate::trade::Action;
    use crate::windows::WindowId;
    let window = match (closes, trade) {
        (Some(closes), _) => closes.0,
        (None, Some(Action::EndLoot)) => WindowId::Loot,
        (None, Some(Action::EndShop)) => WindowId::Merchant,
        _ => return false,
    };
    title_box.is_none() && window.key() == key
}

/// The Sacrifice question a click answers.
pub(super) const fn sacrifice(
    target: ClickTarget,
) -> Option<eq_client_core::confirmations::ConsentId> {
    use eq_client_core::confirmations::{ConsentId, ConsentKind};
    match target {
        ClickTarget::Sacrifice {
            admission,
            sequence,
            ..
        } => Some(ConsentId {
            session_id: admission,
            kind: ConsentKind::Sacrifice,
            sequence,
        }),
        _ => None,
    }
}

/// The control a click or a hold presses, or why the script stops: none is
/// visible, or a named skin button or slider is greyed out, with the reason
/// its hover gives.
pub(super) fn reach(
    target: ClickTarget,
    buttons: &Buttons,
    layout: &Layout,
    needs: &Query<&crate::outbox::Needs>,
    world: &eq_client_core::world::ClientWorld,
) -> Result<Entity, String> {
    if let ClickTarget::MapControl(crate::map::MapControl::Marker {
        admission,
        id,
        revision,
    }) = target
    {
        // A marker names the spawn the report named, or none: a reused id
        // is refused, as for a click in the scene (checklist 6.589).
        if !world.in_world() || world.session_id() != Some(admission) {
            return Err("that marker was reported in another admission".to_owned());
        }
        if world
            .spawn(id)
            .is_none_or(|spawn| spawn.revision != revision)
        {
            return Err("that spawn is gone or has changed".to_owned());
        }
    }
    if let Some(id) = sacrifice(target)
        && world.sacrifice().map(|question| question.id) != Some(id)
    {
        return Err("The Sacrifice question is no longer current".to_owned());
    }
    // A script answers a duel's card as the player does, Yes or No: what a
    // user can do, a script can (Adam, 11-23).
    let entity = find(target, buttons, layout).ok_or(match target {
        ClickTarget::Dialog { .. } => "that server dialog or its button is not showing",
        ClickTarget::Drop => {
            "click target is not visible: a skin's Inventory has no drop button; \
             click the ground with click(\"world\", admission, x, y)"
        }
        _ => "click target is not visible",
    })?;
    match (target, needs.get(entity)) {
        // A spellbook edit needs the session to offer moving or deleting;
        // P99 holds deletion back, and the script is told so, as the
        // greyed button tells a person.
        (
            ClickTarget::Button(..) | ClickTarget::Toggle(_) | ClickTarget::BookEdit(_),
            Ok(needs),
        ) if !needs.offered(world) => Err(format!("that button is greyed out: {}", needs.reason())),
        (ClickTarget::Slider(..), Ok(needs)) if !needs.offered(world) => {
            Err(format!("that slider is greyed out: {}", needs.reason()))
        }
        _ => Ok(entity),
    }
}

/// The frontmost visible matching control in an open window. A semantic
/// action can have more than one button, such as the spellbook entry in
/// the EQ menu and the spellbook button beside the gems. Query iteration
/// order must not send the pointer to a copy under the menu's dismiss shield.
#[allow(clippy::too_many_lines)] // One arm per kind of target.
pub(super) fn find(target: ClickTarget, buttons: &Buttons, layout: &Layout) -> Option<Entity> {
    let mut found = None;
    for (
        entity,
        _,
        visibility,
        slot,
        scribe,
        (store, destroy, drop),
        (row, place, (turns, book_edit), spell_gem, hot_button),
        gem,
        trade,
        tint,
        (give, character, chat_tab),
        (coins, pick, arrow, amount),
        (selector, tab, ability, attack, slash, checkbox, join, filter),
        (
            slider,
            drop_down,
            choice,
            (
                dialog,
                page,
                combine,
                map,
                (raid_row, raid_action, shows, skin_id, tracking, (report_box, named)),
            ),
        ),
    ) in buttons
    {
        let matches = match target {
            ClickTarget::ActionsWindow => selector
                .is_some_and(|selector| selector.0 == crate::windows::WindowId::ActionsWindow),
            ClickTarget::Toggle(key) => selector.is_some_and(|selector| selector.0.key() == key),
            // A tab of the window's own tab box, not one on its pages.
            ClickTarget::Tab(index) => tab.is_some_and(|tab| tab.depth == 0 && tab.index == index),
            ClickTarget::Ability(page, index) => ability.is_some_and(|button| {
                use crate::abilities::Page;
                button.index == index
                    && button.page
                        == match page {
                            AbilityPage::Combat => Page::Combat,
                            AbilityPage::Abilities => Page::Abilities,
                        }
            }),
            ClickTarget::Attack => attack,
            ClickTarget::Slash(command) => slash.is_some_and(|button| button.0 == command),
            ClickTarget::GroupJoin => join,
            ClickTarget::Option(toggle) => checkbox.is_some_and(|checkbox| checkbox.0 == toggle),
            ClickTarget::Filter(category) => filter.is_some_and(|button| button.0 == category),
            ClickTarget::Slider(name, _) => slider.is_some_and(|slider| slides(name, slider)),
            ClickTarget::KeyFilter => drop_down.is_some_and(|drop_down| {
                drop_down.chooses() == Some(&crate::options_windows::OptionChoice::KeyFilter)
            }),
            ClickTarget::BugType => drop_down.is_some_and(|drop_down| {
                drop_down
                    .chooses::<crate::report_windows::BugType>()
                    .is_some()
            }),
            ClickTarget::ReportBox(report) => report_box.is_some_and(|boxed| boxed.0 == report),
            ClickTarget::Choice(index) => choice.is_some_and(|choice| choice.index == index),
            ClickTarget::Answer(_)
            | ClickTarget::Sacrifice { .. }
            | ClickTarget::Training(_)
            | ClickTarget::TitleBox(..)
            | ClickTarget::Done(_) => dialog_control(target, dialog, trade),
            ClickTarget::Page(forward) => page.is_some_and(|page| page.0 == forward),
            ClickTarget::Combine(slot) => combine.is_some_and(|combine| combine.0.0 == slot),
            ClickTarget::MapEndFind => map.2,
            ClickTarget::MapLabel(_) | ClickTarget::MapSpot(..) => map.3,
            ClickTarget::MapVisibility(layer, _) => map.0 == Some(&MapButton::Layer(layer)),
            ClickTarget::Map(action) => map.0.is_some_and(|button| *button == action),
            ClickTarget::MapControl(control) => {
                let (watch, search, marker, target, landmark, style) = map.1;
                crate::map::is_control(control, (watch, search, marker, target, landmark, style))
            }
            ClickTarget::Raid(click) => raid_action.is_some_and(|action| *action == raid(click)),
            ClickTarget::RaidRow(grouped, index) => raid_row.is_some_and(|row| {
                row.index == index
                    && row.list
                        == if grouped {
                            crate::raid::RaidList::Grouped
                        } else {
                            crate::raid::RaidList::Ungrouped
                        }
            }),
            ClickTarget::RaidNotesRow(index) => raid_row
                .is_some_and(|row| row.list == crate::raid::RaidList::Notes && row.index == index),
            ClickTarget::TrackRow(_)
            | ClickTarget::Track
            | ClickTarget::SkillRow(_)
            | ClickTarget::TaskRow(..) => tracking_control(target, tracking),
            ClickTarget::Buff(long, index) => effects_button(shows, long, index),
            ClickTarget::Button(key, id) => {
                skin_id.is_some_and(|skin| skin.id == id && skin.window.key() == key)
            }
            ClickTarget::Scroll(key, up) => arrow.is_some_and(|arrow| {
                arrow.window.is_some_and(|window| window.key() == key) && arrow.up == up
            }),
            ClickTarget::Slot(number) => slot.is_some_and(|slot| slot.0.0 == number),
            ClickTarget::Scribe => scribe,
            ClickTarget::Store => store,
            ClickTarget::Destroy => destroy == Some(&crate::inventory::destruction::Action::Select),
            ClickTarget::Drop => drop,
            ClickTarget::World { .. }
            | ClickTarget::Spawn { .. }
            | ClickTarget::Object { .. }
            | ClickTarget::Door { .. } => false,
            ClickTarget::Dialog { .. }
            | ClickTarget::MapWalk(_)
            | ClickTarget::MapTravel(_)
            | ClickTarget::Health { .. } => named.is_some_and(|named| named.0 == target),
            ClickTarget::BookRow(_)
            | ClickTarget::BookPlace(_)
            | ClickTarget::BookPage(_)
            | ClickTarget::BookEdit(_) => book_control(target, (row, place, turns, book_edit)),
            ClickTarget::SpellGem(number) => spell_gem.is_some_and(|gem| gem.0 == number),
            ClickTarget::HotButton(number) => hot_button.is_some_and(|slot| slot.0 == number),
            ClickTarget::MemorizeGem(number) => gem.is_some_and(|gem| gem.0 == number),
            ClickTarget::Trade(click) => trade == Some(&trading(click)),
            ClickTarget::Tint(number, color) => tint_control(tint, number, color),
            ClickTarget::Give => give,
            ClickTarget::ChatTab(_) | ClickTarget::CharacterList(_) => {
                listed_control(target, (character, chat_tab))
            }
            ClickTarget::Coins(place, coin) => {
                coins.is_some_and(|coins| coins.place == place && coins.coin == coin)
            }
            ClickTarget::Pick(PickButton::Amount) => amount,
            ClickTarget::Pick(button) => pick.is_some_and(|action| Some(*action) == picks(button)),
        };
        if matches && visibility.get() && displayed(entity, layout) {
            let stack = layout.get(entity).map_or(0, |(.., z)| z.map_or(0, |z| z.0));
            if found.is_none_or(|(front, _)| stack > front) {
                found = Some((stack, entity));
            }
        }
    }
    found.map(|(_, entity)| entity)
}

pub(super) fn tint_control(
    action: Option<&crate::inventory::colors::Action>,
    number: i32,
    color: Option<usize>,
) -> bool {
    use crate::inventory::colors::Action;
    action.is_some_and(|action| match (action, color) {
        (Action::Toggle(slot), None) => slot.0 == number,
        (Action::Set(slot, index), Some(color)) => slot.0 == number && *index == color,
        _ => false,
    })
}

/// Whether a control is this button of the skin's effects windows: the
/// lasting one, or the short one.
pub(super) fn effects_button(
    shows: Option<&crate::skinned::Shows>,
    long: bool,
    index: u32,
) -> bool {
    use eq_client_core::buffs::EffectWindow;
    let window = if long {
        EffectWindow::Long
    } else {
        EffectWindow::Short
    };
    shows == Some(&crate::skinned::Shows::Buff(window, index))
}

/// Whether this is the slider a script names.
fn slides(name: SliderClick, (slider, amount): (&crate::skinned::SkinSlider, bool)) -> bool {
    match name {
        SliderClick::Level(level) => slider.level == Some(level),
        SliderClick::Quantity => amount,
    }
}

/// What a quantity picker's button a script names does to the amount; the
/// number box does nothing to it.
pub(super) const fn picks(button: PickButton) -> Option<crate::inventory::SplitAction> {
    use crate::inventory::SplitAction;
    Some(match button {
        PickButton::Less => SplitAction::Less,
        PickButton::More => SplitAction::More,
        PickButton::Min => SplitAction::Minimum,
        PickButton::Max => SplitAction::Maximum,
        PickButton::Confirm => SplitAction::Confirm,
        PickButton::Cancel => SplitAction::Cancel,
        PickButton::Amount => return None,
    })
}
