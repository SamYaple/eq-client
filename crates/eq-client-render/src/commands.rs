//! The Titanium client's slash command names, in the order its parser
//! tries them, and how a typed word resolves among them (eqgame.exe: the
//! command table at 0x78a0cc, 336 entries of 28 bytes; the parser at
//! 0x498b78). The word is compared, letter case aside, as the start of each
//! name in turn, and the first name it starts wins, so an empty word, a bare
//! `/`, is the first entry's, `/who`. A first match on a game master's
//! command does nothing for a player, and the parser does not go on to a
//! later name (0x498eda-0x498ef0). Names, flags and numeric help metadata only; no installed help prose. The
//! table's second `/quit`, which nothing reaches, and its empty terminator
//! are left out.
//!
//! The table matches the program's row for row (read R49-33e): names, the
//! order, the game master's rows (level byte +0xc above 0), and the names
//! that share a handler. No row has an alias (+4), so the program's alias
//! pass before its name pass finds nothing and the order is the names'.
//!
//! A word that starts no name is not the official client's. Only such a
//! word reaches this client's own commands (`/social`, `/pause` inside a
//! social, `/ranged`, `/harmtouch`, `/layonhands`, `/uiscale`). Any other,
//! and a game master's command for a player who isn't one, gets the
//! program's line 0x305c ([`unknown`], read R49-33 a, checklist 6.634).
//! The program's other answer, line 0x21a for a row without flag bit 1 run in
//! character states 3 or 4, waits on a read of that state byte [I]: not
//! built.

/// What a name in the table does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A command of its own.
    Own,
    /// Another name for the command named, sharing its handler.
    Same(&'static str),
    /// A game master's command: nothing for a player.
    Gm,
}

use Kind::{Gm, Own, Same};

pub(crate) mod help;
use help::Category::{Chat, Emote, Guild, Normal, Voice};
type HelpEntry = (help::Category, Option<u32>);

/// The official names, in table order, without their slash.
const NAMES: &[(&str, Kind, Option<HelpEntry>)] = &[
    ("who", Own, Some((Normal, Some(13950)))),
    ("consider", Own, Some((Normal, Some(13951)))),
    ("feedback", Own, Some((Normal, Some(13953)))),
    ("consent", Own, Some((Normal, Some(13954)))),
    ("played", Own, Some((Normal, Some(13955)))),
    ("ignore", Own, Some((Normal, Some(13956)))),
    ("anonymous", Own, Some((Normal, Some(13957)))),
    ("afk", Own, Some((Normal, Some(13958)))),
    ("filter", Own, Some((Normal, Some(13959)))),
    ("assist", Own, Some((Normal, Some(13960)))),
    ("duel", Own, Some((Normal, Some(13961)))),
    ("decline", Own, Some((Normal, Some(13962)))),
    ("split", Own, Some((Normal, Some(13963)))),
    ("autosplit", Own, Some((Normal, Some(13964)))),
    ("quit", Own, Some((Normal, Some(13965)))),
    ("stopsong", Own, Some((Normal, Some(13966)))),
    ("friends", Own, Some((Normal, Some(13967)))),
    ("shield", Own, Some((Normal, Some(14212)))),
    ("shownames", Own, Some((Normal, Some(13968)))),
    ("shownpcnames", Gm, None),
    ("emote", Own, Some((Normal, Some(13970)))),
    (":", Same("emote"), Some((Normal, Some(13971)))),
    ("say", Own, Some((Normal, Some(13972)))),
    ("'", Same("say"), Some((Normal, Some(13973)))),
    ("tell", Own, Some((Normal, Some(13974)))),
    ("msg", Same("tell"), Some((Normal, Some(13975)))),
    ("send", Same("tell"), Some((Normal, Some(13976)))),
    ("ttell", Own, Some((Normal, Some(13977)))),
    ("gsay", Own, Some((Normal, Some(13978)))),
    ("shout", Own, Some((Normal, Some(13979)))),
    ("auction", Own, Some((Normal, Some(13980)))),
    ("ooc", Own, Some((Normal, Some(13981)))),
    ("reply", Own, Some((Normal, Some(13982)))),
    ("channel", Own, Some((Normal, Some(13983)))),
    ("guildsay", Own, Some((Guild, Some(13984)))),
    ("guildinvite", Own, Some((Guild, Some(13985)))),
    ("guildremove", Own, Some((Guild, Some(13986)))),
    ("guilddelete", Own, Some((Guild, Some(13987)))),
    ("guildstatus", Own, Some((Guild, Some(13988)))),
    ("guildleader", Own, Some((Guild, Some(13989)))),
    ("guildwar", Own, Some((Guild, Some(13990)))),
    ("guildpeace", Own, Some((Guild, Some(13991)))),
    ("pet", Own, Some((Normal, Some(13992)))),
    ("petition", Own, Some((Normal, Some(13993)))),
    ("private", Gm, None),
    ("find", Gm, None),
    ("goto", Gm, None),
    ("becomenpc", Gm, None),
    ("searchcorpse", Gm, None),
    ("yell", Own, Some((Normal, Some(13999)))),
    ("motd", Own, Some((Normal, Some(14000)))),
    ("corpse", Own, Some((Normal, Some(14001)))),
    ("corpsedrag", Own, Some((Normal, Some(4068)))),
    ("corpsedrop", Own, Some((Normal, Some(4069)))),
    ("me", Same("emote"), Some((Normal, Some(14002)))),
    ("location", Own, None),
    ("rewind", Own, None),
    ("melody", Own, None),
    ("adriver", Own, None),
    ("sdriver", Same("adriver"), None),
    ("chat", Own, Some((Chat, Some(14006)))),
    ("join", Own, Some((Chat, Some(14007)))),
    ("leave", Own, Some((Chat, Some(14008)))),
    ("leaveall", Own, Some((Chat, Some(14009)))),
    ("list", Own, Some((Chat, Some(14010)))),
    ("announce", Own, Some((Chat, Some(14011)))),
    ("1", Own, Some((Chat, Some(14012)))),
    ("2", Own, Some((Chat, Some(14013)))),
    ("3", Own, Some((Chat, Some(14014)))),
    ("4", Own, Some((Chat, Some(14015)))),
    ("5", Own, Some((Chat, Some(14016)))),
    ("6", Own, Some((Chat, Some(14017)))),
    ("7", Own, Some((Chat, Some(14018)))),
    ("8", Own, Some((Chat, Some(14019)))),
    ("9", Own, Some((Chat, Some(14020)))),
    ("10", Own, Some((Chat, Some(14021)))),
    ("autojoin", Own, Some((Chat, Some(14022)))),
    ("keys", Own, Some((Normal, Some(7522)))),
    ("mp3", Own, Some((Normal, Some(7530)))),
    ("map", Own, Some((Normal, Some(15042)))),
    ("claim", Own, Some((Normal, Some(3346)))),
    ("indicator", Own, Some((Normal, Some(4058)))),
    ("guidehelp", Own, Some((Normal, Some(3554)))),
    ("stopcast", Own, Some((Normal, Some(3557)))),
    ("netstats", Own, None),
    ("bandolier", Own, None),
    ("potionbelt", Own, None),
    ("veteranReward", Own, Some((Normal, None))),
    ("testbuffme", Own, Some((Normal, None))),
    ("beta", Own, Some((Normal, None))),
    ("betabuff", Own, Some((Normal, None))),
    ("deny", Own, Some((Normal, Some(9506)))),
    ("emoteworld", Gm, None),
    ("system", Own, None),
    ("url", Own, None),
    ("www", Own, None),
    ("spellscribe", Own, None),
    ("smile", Own, Some((Emote, Some(14023)))),
    ("hail", Own, Some((Emote, Some(14024)))),
    ("frown", Own, Some((Emote, Some(14025)))),
    ("laugh", Own, Some((Emote, Some(14026)))),
    ("cry", Own, Some((Emote, Some(14027)))),
    ("chuckle", Own, Some((Emote, Some(14028)))),
    ("hug", Own, Some((Emote, Some(14029)))),
    ("poke", Own, Some((Emote, Some(14030)))),
    ("bow", Own, Some((Emote, Some(14031)))),
    ("bounce", Own, Some((Emote, Some(14032)))),
    ("panic", Own, Some((Emote, Some(14033)))),
    ("nod", Own, Some((Emote, Some(14034)))),
    ("rofl", Own, Some((Emote, Some(14035)))),
    ("wave", Own, Some((Emote, Some(14036)))),
    ("cheer", Own, Some((Emote, Some(14037)))),
    ("gesture", Own, Some((Emote, Some(14038)))),
    ("rude", Same("gesture"), Some((Emote, Some(14039)))),
    ("flipoff", Same("gesture"), Some((Emote, Some(14040)))),
    ("bird", Same("gesture"), Some((Emote, Some(14041)))),
    ("finger", Same("gesture"), Some((Emote, Some(14042)))),
    ("agree", Own, Some((Emote, Some(14043)))),
    ("amaze", Own, Some((Emote, Some(14044)))),
    ("apologize", Own, Some((Emote, Some(14045)))),
    ("applaud", Own, Some((Emote, Some(14046)))),
    ("plead", Own, Some((Emote, Some(14047)))),
    ("bite", Own, Some((Emote, Some(14048)))),
    ("bleed", Own, Some((Emote, Some(14049)))),
    ("blink", Own, Some((Emote, Some(14050)))),
    ("blush", Own, Some((Emote, Some(14051)))),
    ("boggle", Own, Some((Emote, Some(14052)))),
    ("bonk", Own, Some((Emote, Some(14053)))),
    ("bored", Own, Some((Emote, Some(14054)))),
    ("brb", Own, Some((Emote, Some(14055)))),
    ("burp", Own, Some((Emote, Some(14056)))),
    ("bye", Own, Some((Emote, Some(14057)))),
    ("cackle", Own, Some((Emote, Some(14058)))),
    ("calm", Own, Some((Emote, Some(14059)))),
    ("clap", Own, Some((Emote, Some(14060)))),
    ("comfort", Own, Some((Emote, Some(14061)))),
    ("congratulate", Own, Some((Emote, Some(14062)))),
    ("cough", Own, Some((Emote, Some(14063)))),
    ("cringe", Own, Some((Emote, Some(14064)))),
    ("curious", Own, Some((Emote, Some(14065)))),
    ("dance", Own, Some((Emote, Some(14066)))),
    ("drool", Own, Some((Emote, Some(14067)))),
    ("duck", Own, Some((Emote, Some(14068)))),
    ("eye", Own, Some((Emote, Some(14069)))),
    ("gasp", Own, Some((Emote, Some(14070)))),
    ("giggle", Own, Some((Emote, Some(14071)))),
    ("glare", Own, Some((Emote, Some(14072)))),
    ("grin", Own, Some((Emote, Some(14073)))),
    ("groan", Own, Some((Emote, Some(14074)))),
    ("grovel", Own, Some((Emote, Some(14075)))),
    ("happy", Own, Some((Emote, Some(14076)))),
    ("hungry", Own, Some((Emote, Some(14077)))),
    ("introduce", Own, Some((Emote, Some(14078)))),
    ("jk", Own, Some((Emote, Some(14079)))),
    ("kneel", Own, Some((Emote, Some(14080)))),
    ("lost", Own, Some((Emote, Some(14081)))),
    ("massage", Own, Some((Emote, Some(14082)))),
    ("moan", Own, Some((Emote, Some(14083)))),
    ("mourn", Own, Some((Emote, Some(14084)))),
    ("peer", Own, Some((Emote, Some(14085)))),
    ("point", Own, Some((Emote, Some(14086)))),
    ("ponder", Own, Some((Emote, Some(14087)))),
    ("puzzle", Own, Some((Emote, Some(14088)))),
    ("raise", Own, Some((Emote, Some(14089)))),
    ("ready", Own, Some((Emote, Some(14090)))),
    ("roar", Own, Some((Emote, Some(14091)))),
    ("salute", Own, Some((Emote, Some(14092)))),
    ("shiver", Own, Some((Emote, Some(14093)))),
    ("shrug", Own, Some((Emote, Some(14094)))),
    ("sigh", Own, Some((Emote, Some(14095)))),
    ("smirk", Own, Some((Emote, Some(14096)))),
    ("snarl", Own, Some((Emote, Some(14097)))),
    ("snicker", Own, Some((Emote, Some(14098)))),
    ("stare", Own, Some((Emote, Some(14099)))),
    ("tap", Own, Some((Emote, Some(14100)))),
    ("tease", Own, Some((Emote, Some(14101)))),
    ("thank", Own, Some((Emote, Some(14102)))),
    ("thirsty", Own, Some((Emote, Some(14103)))),
    ("veto", Own, Some((Emote, Some(14104)))),
    ("welcome", Own, Some((Emote, Some(14105)))),
    ("whine", Own, Some((Emote, Some(14106)))),
    ("whistle", Own, Some((Emote, Some(14107)))),
    ("yawn", Own, Some((Emote, Some(14108)))),
    ("smack", Own, Some((Emote, Some(14110)))),
    ("pat", Own, Some((Emote, Some(14111)))),
    ("fidget", Own, Some((Emote, Some(14112)))),
    ("flex", Own, Some((Emote, Some(14113)))),
    ("nudge", Own, Some((Emote, Some(14114)))),
    ("purr", Own, Some((Emote, Some(14115)))),
    ("kiss", Own, None),
    ("time", Own, Some((Normal, Some(14117)))),
    ("discipline", Own, Some((Normal, Some(14118)))),
    ("random", Own, Some((Normal, Some(14120)))),
    ("summon", Gm, None),
    ("broadcast", Gm, None),
    ("lastname", Gm, None),
    ("zone", Gm, None),
    ("kick", Gm, None),
    ("kill", Gm, None),
    ("delcorpse", Gm, None),
    ("hideme", Gm, None),
    ("servers", Gm, None),
    ("height", Gm, None),
    ("exit", Own, Some((Normal, Some(14134)))),
    ("loot", Own, Some((Normal, Some(14135)))),
    ("selfkill", Gm, Some((Normal, Some(6177)))),
    ("roleplay", Own, Some((Normal, Some(14136)))),
    ("follow", Own, Some((Normal, Some(14137)))),
    ("report", Own, Some((Normal, Some(14138)))),
    ("surname", Own, Some((Normal, Some(14139)))),
    ("log", Own, Some((Normal, Some(14141)))),
    ("toggletell", Gm, None),
    ("inquire", Gm, None),
    ("praise", Gm, None),
    ("warn", Gm, None),
    ("movelog", Own, Some((Normal, Some(14150)))),
    ("hidecorpses", Own, Some((Normal, Some(14151)))),
    ("reverb", Own, Some((Normal, Some(14153)))),
    ("fastdrop", Own, Some((Normal, Some(14154)))),
    ("trackplayers", Own, Some((Normal, Some(14155)))),
    ("stoptracking", Own, Some((Normal, Some(6777)))),
    ("help", Own, Some((Normal, Some(14156)))),
    ("lfg", Own, Some((Normal, Some(14157)))),
    ("approval", Gm, None),
    ("sit", Own, Some((Normal, Some(14159)))),
    ("stand", Own, Some((Normal, Some(14160)))),
    ("book", Own, Some((Normal, Some(14161)))),
    ("cast", Own, Some((Normal, Some(14162)))),
    ("doability", Own, Some((Normal, Some(14163)))),
    ("whotarget", Own, Some((Normal, Some(14164)))),
    ("language", Own, Some((Normal, Some(14165)))),
    ("target", Own, Some((Normal, Some(14166)))),
    ("camp", Own, Some((Normal, Some(14167)))),
    ("attack", Own, Some((Normal, Some(14168)))),
    ("invite", Own, Some((Normal, Some(14169)))),
    ("disband", Own, Some((Normal, Some(14170)))),
    ("note", Own, Some((Normal, Some(14171)))),
    ("usercolor", Own, Some((Normal, Some(14173)))),
    ("resetwindows", Same("reverb"), None),
    ("mcicontrol", Own, Some((Normal, Some(14175)))),
    ("popmail", Same("reverb"), None),
    ("dynamiclights", Own, Some((Normal, Some(14178)))),
    ("chatfontsize", Own, Some((Normal, Some(14179)))),
    ("lootnodrop", Own, Some((Normal, Some(14180)))),
    ("reversesound", Own, Some((Normal, Some(14181)))),
    ("emotezone", Gm, None),
    ("invwinlabels", Own, Some((Normal, Some(14183)))),
    ("tracksort", Own, Some((Normal, Some(14184)))),
    ("trackfilter", Own, Some((Normal, Some(14185)))),
    ("mousespeed", Own, Some((Normal, Some(14186)))),
    ("gems", Own, Some((Normal, Some(14187)))),
    ("toggleinspect", Own, Some((Normal, Some(8510)))),
    ("inspect", Own, Some((Normal, Some(14188)))),
    ("open", Own, Some((Normal, Some(8513)))),
    ("barter", Own, None),
    ("buyer", Own, None),
    ("showspelleffects", Own, Some((Normal, Some(14190)))),
    ("combatmusic", Own, Some((Normal, Some(7526)))),
    ("mixahead", Own, Some((Normal, Some(7527)))),
    ("guildmotd", Own, Some((Guild, Some(14191)))),
    ("charinfo", Own, Some((Normal, Some(14192)))),
    ("safelock", Own, Some((Normal, Some(14193)))),
    ("alternateadv", Own, None),
    ("targetgroupbuff", Own, Some((Normal, Some(14196)))),
    ("tgb", Same("targetgroupbuff"), Some((Normal, Some(14197)))),
    ("hotbutton", Own, Some((Normal, Some(14198)))),
    ("particledensity", Own, None),
    ("facepick", Own, None),
    ("dismount", Own, Some((Normal, Some(14201)))),
    ("rtarget", Own, Some((Normal, Some(14202)))),
    ("showgrass", Own, Some((Normal, Some(14203)))),
    ("dopropertinting", Own, Some((Normal, Some(14207)))),
    ("makeleader", Own, Some((Normal, Some(5043)))),
    ("fullscreen", Own, Some((Normal, None))),
    ("viewport", Own, Some((Normal, Some(14210)))),
    ("clearchat", Own, Some((Normal, Some(3127)))),
    ("bazaar", Own, Some((Normal, Some(4501)))),
    ("trader", Own, Some((Normal, Some(4502)))),
    ("bugreport", Own, Some((Normal, Some(13952)))),
    ("loadskin", Own, Some((Normal, Some(3123)))),
    ("getguildmotd", Own, Some((Guild, Some(5120)))),
    ("memspellset", Own, Some((Normal, Some(3341)))),
    ("autoinventory", Own, Some((Normal, Some(9079)))),
    ("adventure", Gm, Some((Normal, Some(5148)))),
    ("dzhelp", Own, Some((Normal, Some(3550)))),
    ("dzlisttimers", Own, Some((Normal, Some(3548)))),
    ("dzaddplayer", Own, Some((Normal, Some(3543)))),
    ("dzremoveplayer", Own, Some((Normal, Some(3544)))),
    ("dzswapplayer", Own, Some((Normal, Some(3545)))),
    ("dzmakeleader", Own, Some((Normal, Some(3546)))),
    ("dzplayerlist", Own, Some((Normal, Some(3547)))),
    ("dzquit", Own, Some((Normal, Some(3549)))),
    ("taskaddplayer", Own, Some((Normal, Some(8903)))),
    ("taskremoveplayer", Own, Some((Normal, Some(8904)))),
    ("taskplayerlist", Own, Some((Normal, Some(8906)))),
    ("taskmakeleader", Own, Some((Normal, Some(8950)))),
    ("tasktimers", Own, Some((Normal, Some(8988)))),
    ("taskquit", Own, Some((Normal, Some(8907)))),
    ("taskhelp", Own, Some((Normal, Some(8949)))),
    ("gmarknpc", Own, Some((Normal, Some(8813)))),
    ("rmarknpc", Own, Some((Normal, Some(8814)))),
    ("marknpc", Same("gmarknpc"), Some((Normal, Some(8815)))),
    ("clearmarks", Own, Some((Normal, Some(8816)))),
    ("findpc", Own, Some((Normal, Some(8817)))),
    ("inspectbuffs", Own, Some((Normal, Some(8813)))),
    ("webupdate", Own, Some((Normal, Some(14209)))),
    ("viewpetition", Own, Some((Normal, Some(5056)))),
    ("deletepetition", Own, Some((Normal, Some(5057)))),
    ("bodytint", Own, Some((Normal, None))),
    ("raidwindow", Own, None),
    ("makeraidleader", Own, None),
    ("raidinvite", Own, None),
    ("raiddecline", Own, None),
    ("raidaccept", Own, None),
    ("raiddisband", Own, None),
    ("setloottype", Own, None),
    ("addraidlooter", Own, None),
    ("removeraidlooter", Own, None),
    ("rsay", Own, None),
    ("summoncorpse", Gm, None),
    ("sheathe", Own, None),
    ("fontface", Own, None),
    ("aggressive", Own, None),
    ("outputfile", Own, None),
    ("vplay", Own, Some((Voice, Some(6013)))),
    ("vtell", Own, Some((Voice, Some(6014)))),
    ("vgroup", Own, Some((Voice, Some(6015)))),
    ("vraid", Own, Some((Voice, Some(6016)))),
    ("shadows", Own, Some((Normal, Some(7000)))),
    ("autofire", Own, Some((Normal, Some(392)))),
    ("setstartcity", Own, Some((Normal, None))),
    ("changename", Own, Some((Normal, Some(5969)))),
    ("resetaas", Own, None),
    ("resetCreationServer", Own, None),
];

/// This client's own commands, which no official name starts with.
const OURS: &[&str] = &[
    "boat",
    "social",
    "pause",
    "ranged",
    "harmtouch",
    "layonhands",
    "uiscale",
];

/// What a typed command word resolves to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Resolved {
    /// The official command, by the name its handler goes by.
    Official(&'static str),
    /// One of this client's own commands, by its name.
    Ours(&'static str),
    /// A game master's command, or a word that is no command: nothing.
    Nothing,
}

/// The command a typed word, without its slash, resolves to.
pub(crate) fn resolve(word: &str) -> Resolved {
    match NAMES.iter().find(|(name, _, _)| starts(name, word)) {
        Some((name, Own, _) | (_, Same(name), _)) => Resolved::Official(name),
        Some((_, Gm, _)) => Resolved::Nothing,
        None => OURS
            .iter()
            .find(|name| name.eq_ignore_ascii_case(word))
            .map_or(Resolved::Nothing, |name| Resolved::Ours(name)),
    }
}

/// The program's line for a slash word with no command (0x498b78).
pub(crate) const UNKNOWN_LINE: u32 = 0x305c;
/// Its chat colour.
pub(crate) const UNKNOWN_COLOUR: u32 = 0xd;
/// This client's words for it where the installation lacks the line.
pub(crate) const UNKNOWN_WORDS: &str = "That is not a command.";

/// Whether a typed slash line's word is first matched by a game master's
/// command, which the program runs for a GM (spawn +0x256) and answers as
/// an unknown word for anyone else (0x498eda-0x498ef0).
pub(crate) fn game_masters(line: &str) -> bool {
    line.strip_prefix('/').is_some_and(|command| {
        let end = command.find(char::is_whitespace).unwrap_or(command.len());
        let word = &command[..end];
        NAMES
            .iter()
            .find(|(name, _, _)| starts(name, word))
            .is_some_and(|(_, kind, _)| *kind == Gm)
    })
}

/// Whether a slash line that resolved to nothing gets the program's line
/// 0x305c: always, but for a game master's command typed by a GM. The
/// program runs that one; its handlers are game master tools this client
/// hasn't built, so it passes over without a line [I] (a GM's `#` line
/// reaches the server instead). Titanium's line only: the Mac program's
/// answer is unread, so a Mac-era or `RoF2` session stays silent as before.
pub(crate) fn unknown(line: &str, world: &eq_client_core::world::ClientWorld) -> bool {
    let titanium = crate::generations::dialect(world.generation()).says_unknown_command;
    let gm = world.player().is_some_and(crate::languages::game_master);
    titanium && line.starts_with('/') && !(gm && game_masters(line))
}

/// Says the program's line for a slash word with no command for this player
/// (read R49-33 a, 0x498b78, checklist 6.634), where the program says it.
pub(crate) fn say_unknown(
    line: &str,
    world: &eq_client_core::world::ClientWorld,
    asks: &mut eq_client_state::asks::Asks,
) {
    if unknown(line, world) {
        asks.ask(crate::reports::ReportLine::new(
            UNKNOWN_LINE,
            UNKNOWN_COLOUR,
            UNKNOWN_WORDS,
        ));
    }
}

/// Whether `word` starts `name`, letter case aside.
fn starts(name: &str, word: &str) -> bool {
    name.len() >= word.len()
        && name.is_char_boundary(word.len())
        && name[..word.len()].eq_ignore_ascii_case(word)
}

/// A typed line as the commands read it: a slash command with its word
/// spelled out as the name it resolves to, the words after it unchanged.
/// None when the word resolves to nothing. A line that is no slash command
/// is unchanged.
pub(crate) fn spelled(line: &str) -> Option<std::borrow::Cow<'_, str>> {
    let Some(command) = line.strip_prefix('/') else {
        return Some(punctuated(line).map_or_else(|| line.into(), Into::into));
    };
    let end = command.find(char::is_whitespace).unwrap_or(command.len());
    let (word, rest) = command.split_at(end);
    match resolve(word) {
        Resolved::Official(name) | Resolved::Ours(name) => Some(format!("/{name}{rest}").into()),
        Resolved::Nothing => None,
    }
}

/// A line whose first character, after any spaces, is neither a letter, a
/// digit nor a slash takes that character as its command word, with any
/// spaces after it skipped (0x498b78): `'` says the rest and `:` emotes it.
/// None for any other line, which stays as typed.
fn punctuated(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    let first = trimmed
        .chars()
        .next()
        .filter(|first| !first.is_alphanumeric() && *first != '/')?;
    match resolve(&first.to_string()) {
        Resolved::Official(name) => Some(format!(
            "/{name} {}",
            trimmed[first.len_utf8()..].trim_start()
        )),
        Resolved::Ours(_) | Resolved::Nothing => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_says_and_a_colon_emotes_the_rest_of_the_line() {
        let spelled = |line| spelled(line).map(std::borrow::Cow::into_owned);
        assert_eq!(spelled("'hello").as_deref(), Some("/say hello"));
        assert_eq!(
            spelled("'   hello there").as_deref(),
            Some("/say hello there")
        );
        assert_eq!(spelled("  :waves").as_deref(), Some("/emote waves"));
        // Other punctuation, a channel's `;` and the second service's `[`
        // stay as typed.
        assert_eq!(spelled("!hello").as_deref(), Some("!hello"));
        assert_eq!(spelled(";1 hello").as_deref(), Some(";1 hello"));
        assert_eq!(spelled("hello").as_deref(), Some("hello"));
    }

    #[test]
    fn a_word_is_the_first_name_it_starts() {
        let official = |word| match resolve(word) {
            Resolved::Official(name) => Some(name),
            _ => None,
        };
        assert_eq!(official(""), Some("who"));
        assert_eq!(official("s"), Some("split"));
        assert_eq!(official("SH"), Some("shield"));
        assert_eq!(official("sho"), Some("shownames"));
        assert_eq!(official("g"), Some("gsay"));
        assert_eq!(official("gu"), Some("guildsay"));
        assert_eq!(official("guild"), Some("guildsay"));
        assert_eq!(official("guildi"), Some("guildinvite"));
        assert_eq!(official("l"), Some("location"));
        assert_eq!(official("loc"), Some("location"));
        assert_eq!(official("raid"), Some("raidwindow"));
        assert_eq!(official("rs"), Some("rsay"));
        assert_eq!(official("e"), Some("emote"));
        assert_eq!(official("me"), Some("emote"));
        assert_eq!(official("m"), Some("tell"));
        assert_eq!(official("se"), Some("tell"));
        assert_eq!(official("disc"), Some("discipline"));
        assert_eq!(official("q"), Some("quit"));
        assert_eq!(official("ex"), Some("exit"));
        assert_eq!(official("fo"), Some("follow"));
        assert_eq!(official("au"), Some("autosplit"));
        assert_eq!(official("r"), Some("reply"));
        assert_eq!(official("rt"), Some("rtarget"));
        assert_eq!(official("tgb"), Some("targetgroupbuff"));
    }

    #[test]
    fn a_game_masters_command_or_no_command_is_nothing() {
        // The first match is a game master's, though a later name starts so too.
        for word in [
            "b", "z", "go", "su", "hi", "he", "del", "to", "shownp", "emotew",
        ] {
            assert_eq!(resolve(word), Resolved::Nothing, "{word}");
        }
        assert_eq!(resolve("group"), Resolved::Nothing);
        assert_eq!(resolve("whoever"), Resolved::Nothing);
        assert_eq!(resolve("splits"), Resolved::Nothing);
    }

    #[test]
    fn an_unknown_word_gets_the_programs_line_but_a_gms_own_command_runs() {
        use crate::online::{OnlineState, testing as session};
        use eq_client_core::GameDialect;
        let world = |gm: bool, generation| {
            let mut online = OnlineState::new(true);
            let mut player = session::player(7);
            player.appearance.titanium_gm = Some(u32::from(gm));
            session::admit(&mut online, 1, player);
            session::generation(&mut online, generation);
            online
        };
        // A player who isn't a GM: no command and a GM's command alike.
        let player = world(false, GameDialect::Titanium);
        for line in ["/zone qeynos", "/b", "/group hi", "/whoever", "/soc"] {
            assert!(unknown(line, player.world()), "{line}");
        }
        // A GM: the program runs the GM's command (its handler is unbuilt
        // here, so nothing is said); a word that is no command still gets
        // the line.
        let gm = world(true, GameDialect::Titanium);
        for line in ["/zone qeynos", "/b", "/shownp", "/summoncorpse"] {
            assert!(game_masters(line), "{line}");
            assert!(!unknown(line, gm.world()), "{line}");
        }
        assert!(unknown("/group hi", gm.world()));
        assert!(!game_masters("/who"));
        assert!(!game_masters("zone"));
        // Only a slash line, and only where the Titanium program is read.
        assert!(!unknown("zone", player.world()));
        for generation in [GameDialect::EqMac, GameDialect::Rof2] {
            assert!(!unknown("/whoever", world(false, generation).world()));
        }
    }

    #[test]
    fn only_a_word_no_official_name_starts_reaches_our_commands() {
        assert_eq!(resolve("social"), Resolved::Ours("social"));
        assert_eq!(resolve("Ranged"), Resolved::Ours("ranged"));
        assert_eq!(resolve("harmtouch"), Resolved::Ours("harmtouch"));
        assert_eq!(resolve("layonhands"), Resolved::Ours("layonhands"));
        assert_eq!(resolve("UiScale"), Resolved::Ours("uiscale"));
        // An official name comes first.
        assert_eq!(resolve("ran"), Resolved::Official("random"));
        assert_eq!(resolve("h"), Resolved::Official("hail"));
        // Our names are whole words only.
        assert_eq!(resolve("soc"), Resolved::Nothing);
    }

    #[test]
    fn a_line_is_spelled_with_its_commands_name() {
        assert_eq!(spelled("/s 1 2").as_deref(), Some("/split 1 2"));
        assert_eq!(spelled("/ all").as_deref(), Some("/who all"));
        assert_eq!(spelled("/").as_deref(), Some("/who"));
        assert_eq!(spelled("/msg Name  hi").as_deref(), Some("/tell Name  hi"));
        assert_eq!(spelled("hello").as_deref(), Some("hello"));
        assert_eq!(spelled("/zone qeynos"), None);
        assert_eq!(spelled("/group hi"), None);
    }

    #[test]
    fn a_spelled_line_spells_the_same_again() {
        // A typed line is spelled out, and a game command spells what it is
        // handed again, so each name must resolve to itself.
        for (name, kind, _) in NAMES {
            let line = format!("/{name} words");
            let once = spelled(&line).map(std::borrow::Cow::into_owned);
            match kind {
                Gm => assert_eq!(once, None, "{name}"),
                Own | Same(_) => {
                    let once = once.unwrap();
                    let target = match kind {
                        Same(target) => target,
                        _ => name,
                    };
                    assert_eq!(once, format!("/{target} words"), "{name}");
                    assert_eq!(spelled(&once).as_deref(), Some(once.as_str()), "{name}");
                }
            }
        }
        for name in OURS {
            let line = format!("/{name}");
            assert_eq!(spelled(&line).as_deref(), Some(line.as_str()));
        }
    }

    #[test]
    fn the_table_holds_each_name_once_and_aliases_name_commands() {
        for (index, (name, kind, _)) in NAMES.iter().enumerate() {
            assert!(
                !NAMES[..index].iter().any(|(earlier, _, _)| earlier == name),
                "{name}"
            );
            if let Same(own) = kind {
                assert!(
                    NAMES
                        .iter()
                        .any(|(other, kind, _)| other == own && *kind == Own)
                );
            }
        }
        for name in OURS {
            assert!(!NAMES.iter().any(|(official, _, _)| {
                official.len() >= name.len() && official[..name.len()].eq_ignore_ascii_case(name)
            }));
        }
    }
}
