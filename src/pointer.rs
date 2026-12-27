//! How a message points to past sessions, in a few languages.
//!
//! This does not have to notice everything. For the rest there is the skill,
//! which Claude opens when it understands a message that way.

use std::sync::LazyLock;

use regex::{Regex, RegexSet};

use crate::past::{Asks, asks_about_the_past};
use crate::query::fold;

/// How a message points to earlier work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pointer {
    /// It asks which sessions there are, or wants something done with those of
    /// some time or state.
    Sessions,
    /// The same, but it also says what they were about.
    SessionsAbout,
    /// It speaks of an earlier conversation, or of what was said or agreed in one.
    Clear,
    /// It has words that are often used for that, and for other things as well.
    Vague,
    /// It asks about something that has happened, and nothing but the tense tells.
    /// That is also how one asks about what happened a minute ago.
    Past(Asks),
    /// It wants to go on where something stopped. In a new conversation that
    /// was an earlier one, and otherwise it is this one.
    GoingOn,
}

impl Pointer {
    /// Finds out how a message points to earlier work.
    pub(crate) fn of(message: &str) -> Option<Self> {
        // Compared with text without accents, so without them here as well. Knowing only
        // ASCII letters (-u) makes this quick to prepare, which happens for every message.
        const CLEAR: &str = r"(?x-u)
            # English
              \b(?:last|previous|earlier|past|prior)\ (?:session|chat|conversation|discussion)\b
            | \b(?:do\ you|you)\ (?:remember|recall)\b | \bremember\ (?:when|what|which|how|that|the|our|we)\b
            | \bdid\ we\ (?:talk|discuss|decide|agree|choose|settle|conclude|say)\b
            | \bwe\ (?:already\ |previously\ |had\ |have\ )?(?:talked|spoke|discussed|decided|agreed|chose|settled|concluded)\b
            # Turkish: the ending of 'konusmustuk' says that we had done something
            | \b\w+m[iu]st[iu]k\b | \b(?:anlat|bahset|de|konus|sor|soyle)m[iu]st[iu](?:m|n|niz|nuz)\b
            | \b\w+m[iu]st[iu]\w*\ ya\b | \bhani\b(?u:.)*?\B(?:m[iu]st[iu]|[iu]yordu)
            | \b(?:gecen|onceki|eski)\ (?:oturum|session|sohbet|konusma|chat)(?:[a-km-z]\w*)?\b
            | \bhatirl(?:iyor|ar\ mi|adin)\w*
            # German
            | \b(?:letzte[nsr]?|vorige[nsr]?)\ (?:sitzung|session|gesprach|unterhaltung)\b | \berinnerst\ du\b | \bhatten\ wir\b
            | \b(?:haben\ wir|wir\ haben)\b(?u:.){0,60}?\b(?:besprochen|entschieden|beschlossen|vereinbart|gesagt)\b
            # French
            | \b(?:derniere|autre)\ (?:session|conversation)\b | \b(?:session|conversation)\ precedente\b
            | \btu\ te\ souviens\b | \b(?:on\ avait|nous\ avions)\b
            | \b(?:on\ a|nous\ avons)\ (?:dit|decide|choisi|discute|parle|convenu)\b
            # Spanish, Portuguese and Italian
            | \b(?:sesion|conversacion|sessao|conversa)\ (?:anterior|pasada|passada)\b | \b(?:recuerdas|te\ acuerdas|lembras?)\b
            | \b(?:habiamos|hablamos|decidimos|acordamos|quedamos|tinhamos|falamos|combinamos)\b
            | \b(?:sessione|conversazione)\ (?:precedente|scorsa)\b | \bti\ ricordi\b | \b(?:avevamo|abbiamo)\ (?:detto|deciso|parlato|scelto)\b
        ";
        const VAGUE: &str = r"(?x-u)
            # English
              \b(?:last|previous|earlier|past|prior)\ (?:time|week|month|night|sessions|chats|conversations|discussions)s?\b | \byesterday\b | \bpreviously\b
            | \b(?:other|another|which)\ (?:session|chat|conversation)s?\b
            | \b(?:session|chat|conversation)\ (?:about|on|where)\b
            | \bremind\ me\b | \b(?:did|have|had)\ we\b | \b(?:that\ time|back\ (?:then|when))\b
            | \bwe\ (?:already\ |previously\ |had\ |have\ )?(?:planned|tried|changed|fixed|built|wrote|worked|used|did|set\ up)\b
            # Turkish
            | \b(?:gecen|onceki|diger|baska(?:\ bir)?|eski|obur)\ (?:sefer|defa|gun|hafta|ay)\b | \bhatirl[ai]\w* | \bdaha\ once\b
            | \b(?:diger|baska(?:\ bir)?|obur)\ (?:oturum\w*|session\w*|sohbet\w*|konusma\w*|chat\w*)\b
            | \b(?:gecen|onceki|eski|hangi)\ (?:oturum|session|sohbet|konusma|chat)\w* | \b(?:oturum|session|sohbet|chat)\w*\ vardi\b
            | \bile\ ilgili\ (?:\w+\ ){0,3}(?:oturum|session|sohbet|chat)\w*
            | \b\w+m[iu]st[iu](?:m|n|niz|nuz)?\b | \bhani\b | \b(?:\w+[iu]yordu\w*|vardi)\ ya\b
            | \b(?:ne|nasil|kim|hangi\w*|nere\w*)y?di\b | \bm[iu]yd[iu](?:k|m|n|niz|nuz)?\b
            | \ben\ son\b(?u:.){0,60}?\b\w+[dt][iu][km]\b | \ben\ son\ (?:ne|hangi|nerede|nasil|kac)\b
            # German
            | \b(?:letzte[nsr]?|vorige[nsr]?)\ (?:mal|woche)\b | \bgestern\b | \bneulich\b
            | \b(?:haben\ wir|wir\ haben)\b(?u:.){0,60}?\b(?:gewahlt|gemacht|geandert)\b
            # French. 'hier' alone is also German, where it means 'here'
            | \bla\ derniere\ fois\b | \bderniere\ semaine\b | \b(?:hier\ soir|avant-hier)\b | \bd(?u:.)hier\b
            | \b(?:on\ a|nous\ avons)\ (?:fait|change)\b
            # Spanish, Portuguese and Italian
            | \bultima\ (?:vez|volta)\b | \b(?:ayer|ontem|ieri)\b | \b(?:avevamo|abbiamo)\ fatto\b
        ";
        const GOING_ON: &str = r"(?x-u)
            \b(?:we|you)\ (?:leave|left)\ off\b
            | \bkaldi(?:gimiz|gim|k)\ yer\w* | \bnerede\ kal(?:dik|mis)\w*
        ";
        static PATTERNS: LazyLock<RegexSet> = LazyLock::new(|| {
            let patterns = [CLEAR, VAGUE, GOING_ON];
            RegexSet::new(patterns).expect("built-in patterns are valid")
        });
        if let Some(pointer) = asks_for_sessions(message) {
            return Some(pointer);
        }
        let found = PATTERNS.matches(&fold(message));
        let pointers = [Self::Clear, Self::Vague, Self::GoingOn];
        let found = found.iter().next().map(|first| pointers[first]);
        found.or_else(|| asks_about_the_past(message).map(Self::Past))
    }
}

/// Finds out whether a message is about which sessions there are.
///
/// There are too many ways to say this for patterns. So this weighs the words
/// of a sentence that speaks of sessions. Many programs have sessions as well,
/// and a sentence about those can have some of the same words. So one of them
/// is not enough, and a word that belongs to a program counts against it.
fn asks_for_sessions(message: &str) -> Option<Pointer> {
    // Few messages speak of sessions at all.
    let names = || SESSION.split_whitespace();
    let folded = fold(message);
    if !names().any(|name| folded.contains(name.trim_end_matches('*'))) {
        return None;
    }
    let mut pointer = None;
    for line in message.lines() {
        for parts in sentences(&fold(line)) {
            let sentence = parts.concat();
            // "I lost track, show my sessions" has two parts, and one of them is enough.
            let asks = |words: &[&str]| evidence(words) >= ENOUGH;
            if speaks_of_a_program(&sentence)
                || !(asks(&sentence) || parts.iter().any(|part| asks(part)))
            {
                continue;
            }
            if !names_a_topic(&sentence) {
                return Some(Pointer::Sessions);
            }
            pointer = Some(Pointer::SessionsAbout);
        }
    }
    pointer
}

/// Takes a line apart into sentences, these into the parts between commas, and
/// these into words. The dot in "4.5" ends no sentence.
fn sentences(line: &str) -> Vec<Vec<Vec<&str>>> {
    let mut sentences = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        let ends = |(at, c): (usize, char)| {
            let end = at + c.len_utf8();
            let next = rest[end..].chars().next();
            let is_end = matches!(c, '.' | '!' | '?') && next.is_none_or(char::is_whitespace);
            is_end.then_some(end)
        };
        let end = rest.char_indices().find_map(ends).unwrap_or(rest.len());
        let sentence;
        (sentence, rest) = rest.split_at(end);
        sentences.push(sentence.split(',').map(words_of).collect());
    }
    sentences
}

fn words_of(text: &str) -> Vec<&str> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| !word.is_empty()).collect()
}

/// Whether a sentence is about sessions of some program, or about how those of
/// Claude Code work.
fn speaks_of_a_program(words: &[&str]) -> bool {
    words.iter().any(|word| is_in(word, PROGRAM))
}

const ENOUGH: i32 = 3;

/// How much says that a sentence is about which sessions of Claude Code there are.
fn evidence(words: &[&str]) -> i32 {
    let has = |list: &str| words.iter().any(|word| is_in(word, list));
    let nouns = || (0..words.len()).filter(|&at| is_in(words[at], SESSION));
    // One of them close to where sessions are named: so many words before, and after.
    let near = |list: &str, before: usize, after: usize| {
        nouns().any(|at| {
            let close = &words[at.saturating_sub(before)..words.len().min(at + after + 1)];
            close.iter().any(|word| is_in(word, list))
        })
    };
    if nouns().next().is_none() {
        return 0;
    }
    let asks_which = near(WHICH, 4, 0) || near(WHICH_AFTER, 0, 3);
    let is_many = nouns().any(|at| {
        // In Turkish the ending is often written apart, and there is none after a
        // number: "session lari", "son 5 session".
        let next = words.get(at + 1).copied().unwrap_or_default();
        let last = at.checked_sub(1).map_or("", |last| words[last]);
        is_in(words[at], SESSIONS)
            || next.starts_with("lar")
            || next.starts_with("ler")
            || is_number(last)
            || words[at] == "chat" && is_in(last, "le mie ultime altre")
            || is_in(next, "list listesi liste")
    });
    if !is_many && !asks_which {
        return 0;
    }
    // "The last 5 hours" and "yesterday", but not "24 hours before the start".
    let is_recent = has(DAY) || has(SPAN) && (has(LAST) || has(THIS));
    let is_mine = near(MY, 4, 0) || near("larim* lerim*", 0, 1) || has(MINE);
    let is_me =
        |word: &&str| is_in(word, ME) || ENDINGS_OF_MINE.iter().any(|end| word.ends_with(end));
    let is_again = has(AGAIN) || has("tekrar* yeniden yine geri") && has(OPEN);
    // Nothing else in it: "session list", "son oturumlar". A statement has a verb.
    let is_only_that = words.iter().all(|word| {
        let lists = [
            SESSION, WHICH, DAY, SPAN, LAST, THIS, MY, MINE, ME, STATE, SHOW, OPEN, AGAIN, FILLER,
        ];
        word.parse::<u32>().is_ok() || is_number(word) || lists.iter().any(|list| is_in(word, list))
    });
    let says_something = has(IS) && !asks_which;
    let of = |weight: i32, holds: bool| if holds { weight } else { 0 };
    of(3, is_only_that && !says_something)
        + of(2, has(CLAUDE))
        + of(2, asks_which)
        + of(2, is_mine)
        + of(2, is_again)
        + of(3, has(TELL) && near(OTHER, 3, 0))
        + of(1, words.iter().any(is_me))
        + of(1, is_recent)
        + of(1, has(STATE) || has(LAST))
        + of(1, has(SHOW))
        // "The chats are not sorted" is about a program, "which are not finished" is not.
        - of(3, !asks_which && words.iter().any(|word| is_in(word, WRONG) || is_wish(word)))
}

/// Endings of Turkish words for what the user did: "actigim", "calisiyordum".
const ENDINGS_OF_MINE: [&str; 7] = [
    "digim", "tigim", "dugum", "tugum", "yordum", "mistim", "mustum",
];

/// Whether a Turkish word says what does not happen, or what should: "gorunmuyor", "silinsin".
fn is_wish(word: &str) -> bool {
    let endings = [
        "miyor", "muyor", "nsin", "nsun", "lsin", "lsun", "miyorlar", "muyorlar",
    ];
    endings.iter().any(|ending| word.ends_with(ending))
}

/// Whether a sentence says what the sessions were about, or asks for something in them.
fn names_a_topic(words: &[&str]) -> bool {
    let is_about = |pair: &[&str]| {
        is_in(pair[0], "about uber sobre sur") && !is_in(pair[1], "it this that them")
    };
    words.windows(2).any(is_about) || words.iter().any(|word| is_in(word, TOPIC))
}

/// Whether a word is a number above one.
fn is_number(word: &str) -> bool {
    word.parse::<u32>().map_or_else(
        |_| is_in(word, "two three four five iki uc dort bes on birkac"),
        |number| number > 1,
    )
}

/// Whether a list has a word, or its beginning followed by a star.
fn is_in(word: &str, list: &str) -> bool {
    list.split_whitespace().any(|entry| {
        entry
            .strip_suffix('*')
            .map_or(word == entry, |beginning| word.starts_with(beginning))
    })
}

// Words in English, Turkish, German, French, Spanish, Portuguese and Italian,
// without accents. A star stands for any ending.

const SESSION: &str = "session* chat* conversa* oturum* sohbet* konusma* sitzung* unterhaltung* \
    discussions sesion* sessao sessoes";
const SESSIONS: &str = "sessions chats conversations \
    sessionlar* sesionlar* oturumlar* sohbetler* chatler* chatlar* konusmalar* \
    sitzungen unterhaltungen discussions sesiones conversaciones sessoes conversas \
    sessioni conversazioni";
/// Those of Claude Code, and nobody else's.
const CLAUDE: &str = "claude opus sonnet haiku fable";

const WHICH: &str = "which what whats any every each many there \
    hangi* kac baska neler* neydi var kaldi* \
    welche* viele gibt quelle* quels combien reste cual* que cuanta* alguna* hay \
    quais qual quanta* alguma* tem quali quale quante qualche";
/// The words for it that can come after, as in "oturumlar neler".
const WHICH_AFTER: &str = "hangi* kac neler* neydi var kaldi*";
const MY: &str = "my mine meine* mes mis minhas mie miei";
const MINE: &str = "sessionlarim* oturumlarim* sohbetlerim* chatlerim* chatlarim* konusmalarim*";
const ME: &str = "i me ive ich mir moi j tengo estuve estaba eu ho fammi stavo \
    bana beni ben dokundum actim calistim acmisim";

const DAY: &str = "today yesterday tonight morning afternoon evening \
    monday tuesday wednesday thursday friday saturday sunday \
    bugun* dun dunku dunden sabah* aksam* \
    pazartesi* sali* carsamba* persembe* cuma* pazar \
    heute gestern montag dienstag mittwoch donnerstag freitag samstag sonntag \
    aujourd hier matin lundi mardi mercredi jeudi vendredi samedi dimanche \
    hoy ayer lunes martes miercoles jueves viernes sabado domingo hoje ontem \
    oggi ieri stamattina lunedi martedi mercoledi giovedi venerdi sabato domenica";
const SPAN: &str = "\
    minutes hour* day days night week* month* dakika* saat* gun gunluk gunun gunde hafta* ay \
    ayin gece* stunde* tag* woche* heure* jour* semaine* hora* dia* semana* noche* noite* \
    ore ora giorn* settiman* sera notte";
const LAST: &str = "last latest past recent* previous earlier newest \
    son sonu gecen onceki eski yeni letzte* dernier* recient* recente* ultim* pasad* passad* \
    scors*";
const THIS: &str = "\
    this over ago since once onde icinde bu diese* ce cette depuis esta este hace quest*";
const STATE: &str = "\
    running going open opened active idle unfinished finished interrupted waiting left cut \
    started used now rn currently still lately aktif* acik* calisan calisiyor* bekleyen \
    yarim* yarida biten* bitmemis* bos bosta kapan* kalan* hala an noch gerade aktiv* offen* \
    laufen* wart* encore cours active* ouverte* todavia activa* abierta* corriendo esperando \
    medias ainda ativa* aberta* rodando ancora attiv* apert* corso";
const SHOW: &str = "list show see open close archive rename overview id ids find pull give check \
    continue \
    listele goster gosterir kapat arsivle sirala dok dokum* cikar* ver bak kontrol \
    zeig* liste offne* schliess* montre* ouvre* ferme* lister \
    muestra* ensena* lista abre cierra* mostra* fecha* elenca* apri chiudi* vedere";
const OPEN: &str = "ac acar acarsin acin acalim acsana baslat* calistir* devam getir*";
const AGAIN: &str = "reopen resume restart relaunch bring \
    relance* rouvre* reprend* vuelve* volver* reabre* reanuda* retoma* riapri* riprendi*";
/// To tell other sessions something, one has to know which there are.
const TELL: &str = "tell ask know notify inform soyle* ilet* bildir* bilgi* haber mesaj";
const OTHER: &str = "other others diger* obur* andere* autres otras outras altre";

/// What says nothing, but can be with a wish for the list.
const FILLER: &str = "\
    the a an all of in on from for to so and also please pls hey hi ok okay need get want \
    few some most more first again can could you just them that ones project repo folder \
    here claude code bir bi su o en ne da de mi mu misin lutfen bakalim hepsi* tum* butun* \
    olan icin ile proje* burada listesi lar* ler* tekrar* yeniden yine geri die der den alle \
    bitte von aus auf wieder es andere* les la le des toutes tous stp svp il autres las los \
    todas del por favor otras as os das dos outras gli di per nelle delle altre";
const IS: &str = "is are isn aren was were sind ist sont est estan sao estao sono";

/// What a program is made of, and what is done to it. Also what is asked about
/// how something works.
const PROGRAM: &str = "why warum pourquoi neden niye perche stored speicher* gespeichert guarda \
    salva* sakla* tutul* differen* fark* transcript* maxim* maks* page* endpoint* api* route* \
    table* redis cookie* login* logout sign auth* \
    jwt token* user* admin* panel* sidebar* button* component* widget* database* db sql* query* \
    postgres* middleware test* bug bugs bugfix* fix* add* implement* create* write* build* \
    refactor* css ui ux expir* timeout* ttl analytics posthog ga4 dashboard* tmux ssh websocket* \
    socket* schema* migration* column* server* app apps backend frontend model* class* function* \
    field* screen* layout* chart* metric* event* store* memory device* password* account* \
    customer* client* should load* drop* pool* setting* feature* sync* tab top pin mobile \
    translate convert* docs calendar import export \
    sayfa* ekran* kullanici* giris* cikis* tablo* sunucu* uygulama* ekle* duzelt* buton* sorgu* \
    cerez* cihaz* sure* kolon* sifre* mobil* ayar* sistem* ozellik* senkron* musteri* takim* \
    seite* nutzer* benutzer* datenbank* tabelle* schaltflache* knopf fuge* gerat* kunde* \
    utilisateur* bouton* ajoute* barre appareil* connexion* deconnect* base \
    pagina* usuario* tabla* boton* anad* barra* contrasena* dispositivo* agrega* \
    banco tabela* botao* adiciona* cria* senha* aplicativo* \
    utent* tabella* pulsant* aggiung* applicazione*";
/// What something of a program does not do, or should.
const WRONG: &str = "not isn aren don doesn didn won never nothing when must vanish* disappear* \
    missing wrong slow empty broken lost duplicate* \
    degil yok olsun nicht kein* wenn bleiben soll* muss* pas quand doi* \
    porque cuando debe* nao quando deve* non";

/// What names a topic, or asks for something else that is in sessions.
const TOPIC: &str = "regarding discuss talked mention* decid* agreed said told explained \
    we our file* commit* compact* \
    ilgili hakkinda* konustu* anlat* bahset* dosya* degis* nerede nasil \
    besprochen entschieden parle hablamos falamos riguard* parlato";

/// Whether a message has a word for a session or conversation in it.
pub(crate) fn speaks_of_sessions(message: &str) -> bool {
    words_of(&fold(message))
        .iter()
        .any(|word| is_in(word, SESSION))
}

/// Whether a message means the project it is sent in.
pub(crate) fn is_about_this_project(message: &str) -> bool {
    const HERE: &str = r"(?x-u)
          \b(?:this|current)\ (?:project|repo|repository|folder|directory|codebase)\b | \bhere\b
        | \bbu\ (?:proje|repo|klasor|dizin)\w* | \bburada\w*
        | \b(?:diese[mnrs]?|aktuelle[mnrs]?)\ (?:projekt|repo|ordner|verzeichnis)\w*
        | \b(?:ce|cette|[dn]?es[ts][ea]|quest[oa])\ (?:projet|depot|dossier|proyecto|projeto|repo\w*|carpeta|pasta|progetto|cartella)\b
    ";
    Regex::new(HERE).is_ok_and(|here| here.is_match(&fold(message)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_when_a_message_points_back() {
        for message in [
            "What did we decide about redirects?",
            "do you remember the coupon bug",
            "we talked about this last week",
            "look at the previous session",
            "Geçen www için ne karar vermiştik?",
            "sana bahsetmiştim ya",
            "hatırlıyor musun",
            "başka bir oturumda konuşmuştuk",
            "sana bir rapor hazırlatmıştım ya",
            "hani giriş ekranını düzeltiyorduk",
            "Was hatten wir gestern beschlossen?",
            "Was haben wir zum Warenkorb entschieden?",
            "tu te souviens de la dernière fois ?",
            "qu'est-ce qu'on a décidé hier soir ?",
            "¿Qué decidimos la última vez?",
        ] {
            assert_eq!(Pointer::of(message), Some(Pointer::Clear), "{message}");
        }
    }

    #[test]
    fn some_words_only_may_point_back() {
        for message in [
            "Did we commit?",
            "which files have we changed",
            "it worked yesterday",
            "it was fixed in another session",
            "show the last sessions on the admin page",
            "eski oturumlar uygulamadan silinsin",
            "en son hangi dosyalarda değişiklik yaptık",
            "add a reminder: hatırlatma e-postası ekle",
            "hani itibar işi vardı ya",
            "o raporda hangi bölüm neydi",
            "neden birleşmemişti",
            "terminalde girmiştim zaten",
            "bunu daha önce yaptın mı",
            "gestern ging es noch",
            "¿funcionaba ayer?",
        ] {
            assert_eq!(Pointer::of(message), Some(Pointer::Vague), "{message}");
        }
    }

    #[test]
    fn notices_when_the_sessions_themselves_are_asked_for() {
        for message in [
            "list sessions",
            "What sessions do I have?",
            // These are in the README and the design notes.
            "Which sessions did I have open?",
            "reopen the chats that were active in the last 5 hours",
            "hangi oturumlar yarıda kaldı",
            "reopen the chats from this morning",
            "archive my chats older than a week",
            "Claude sessions",
            "can you pull up my latest sessions pls",
            "any sessions still going rn",
            "which session did i touch last",
            "I hit the usage limit earlier, which conversations got cut off?",
            "Resume all the sessions I had open this morning. Use version 5.5 for it.",
            "close every session that's been idle since yesterday",
            "tell the other sessions about it",
            "Bu projede en son hangi session'lar açıktı?",
            "en geç 9 saat önce aktif olan session ları tekrar aç",
            "yine başlat oturumları 5.5 ile. bir de test aşamalarını atla",
            "hangi işlemler yarıda kalmışsa o sessionları tekrar aç",
            "şu an çalışan başka session var mı",
            "son 5 sohbetimi göster",
            "session listesi",
            "son 10 sessionu ver",
            "I lost track, show the sessions from today",
            "fix the typo in the footer\n- list my sessions",
            "which sessions are not finished yet",
            "Welche Sitzungen waren gestern offen?",
            "zeig mir meine letzten chats",
            "Quelles sessions sont encore en cours ?",
            "¿Qué sesiones tengo abiertas?",
            "quais sessões eu tive hoje?",
            "fammi vedere le chat di oggi",
        ] {
            assert_eq!(Pointer::of(message), Some(Pointer::Sessions), "{message}");
        }
    }

    #[test]
    fn sessions_of_a_program_are_something_else() {
        for message in [
            "add a page where users see their active sessions",
            "list sessions endpoint returns 500",
            "show the last 5 chats in the sidebar",
            "why does the dashboard count two sessions for one visit",
            "we need to show which sessions are online in the admin panel",
            "db sessions are still open after the request",
            "kullanıcıların aktif oturumlarını gördüğü bir sayfa ekle",
            "redis teki user session lar neden hemen siliniyor",
            "aktif sessionları senkronize etmenin yolu yok mu",
            "Zeige die letzten Sitzungen in der Seitenleiste der Anwendung an, Nutzer brauchen das",
            "ajoute un bouton pour déconnecter toutes les sessions actives",
            "añade un endpoint que liste las sesiones activas de un usuario",
            "a página de sessões ativas não mostra o dispositivo",
            // Nothing in these belongs to a program for certain.
            "the chats are not sorted by last message",
            "list the user's sessions on this page",
            "unread chats should come first",
            "active sessions are not cleaned up",
            "expired sessions stay active",
            "show archived chats too",
            "my chats vanish when I refresh",
            "training sessions of this week are not in the calendar",
            "show the training sessions of the week",
            "kill idle sessions after 15 minutes",
            "fix: list sessions returns nothing",
            "the chats tab is empty now",
            "game sessions keep running after the match ends",
            "eski sohbetler yüklenmiyor",
            "son sohbetler en üstte olsun",
            "açık oturumlar 30 gün sonra kapansın",
            "son 5 sohbet görünsün",
            "die Chats sind nicht nach der letzten Nachricht sortiert",
            "las conversaciones no se ordenan por la última",
            // These are about sessions of Claude Code, but not about which there are.
            "what's the difference between resuming and continuing sessions",
            "eski session lar kaç gün saklanıyor",
            "tell my other session that I already merged the branch",
            "this session is getting long, will compaction lose my instructions?",
        ] {
            assert_ne!(Pointer::of(message), Some(Pointer::Sessions), "{message}");
        }
    }

    #[derive(serde::Deserialize)]
    struct Messages {
        want_the_list: Vec<String>,
        do_not: Vec<String>,
        ask_about_the_past: Vec<String>,
        ask_nothing_about_it: Vec<String>,
    }

    /// The messages were written by Claude, which did not know how this works.
    /// `docs/benchmarks.md` tells how that went before the words were chosen by them.
    fn messages() -> Messages {
        sonic_rs::from_str(include_str!("../tests/messages.json")).expect("the file is valid")
    }

    #[test]
    fn hardly_a_question_about_the_past_is_missed() {
        let messages = messages();
        let is_noticed = |message: &&String| Pointer::of(message).is_some();
        let past = messages.ask_about_the_past.iter();
        let missed: Vec<_> = past.filter(|message| !is_noticed(message)).collect();
        let others = messages.ask_nothing_about_it.iter();
        let mistaken: Vec<_> = others.filter(is_noticed).collect();
        assert!(
            missed.len() <= 15,
            "{} are missed: {missed:#?}",
            missed.len()
        );
        assert!(
            mistaken.len() <= 3,
            "{} are noticed by mistake: {mistaken:#?}",
            mistaken.len()
        );
    }

    #[test]
    fn hardly_a_message_is_misunderstood() {
        let messages = messages();
        let gets_it = |message: &&String| {
            let pointer = Pointer::of(message);
            matches!(pointer, Some(Pointer::Sessions | Pointer::SessionsAbout))
        };
        let missed: Vec<_> = messages
            .want_the_list
            .iter()
            .filter(|message| !gets_it(message))
            .collect();
        let mistaken: Vec<_> = messages.do_not.iter().filter(gets_it).collect();
        assert!(
            missed.len() <= 22,
            "{} are missed: {missed:#?}",
            missed.len()
        );
        assert!(
            mistaken.len() <= 1,
            "{} get it by mistake: {mistaken:#?}",
            mistaken.len()
        );
    }

    #[test]
    fn a_topic_is_looked_up_before_sessions_are_listed() {
        for message in [
            "which of my sessions was about the www redirect?",
            "bugün kupon hakkında hangi sessionlar vardı",
            "welche meiner letzten Sitzungen waren über den Warenkorb?",
        ] {
            assert_eq!(
                Pointer::of(message),
                Some(Pointer::SessionsAbout),
                "{message}"
            );
        }
        // Here the sessions are only named as the place where something was said.
        for message in [
            "what was said in the last sessions about the www redirect?",
            "Previous conversations: what was the outcome for the www redirect?",
            "In earlier chats I explained my naming rules, apply them here",
            "past sessions about the www redirect",
            "previous sessions www redirect decision",
        ] {
            assert_eq!(Pointer::of(message), Some(Pointer::Vague), "{message}");
        }
    }

    #[test]
    fn a_session_can_be_meant_by_what_it_was_about() {
        for message in [
            "which session has the payment work",
            "there was a session about the payment webhook",
            "kupon ile ilgili bir session vardı ona noldu",
            "ödeme hangi oturumdaydı",
        ] {
            assert_eq!(Pointer::of(message), Some(Pointer::Vague), "{message}");
        }
    }

    #[test]
    fn knows_when_only_this_project_is_meant() {
        assert!(is_about_this_project("Bu projede hangi sessionlar açıktı?"));
        assert!(is_about_this_project("which sessions are open here"));
        assert!(is_about_this_project(
            "Welche Sitzungen gibt es in diesem Projekt?"
        ));
        assert!(is_about_this_project("quais sessões deste projeto"));
        assert!(!is_about_this_project("which sessions are open"));
        assert!(!is_about_this_project(
            "there are sessions of another project"
        ));
    }

    #[test]
    fn going_on_is_something_else_than_pointing_back() {
        for message in [
            "Let's continue where we left off",
            "The app was quit while you were working. Please continue from where you left off.",
            "kaldığımız yerden devam edelim",
        ] {
            assert_eq!(Pointer::of(message), Some(Pointer::GoingOn), "{message}");
        }
    }

    #[test]
    fn leaves_other_messages_alone() {
        for message in [
            "Add a coupon field to the cart",
            "remember to run the tests",
            "why is the last test failing?",
            "Python'da bir listeyi nasıl ters çeviririm?",
            "bunu düzelt ve commit'le",
            "sıradaki adıma geç",
            "rename the previous button to back",
            "Mach das Feld im Warenkorb hier bitte breiter",
            "Haben wir einen Test dafür?",
            "nous avons besoin d'un bouton",
            "let's do that another time",
        ] {
            assert_eq!(Pointer::of(message), None, "{message}");
        }
    }
}
