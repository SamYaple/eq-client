use super::*;

const P99: Option<Expansions> = Some(Expansions(0x3));
const LUCLIN: Option<Expansions> = Some(Expansions(0x7));
const POP_ONLY: Option<Expansions> = Some(Expansions(0x8));

#[test]
fn the_word_is_facepick_in_any_case_with_or_without_words() {
    let asked = crate::chat::commands::testing::asked::<Asked>;
    assert!(asked("/facepick").is_some());
    assert!(asked("/FacePick now").is_some());
    assert!(asked("/facepicks").is_none());
    assert!(asked("facepick").is_none());
    assert!(asked("/face").is_none());
}

#[test]
fn a_player_without_the_luclin_or_pop_bit_gets_nothing_at_all() {
    for model in [Generation::Classic, Generation::Luclin] {
        assert_eq!(answer(P99, false, model), Answer::Nothing);
        assert_eq!(answer(None, false, model), Answer::Nothing);
    }
}

#[test]
fn past_the_gate_an_old_model_hears_the_pre_luclin_line() {
    assert_eq!(
        answer(LUCLIN, false, Generation::Classic),
        Answer::PreLuclin
    );
    assert_eq!(
        answer(POP_ONLY, false, Generation::Classic),
        Answer::PreLuclin
    );
}

#[test]
fn past_the_gate_a_luclin_model_gets_the_window() {
    assert_eq!(answer(LUCLIN, false, Generation::Luclin), Answer::Window);
}

#[test]
fn a_game_master_passes_the_gate_on_any_server() {
    assert_eq!(answer(P99, true, Generation::Classic), Answer::PreLuclin);
    assert_eq!(answer(None, true, Generation::Luclin), Answer::Window);
}
