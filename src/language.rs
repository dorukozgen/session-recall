//! What is known about languages, to take a question apart.
//!
//! None of this is needed for a language to work: in most of them the beginning
//! of a long word is enough to notice other forms of it, and words that are in
//! every message count for little. With it, the words that questions about the
//! past are made of do not count as a topic, and another ending does not make
//! another word.
//!
//! All words are without accents, like the text they are compared with.

use std::collections::HashSet;
use std::sync::LazyLock;

use crate::past::{self, Tense};
use crate::query::fold;

type Words = HashSet<&'static str>;

pub(crate) struct Language {
    /// Words that do not say what a question is about.
    common: Words,
    /// Endings that make another form of the same word.
    endings: Words,
    /// Endings that only say when something was done.
    past: &'static str,
    /// Letters that hardly another one of these languages has.
    letters: &'static [char],
    /// Whether short words are joined to the next one: "l'utente", "est-ce".
    pub joins: bool,
    /// How it asks, and how it speaks of the past.
    pub tense: &'static Tense,
}

/// How much one word says about the language, and how much letters and endings
/// do that hardly another one has. A short word says little: "mit", "os" and
/// "man" are words here and names there.
const SHORT_WORD: usize = 1;
const LONG_WORD: usize = 2;
const TYPICAL: usize = 4;

impl Language {
    /// Finds the language of a text, or returns `None` when too little speaks for any.
    pub(crate) fn of(text: &str) -> Option<&'static Self> {
        let words = words_of(text);
        let evidence = LANGUAGES
            .iter()
            .map(|one| (one.evidence(text, &words), one));
        // The last of several with as much is English.
        let ((evidence, is_clear), best) = evidence.max_by_key(|&(evidence, _)| evidence)?;
        let is_enough = evidence > LONG_WORD || is_clear;
        is_enough.then_some(best)
    }

    /// The languages for which most speaks: one, or several with as much.
    pub(crate) fn likely(text: &str) -> Vec<&'static Self> {
        let words = words_of(text);
        let evidence = LANGUAGES.iter().map(|one| one.evidence(text, &words).0);
        let evidence: Vec<usize> = evidence.collect();
        let most = evidence.iter().max();
        let likely = LANGUAGES.iter().zip(&evidence);
        let likely = likely.filter(|(_, evidence)| Some(*evidence) == most);
        likely.map(|(one, _)| one).collect()
    }

    /// The one that is taken when nothing tells which it is.
    pub(crate) fn english() -> &'static Self {
        &LANGUAGES[ENGLISH]
    }

    /// How much speaks for the language, and whether any of it is clear.
    ///
    /// Terms are often English, whatever the language around them. So of two
    /// with as much it is the other one, if there is something that is not
    /// English at all.
    fn evidence(&self, text: &str, words: &[String]) -> (usize, bool) {
        let has_letters = text.contains(self.letters);
        let mut evidence = if has_letters { TYPICAL } else { 0 };
        let mut is_clear = has_letters;
        for word in words {
            if self.without_past(word) != word {
                evidence += TYPICAL;
                is_clear = true;
            } else if self.common.contains(word.as_str()) {
                let is_long = word.len() > 3;
                evidence += if is_long { LONG_WORD } else { SHORT_WORD };
                is_clear |= is_long && !LANGUAGES[ENGLISH].common.contains(word.as_str());
            }
        }
        (evidence, is_clear)
    }

    pub(crate) fn is_common(&self, word: &str) -> bool {
        self.common.contains(word) || ANYWHERE.contains(&word)
    }

    pub(crate) fn is_ending(&self, ending: &str) -> bool {
        self.endings.contains(ending)
    }

    /// Takes off what only says that something had been done, or was being done:
    /// "kaydet" for "kaydetmistik".
    pub(crate) fn without_past<'w>(&self, word: &'w str) -> &'w str {
        let mut endings = self.past.split_whitespace();
        let without = endings.find_map(|ending| word.strip_suffix(ending));
        without.unwrap_or(word)
    }

    /// Takes the longest ending off a word.
    ///
    /// Also returns the letter before it when that is not the same in all forms,
    /// and takes it off as well: "kitabi" is a form of "kitap".
    pub(crate) fn root<'w>(&self, word: &'w str) -> (&'w str, Option<char>) {
        let cuts = word.char_indices().map(|(at, _)| at).skip(3);
        let forms = cuts.map(|at| word.split_at(at));
        for (root, ending) in forms.filter(|(_, ending)| self.is_ending(ending)) {
            // A short ending is too often part of the word itself. "Login" is said
            // in Turkish as well, and is no form of "log".
            let shortest = if ending.len() > 2 { 3 } else { 4 };
            if root.chars().count() < shortest {
                continue;
            }
            let last = root.chars().next_back();
            let changes = root.chars().nth(4).is_some()
                && last.is_some_and(|last| CHANGES.iter().any(|(soft, _)| *soft == last))
                && ending.starts_with(['a', 'e', 'i', 'u']);
            return if changes {
                (&root[..root.len() - 1], last)
            } else {
                (root, None)
            };
        }
        (word, None)
    }
}

/// The words that can tell the language of a text.
fn words_of(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|word| !is_name(word, text)).map(fold);
    // Single letters are in names and paths as well.
    words.filter(|word| word.len() > 1).collect()
}

/// Letters at the end of a word, and what they are when no ending follows.
const CHANGES: [(char, char); 3] = [('b', 'p'), ('d', 't'), ('g', 'k')];

/// Whether a letter can stand where a root has lost another.
pub(crate) fn is_form_of(letter: char, lost: char) -> bool {
    letter == lost || CHANGES.contains(&(lost, letter))
}

/// Whether a word is written in capitals, in a text that is not: "CI", "MIT".
/// Such a word is a name, whatever it means in small letters.
pub(crate) fn is_name(word: &str, text: &str) -> bool {
    let is_in_capitals = |c: char| c.is_uppercase() || c.is_numeric();
    word.chars().nth(1).is_some()
        && word.chars().all(is_in_capitals)
        && word.chars().any(char::is_uppercase)
        && text.chars().any(char::is_lowercase)
}

const ENGLISH: usize = 6;

static LANGUAGES: LazyLock<[Language; 7]> = LazyLock::new(|| {
    let language = |common: &'static str, endings: &'static str| Language {
        common: common.split_whitespace().collect(),
        endings: endings.split_whitespace().collect(),
        past: "",
        letters: &[],
        joins: false,
        tense: &past::ENGLISH,
    };
    [
        Language {
            joins: true,
            tense: &past::ITALIAN,
            ..language(ITALIAN_WORDS, "i e o a")
        },
        Language {
            letters: &['ã', 'õ', 'Ã', 'Õ'],
            tense: &past::PORTUGUESE,
            ..language(PORTUGUESE_WORDS, "s es e o a os as")
        },
        Language {
            joins: true,
            tense: &past::FRENCH,
            ..language(FRENCH_WORDS, "s e es ee ees er ez x")
        },
        Language {
            letters: &['ä', 'ß', 'Ä'],
            tense: &past::GERMAN,
            ..language(GERMAN_WORDS, "e en er ern es em n s")
        },
        Language {
            letters: &['ñ', '¿', '¡', 'Ñ'],
            tense: &past::SPANISH,
            ..language(SPANISH_WORDS, "s es e o a os as")
        },
        Language {
            past: TURKISH_PAST,
            letters: &['ı', 'ğ', 'ş', 'İ', 'Ğ', 'Ş'],
            tense: &past::TURKISH,
            ..language(TURKISH_WORDS, TURKISH_ENDINGS)
        },
        language(ENGLISH_WORDS, "s es e ed ing"),
    ]
});

/// What people call this in every language.
const ANYWHERE: [&str; 3] = ["session", "sessions", "chat"];

const ENGLISH_WORDS: &str = "\
    a about after again ago agree agreed all already also am an and any anything are aren as ask \
    asked asking at back be because been before but by can carry choose chose chosen continue \
    continuing conversation could couldn decide decided decision did didn didnt discuss discussed \
    do does doesn doesnt doing don done dont down each earlier ever for from get go going got had \
    hadn happen happened has hasn have haven he her here him his how if in into is isn isnt it \
    its just keep know last leave left let lets like ll made make may me mean meant mention \
    mentioned more most my no not now of off on once one only or other our out over past pick \
    please previous previously re recall remember remind resume said same say settle settled she \
    should shouldn so some something still stop stopped such talk talked talking tell than that \
    thats the their them then there these they thing things think this those thought time to told \
    too tried try up us use used ve very want was wasn wasnt we week were weren what whats when \
    where which while who whom whos whose why will with won work worked working would wouldn yes \
    yesterday yet you your wrong";

const TURKISH_WORDS: &str = "\
    ac acaba al ama ancak artik asil at az bahset bak bana baska bazi belki ben bence beni benim \
    bil bile bir biraz biri birsey biz bize bizim boyle bu bul buna bunda bunlar bunlari bunu \
    bunun burada calis calistik cok coz cunku da daha dair de defa degil den devam diger diye dun \
    dur dusun ed edebilir edebiliriz edelim eder en et evet falan filan gecen gecenlerde gel geri \
    gibi gid gor gore gozuk gun hadi hafta hakkinda hala hangi hangileri hangileriydi hangisi \
    hangisiydi hani hatirl hatirla hatirladin hatirlar hatirlat hatirliyor hem hep hepsi her hic \
    icin icinde ile ilgili ise isi isin isinde isine isini isiyle isler isleri ist iste kac kaca \
    kaci kacinci kacincisi kacinciydi kacinda kacini kacmis kacta kactan kactaydi kacti kadar kal \
    kaldigim kaldigimiz kaldik kalmis kalmistik karar kararlastir kendi ki kim kimden kimdi kime \
    kimi kimin kimle kimmis kon konus konusma konustuk koy kur lazim mesele meselesi mevzu \
    mevzusu mi midir misin misiniz miydi miydik miydim miydin miydiniz miyim miyiz mu mudur musun \
    musunuz muydu muyduk muydum muydun muydunuz muyum muyuz naptik naptin nasil nasildi nasilmis \
    ne neden nedendi nedir neler nelerden nelerdi nelere neleri nelerin nelermis nerde nerede \
    nereden neredeydi nereler nerelere neresi neresiydi nereye nereyi nesi nesini neyden neydi \
    neye neyi neyin neyle neymis nicin niye niyeydi noldu o oku ol olan olarak olay olayi olayina \
    olayini oldu olsun olur on ona once onceki onlar onu onun orada oturum oturumda oturumu \
    oturumun oyle peki sadece sana sec secmis secti sectik sefer sen senin sey seyi seyler simdi \
    sira sirada sohbet son sonra sor soyl soyle su sunu tamam tane tanesi tekrar tum tut ugras \
    ugrastik ustunde uzerinde var vardi varmis ve ver veya ya yani yap yapalim yaptigimiz yaptik \
    yaz yer yerde yerden yeri yine yok yoktu zaman zaten ters";

/// In Turkish a word seldom comes without an ending, and often with several.
const TURKISH_ENDINGS: &str = "\
    lar ler lari leri larin lerin larini lerini larinin lerinin lara lere larina lerine larda \
    lerde larinda lerinde lardan lerden larindan lerinden larla lerle lariyla leriyle lardaki \
    lerdeki larindaki lerindeki larimiz lerimiz larimizi lerimizi lariniz leriniz \
    i u yi yu si su ini unu sini sunu in un nin nun inin unun sinin sunun \
    a e ya ye na ne ina ine una une sina sine suna sune \
    da de ta te nda nde inda inde unda unde sinda sinde sunda sunde \
    dan den tan ten ndan nden indan inden undan unden sindan sinden sundan sunden \
    la le yla yle iyla iyle uyla uyle siyla siyle suyla suyle \
    daki deki taki teki indaki indeki undaki undeki sindaki sindeki sundaki sundeki \
    im um imiz umuz imizi umuzu iniz unuz \
    iyor uyor iyordu uyordu iyordum iyordun iyorduk uyorduk miyordu muyordu mak mek acak ecek \
    acagi ecegi digi dugu tigi tugu digini dugunu tigini tugunu diginiz \
    s es ed ing";

const TURKISH_PAST: &str = "\
    mistik mistim mistin misti mistiniz mislardi mislerdi \
    mustuk mustum mustun mustu mustunuz muslardi muslerdi \
    miyorduk miyordum miyordun miyordu miyor muyorduk muyordum muyordun muyordu muyor \
    iyorduk iyordum iyordun iyordu iyor uyorduk uyordum uyordun uyordu uyor \
    acaktik acaktim acaktin acakti ecektik ecektim ecektin ecekti";

const GERMAN_WORDS: &str = "\
    aber alle allem allen alles als also am an andere anderen anderer anderes arbeiten arbeiteten \
    auch auf aus bei beim beschlossen besprochen bin bis bist bitte da dabei damals damit dann \
    daran darauf daruber das dass davon dazu dein deine dem den denn der des dich die dies diese \
    diesem diesen dieser dieses dir doch dort du durch ein eine einem einen einer eines einmal \
    entscheiden entscheidung entschieden er erinnere erinnern erinnerst erwahnt es etwas euch \
    fuer fur gab ganz gearbeitet gegen gehabt gemacht gemeint genau genommen gerade gesagt \
    gesprach gesprochen gestern getan gewahlt gewesen gibt ging habe haben hast hat hatte hatten \
    hattest hier ich ihm ihn ihr im immer in ins ist ja jetzt kann kannst kein keine keinen \
    konnen konnte letzte letzten letztens letzter letztes machen mal man mehr mein meine meinen \
    mich mir mit mochte nach neulich nicht nichts noch nochmal nun nur ob oder ohne schon sehr \
    sein seine sich sie sind sitzung so soll sollen sollte sollten uber ueber um und uns unser \
    unsere unter unterhaltung vereinbart viel viele vielen vom von vor vorher vorige vorigen wann \
    war waren warum was weiter weitermachen weißt welche welchem welchen welcher welches wem wen \
    wenn wer werden weshalb wessen weswegen wie wieder wieso wir wird wo woche wodurch wofur \
    woher wohin wollen wollte wollten womit woran worauf worden woruber wovon wozu wurde wurden \
    zu zuletzt zum zur zuruck zwischen schief";

const FRENCH_WORDS: &str = "\
    a ai alors apres as au aucun aujourd aussi autre autres aux avaient avais avait avant avec \
    avez aviez avions avoir avons bien c ca car ce cela ces cet cette choisi choisir chose choses \
    combien comme comment continuer convenu conversation d dans de decide decider decision deja \
    depuis dernier derniere dernieres derniers des dire discute discuter dit dites donc dont du \
    elle elles en encore ensuite es est et etaient etait ete etions etre eu eux faire faisait \
    faisions fait fois hier hui ici il ils j je jusqu l la laisse laquelle le lequel les \
    lesquelles lesquels leur leurs lors lorsqu lui m ma mais me meme memes mentionne mes moi \
    moins mon n ne ni nos notre nous on ont ou par parce parle parler parlions pas passee pendant \
    peu peut peux plus plusieurs pour pourquoi pouvons precedent precedente pris propos puis \
    puisqu qu quand que quel quelle quelles quelqu quels qui quoi rappeler rappelle rappelles \
    reprendre reste s sa sais se semaine sera ses si soir son sont souvenir souviens sujet sur t \
    ta te tes toi ton toujours tous tout toute toutes travaillait travaille travailler \
    travaillions tres trouve tu un une va vais vas veux voir vois vos votre vous vu y";

const SPANISH_WORDS: &str = "\
    a acerca acordado acordamos acordar acuerda acuerdas acuerdo adonde ahora al algo algun \
    alguna algunos alla alli anterior anteriores antes aqui asi aun aunque ayer bien cada como \
    con continuar conversacion cosa cosas cual cuales cuando cuanta cuantas cuanto cuantos de \
    decia decidido decidimos decidir decision dejamos del desde despues dia dice dicho dije \
    dijimos dijiste donde el ella ellos en entonces entre era eramos es esa ese eso esos esta \
    estaba estabamos estamos estan estar estas este esto estos estuvimos fue fueron ha habia \
    habiamos hablado hablamos hablar hace hacemos hacer haces hacia han has hasta hay he hecho \
    hemos hicimos hiciste hizo hoy la las le les lo los luego mas me mencionado mencione mi mis \
    mismo mismos mucho muy nada ni no nos nosotros nuestra nuestro o os otra otras otro otros \
    para pasada pasado pero poco podemos podria por porque pregunte puede puedes pues que \
    quedamos quedo quien quienes quiero recordar recuerda recuerdas recuerdo respecto se sea \
    semana ser sesion sesiones si sido siempre sin sobre solo son su sus tal tambien tan te \
    tenemos tener tenia teniamos ti tiene tienes todos trabajabamos trabajamos trabajando tu tus \
    ultima ultimas ultimo ultimos un una uno usted va vamos ver vez vimos y ya yo";

const PORTUGUESE_WORDS: &str = "\
    a acerca acordamos acordo agora ai ainda algo algum alguma alguns ali anterior anteriores \
    antes ao aos apos aquela aquele aqui aquilo as assim ate bem cada cerca coisa coisas com \
    combinado combinamos como conosco continuar conversa conversamos conversar da das de decidido \
    decidimos decidir decisao dela dele depois desde dessa desse desta deste dia disse dissemos \
    disseste dizer do dos e ela elas ele eles em entao entre era eram eramos essa essas esse \
    esses esta estamos estao estar estava estavamos este estes estou eu falado falamos falar faz \
    fazer feito fez fica ficamos ficou fiz fizemos foi fomos foram ha havia hoje isso isto ja la \
    lembra lembrar lembras lhe mais mas me mencionei mesma mesmo meu meus mim minha minhas muito \
    na nada nao nas nem nenhum no nos nossa nosso num numa o onde ontem os ou outra outras outro \
    outros para passada passado pela pelo perguntei pode podemos poderia por porque pouco pra \
    quais qual quando quanta quantas quanto quantos que quem quero respeito sabe se seja sem \
    semana sempre ser sessao sessoes seu seus sim so sobre sua suas tal tambem tao te tem temos \
    tenho ter teu tinha tinhamos todos trabalhamos trabalhando trabalhavamos tu tudo ultima \
    ultimas ultimo ultimos um uma vai vamos ver vez vimos voce voces errado";

const ITALIAN_WORDS: &str = "\
    a abbiamo ad adesso ai al alcune alcuni all alla alle allo allora altra altre altri altro \
    anche ancora avere aveva avevamo avevano avevi avevo bene c che chi ci cio circa com come con \
    concordato continuare conversazione cos cosa cose cosi cui d da dai dal dall dalla dalle \
    decidere decisione deciso degli dei del dell della delle dello detto di dice dicevamo dire \
    discusso dobbiamo dopo dov dove e ed era erano eravamo essere fa facciamo fare fatto fino fra \
    gia gli ha hai hanno ho i ieri il in insieme invece io l la lasciato lavorando lavorato \
    lavoravamo lavoriamo le lei li lo loro lui ma mai me menzionato mi mia mie miei mio molto ne \
    negli nei nel nell nella nelle nello niente no noi non nostra nostro o oggi ogni oppure ora \
    parlare parlato parlavamo passata passato per perche piu po poco poi possiamo potremmo \
    precedente precedenti prima proposito puo puoi qual qualche qualcosa quale quali quand quando \
    quanta quante quanti quanto quel quell quella quelle quelli quello quest questa queste questi \
    questo qui quindi ricorda ricordare ricordi riguardo rimasti riprendere sai sara scelto \
    scorsa scorse scorso se sei sempre senza sessione sessioni settimana si sia siamo solo sono \
    sopra sta stata stavamo stavo stesso su sua sue sugli sui sul sull sulla sulle suo te ti tra \
    tu tua tuo tutti tutto ultima ultime ultimi ultimo un una uno va vi via voi volta volte \
    vorrei storto";

#[cfg(test)]
mod tests {
    use super::*;

    const ITALIAN: usize = 0;
    const PORTUGUESE: usize = 1;
    const FRENCH: usize = 2;
    const GERMAN: usize = 3;
    const SPANISH: usize = 4;
    const TURKISH: usize = 5;

    fn of(text: &str) -> Option<usize> {
        let language = Language::of(text)?;
        LANGUAGES
            .iter()
            .position(|other| std::ptr::eq(other, language))
    }

    #[test]
    fn a_question_shows_its_language() {
        for (language, text) in [
            (ENGLISH, "What did we decide about the login page?"),
            (ENGLISH, "was the man page in the bin folder"),
            (ENGLISH, "where is the es module"),
            (ENGLISH, "run it once"),
            (TURKISH, "kupon listesi nerede"),
            (TURKISH, "yönlendirme kuralı"),
            // English words in it, and nothing but an ending that is Turkish
            (TURKISH, "stop butonunu neden kaldırmıştık"),
            (TURKISH, "last deploy neden patlamisti"),
            (TURKISH, "back tusu calismiyordu"),
            (TURKISH, "iş akışını neden değiştirmiştik"),
            (TURKISH, "önce login sayfası"),
            (GERMAN, "Was haben wir zum Warenkorb beschlossen?"),
            (GERMAN, "woran lag es damals"),
            (FRENCH, "où est le panier"),
            (FRENCH, "qu'est-ce qu'on a décidé pour l'équipe ?"),
            (SPANISH, "¿y esto?"),
            (SPANISH, "cuando hablamos del carrito"),
            (PORTUGUESE, "O que você disse sobre o carrinho?"),
            (PORTUGUESE, "onde ficou isso"),
            (ITALIAN, "Cosa abbiamo deciso per il carrello?"),
            (ITALIAN, "ti ricordi il carrello"),
        ] {
            assert_eq!(of(text), Some(language), "{text}");
        }
    }

    #[test]
    fn a_single_short_word_or_a_name_shows_none() {
        for text in [
            "",
            "walnut",
            "ci failure in build",
            "ci pipeline",
            "ai title",
            "io error",
            "os version",
            "bin folder",
            "mit license",
            "man page",
            "car rental",
            "ad banner",
            "es modules",
            "CI",
            "TODO",
            "logo",
            "open sans",
            "todo app",
            "git hooks",
            "session token",
        ] {
            assert_eq!(of(text), None, "{text}");
        }
    }

    #[test]
    fn names_are_written_in_capitals() {
        assert!(is_name("CI", "why does CI fail") && is_name("E0382", "the E0382 error"));
        assert!(!is_name("CI", "CI") && !is_name("WHY", "WHY DOES IT FAIL"));
        assert!(!is_name("A", "A cart") && !is_name("Cart", "the Cart") && !is_name("42", "at 42"));
    }

    #[test]
    fn endings_are_those_of_the_language() {
        let root = |language: usize, word| LANGUAGES[language].root(word);
        // In Turkish "-in" and "-le" are endings, and in English part of the word.
        assert_eq!(root(ENGLISH, "table"), ("tabl", None));
        assert_eq!(root(ENGLISH, "redirects"), ("redirect", None));
        assert_eq!(root(ENGLISH, "images"), ("imag", None));
        assert_eq!(root(ENGLISH, "files"), ("file", None));
        assert_eq!(root(ENGLISH, "debugging"), ("debug", Some('g')));
        for (word, expected) in [
            ("oturumlarini", ("oturum", None)),
            ("ekranindaki", ("ekran", None)),
            ("dosyasini", ("dosya", None)),
            ("bagimliligini", ("bagimlili", Some('g'))),
            ("masada", ("masa", None)),
            ("fislerin", ("fis", None)),
            ("login", ("login", None)),
            ("table", ("tabl", None)),
            ("veri", ("veri", None)),
            ("", ("", None)),
        ] {
            assert_eq!(root(TURKISH, word), expected, "{word}");
        }
        assert_eq!(root(GERMAN, "warenkorbs").0, "warenkorb");
        assert_eq!(root(FRENCH, "connexions").0, "connexion");
        assert_eq!(root(FRENCH, "client").0, "client");
        assert_eq!(root(SPANISH, "clientes").0, "client");
        assert_eq!(root(ITALIAN, "carrelli").0, "carrell");
    }

    #[test]
    fn lists_are_written_like_the_text_they_are_compared_with() {
        for language in LANGUAGES.iter() {
            for word in language.common.iter().chain(&language.endings) {
                assert_eq!(fold(word), *word);
            }
        }
    }
}
