//! What is known about languages, to take a question apart.
//!
//! Nothing of this is needed for a language to work: in any of them the
//! beginning of a long word is enough to notice other forms of it, and words
//! that are in every message count for little. With it, the words that
//! questions about the past are made of do not count as a topic, and another
//! ending does not make another word.
//!
//! All words are without accents, like the text they are compared with.

use std::collections::HashSet;
use std::sync::LazyLock;

type Words = HashSet<&'static str>;

pub(crate) struct Language {
    /// Words that do not say what a question is about.
    common: Words,
    /// Endings that make another form of the same word.
    endings: Words,
    /// Endings that only say that something had been done.
    past: &'static str,
}

impl Language {
    /// Finds the language of a question by its common words.
    pub(crate) fn of(question: &str, folded: &str) -> &'static Self {
        // Single letters are in names and paths as well.
        let words = || {
            let words = folded.split(|c: char| !c.is_alphanumeric());
            words.filter(|word| word.len() > 1)
        };
        let known = |language: &&Self| words().filter(|word| language.is_common(word)).count();
        // Of several that know the same number of words the first one counts.
        let best = LANGUAGES.iter().rev().max_by_key(known);
        match best {
            Some(best) if known(&best) > 0 => best,
            // Words alone, as for a search. Letters can tell as well.
            _ if question.contains(['ı', 'ğ', 'ş', 'İ', 'Ğ', 'Ş']) => &LANGUAGES[TURKISH],
            _ => &LANGUAGES[ENGLISH],
        }
    }

    pub(crate) fn is_common(&self, word: &str) -> bool {
        self.common.contains(word)
    }

    pub(crate) fn is_ending(&self, ending: &str) -> bool {
        self.endings.contains(ending)
    }

    /// Takes off what only says that something had been done: "kaydet" for "kaydetmistik".
    pub(crate) fn without_past<'w>(&self, word: &'w str) -> &'w str {
        let mut endings = self.past.split_whitespace();
        let without = endings.find_map(|ending| word.strip_suffix(ending));
        without.unwrap_or(word)
    }

    /// Takes the longest ending off a word.
    ///
    /// Also tells whether a letter went with it that changes before some
    /// endings: "kitabi" is a form of "kitap", and "debugging" one of "debug".
    pub(crate) fn root<'w>(&self, word: &'w str) -> (&'w str, bool) {
        let cuts = word.char_indices().map(|(at, _)| at).skip(3);
        let forms = cuts.map(|at| word.split_at(at));
        for (root, ending) in forms.filter(|(_, ending)| self.is_ending(ending)) {
            // A single letter is too often part of the word itself.
            if ending.len() == 1 && root.chars().nth(3).is_none() {
                continue;
            }
            let changes = root.chars().nth(4).is_some()
                && root.ends_with(['b', 'c', 'd', 'g'])
                && ending.starts_with(['a', 'e', 'i', 'u']);
            return (&root[..root.len() - usize::from(changes)], changes);
        }
        (word, false)
    }
}

const ENGLISH: usize = 0;
const TURKISH: usize = 1;

static LANGUAGES: LazyLock<[Language; 7]> = LazyLock::new(|| {
    let language = |common: &'static str, endings: &'static str, past| Language {
        common: common.split_whitespace().chain(ANYWHERE).collect(),
        endings: endings.split_whitespace().collect(),
        past,
    };
    [
        language(ENGLISH_WORDS, "s es ed ing", ""),
        language(TURKISH_WORDS, TURKISH_ENDINGS, TURKISH_PAST),
        language(GERMAN_WORDS, "e en er ern es em n s", ""),
        language(FRENCH_WORDS, "s e es ee ees er ez ent x", ""),
        language(SPANISH_WORDS, "s es o a os as", ""),
        language(PORTUGUESE_WORDS, "s es o a os as", ""),
        language(ITALIAN_WORDS, "i e o a", ""),
    ]
});

/// What people call this in every language.
const ANYWHERE: [&str; 3] = ["session", "sessions", "chat"];

const ENGLISH_WORDS: &str = "\
    a about after again ago agree agreed all also am an and any anything are aren as ask asked \
    asking at back be because been before but by can carry choose chose chosen continue \
    continuing conversation could couldn decide decided decision did didn discuss discussed do \
    does doesn doing don done down each earlier ever for from get go going got had hadn happen \
    happened has hasn have haven he her here him his how if in into is isn it its just keep know \
    last leave left let like ll made make may me mean meant mention mentioned more most my no not \
    now of off on once one only or other our out over past pick please previous previously re \
    recall remember remind resume said same say settle settled she should shouldn so some \
    something still stop stopped such talk talked talking tell than that the their them then \
    there these they thing things think this those thought time to told too tried try up us use \
    used ve very want was wasn we week were weren what when where which while who why will with \
    won would wouldn yes yesterday yet you your";

const TURKISH_WORDS: &str = "\
    ac acaba al ama ancak artik asil at az bahset bak bana baska bazi belki ben bence beni benim \
    bile bir biraz biri birsey biz bize bizim boyle bu bul buna bunda bunlar bunlari bunu bunun \
    burada cok coz cunku da daha dair de defa degil den devam diger diye dun dusun edebilir \
    edebiliriz edelim eder en et evet falan filan gecen gecenlerde gel geri gibi git gor gore \
    gozuk gun hadi hafta hakkinda hala hangi hangileri hangisi hani hatirla hatirliyor hem hep \
    hepsi her hic icin icinde ile ilgili ise isi isin isinde isine isini isiyle isler isleri iste \
    kac kaca kacinci kacta kadar kal kaldigim kaldigimiz kaldik kalmis kalmistik karar kararlastir \
    kendi ki kim kimden kime kimi kimin kon konus konusma konustuk koy kur lazim mesele meselesi \
    mevzu mevzusu mi midir misin misiniz miydi miydik miydim miydin miydiniz miyim miyiz mu mudur \
    musun musunuz muydu muyduk muydum muydun muydunuz muyum muyuz nasil ne neden nedir neler \
    nerde nerede nereler nerelere nereye nereyi neydi o oku ol olan olarak olay olayi olayina \
    olayini oldu olsun olur on ona once onceki onlar onu onun orada oturum oturumda oturumu \
    oturumun oyle peki sadece sana sec secmis secti sectik sefer sen senin sey seyi seyler simdi \
    sira sirada sohbet son sonra sor soyle su sunu tamam tane tanesi tekrar tum tut var vardi \
    varmis ve ver veya ya yani yap yapalim yaptigimiz yaptik yaz yer yerde yerden yeri yine yok \
    yoktu zaten";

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
    mustuk mustum mustun mustu mustunuz muslardi muslerdi";

const GERMAN_WORDS: &str = "\
    aber alle allem allen alles als also am an andere anderen anderer anderes auch auf aus bei \
    beim beschlossen besprochen bin bis bist bitte da dabei damals damit dann daran darauf daruber \
    das dass davon dazu dein deine dem den denn der des dich die dies diese diesem diesen dieser \
    dieses dir doch dort du durch ein eine einem einen einer eines einmal entscheiden entscheidung \
    entschieden er erinnere erinnern erinnerst erwahnt es etwas euch fur gab ganz gegen gehabt \
    gemacht gemeint genau genommen gerade gesagt gesprach gesprochen gestern getan gewahlt gewesen \
    gibt ging habe haben hast hat hatte hatten hattest hier ich ihm ihn ihr im immer in ins ist ja \
    jetzt kann kannst kein keine keinen konnen konnte letzte letzten letztens letzter letztes \
    machen mal man mehr mein meine meinen mich mir mit mochte nach neulich nicht nichts noch \
    nochmal nun nur ob oder ohne schon sehr sein seine sich sie sind sitzung so soll sollen sollte \
    sollten uber um und uns unser unsere unter unterhaltung vereinbart vom von vor vorher vorige \
    vorigen wann war waren warum was weißt weiter weitermachen welche welchem welchen welcher \
    welches wenn wer werden wie wieder wir wird wo woche wollen wollte wollten worden wozu wurde \
    wurden zu zuletzt zum zur zuruck zwischen";

const FRENCH_WORDS: &str = "\
    a ai alors apres as au aucun aussi autre autres aux avaient avais avait avant avec avez aviez \
    avions avoir avons bien c ca car ce cela ces cet cette choisi choisir chose choses comme \
    comment continuer convenu conversation d dans de decide decider decision deja depuis dernier \
    derniere dernieres derniers des dire discute discuter dit dites donc dont du elle elles en \
    encore ensuite es est et etaient etait ete etions etre eu eux faire faisait faisions fait fois \
    hier ici il ils j je l la laisse le les leur leurs lors lui m ma mais me meme memes mentionne \
    mes moi moins mon n ne ni nos notre nous on ont ou par parce parle parler parlions pas passe \
    passee pendant peu peut peux plus plusieurs pour pourquoi pouvons precedent precedente pris \
    propos puis qu quand que quel quelle quelles quels qui quoi rappeler rappelle rappelles \
    reprendre reste s sa sais sans se semaine sera ses si soir son sont souvenir souviens sujet \
    sur t ta te tes toi ton toujours tous tout toute toutes tres trouve tu un une va vais vas veux \
    voir vois vos votre vous vu y";

const SPANISH_WORDS: &str = "\
    a acerca acordado acordamos acordar acuerda acuerdas acuerdo ahora al algo algun alguna \
    algunos alla alli anterior anteriores antes aqui asi aun aunque ayer bien cada como con \
    continuar conversacion cosa cosas cual cuales cuando cuanto cuantos de decia decidido \
    decidimos decidir decision dejamos del desde despues dia dice dicho dije dijimos dijiste donde \
    el ella ellos en entonces entre era eramos es esa ese eso esos esta estaba estabamos estamos \
    estan estar estas este esto estos estuvimos fue fueron ha habia habiamos hablado hablamos \
    hablar hace hacemos hacer haces hacia han has hasta hay he hecho hemos hicimos hiciste hizo \
    hoy la las le les lo los luego mas me mencionado mencione mi mis mismo mismos mucho muy nada \
    ni no nos nosotros nuestra nuestro o os otra otras otro otros para pasada pasado pero poco \
    podemos podria por porque pregunte puede puedes pues que quedamos quedo quien quiero recordar \
    recuerda recuerdas recuerdo respecto se sea semana ser sesion sesiones si sido siempre sin \
    sobre solo son su sus tal tambien tan te tenemos tener tenia teniamos ti tiene tienes todo \
    todos tu tus ultima ultimas ultimo ultimos un una uno usted va vamos ver vez vimos y ya yo";

const PORTUGUESE_WORDS: &str = "\
    a acerca acordamos acordo agora ai ainda algo algum alguma alguns ali anterior anteriores \
    antes ao aos apos aqui aquela aquele aquilo as assim ate bem cada cerca coisa coisas com \
    combinado combinamos como conosco continuar conversa conversamos conversar da das de decidido \
    decidimos decidir decisao dela dele depois desde dessa desse desta deste dia disse dissemos \
    disseste dizer do dos e ela elas ele eles em entao entre era eram eramos essa essas esse esses \
    esta estamos estao estar estava estavamos este estes estou eu falado falamos falar faz fazer \
    feito fez fica ficamos ficou fiz fizemos foi fomos foram ha havia hoje isso isto ja la lembra \
    lembrar lembras lhe logo mais mas me mencionei mesma mesmo meu meus mim minha minhas muito na \
    nada nao nas nem nenhum no nos nossa nosso num numa o onde ontem os ou outra outras outro \
    outros para passada passado pela pelo perguntei pode podemos poderia por porque pouco pra \
    quais qual quando quanto quantos que quem quero respeito sabe se seja sem semana sempre ser \
    sessao sessoes seu seus sim so sobre sua suas tal tambem tao te tem temos tenho ter teu tinha \
    tinhamos todo todos tu tudo ultima ultimas ultimo ultimos um uma vai vamos ver vez vimos voce \
    voces";

const ITALIAN_WORDS: &str = "\
    a abbiamo ad adesso ai al alcune alcuni all alla alle allo allora altra altre altri altro \
    anche ancora avere aveva avevamo avevano avevi avevo bene c che chi ci cio circa come con \
    concordato continuare conversazione cosa cose cosi cui d da dai dal dall dalla dalle decidere \
    decisione deciso degli dei del dell della delle dello detto di dice dicevamo dire discusso \
    dobbiamo dopo dove e ed era erano eravamo essere fa facciamo fare fatto fino fra gia gli ha \
    hai hanno ho i ieri il in insieme invece io l la lasciato le lei li lo loro lui ma mai me \
    menzionato mi mia mie miei mio molto ne negli nei nel nell nella nelle nello niente no noi non \
    nostra nostro o oggi ogni oppure ora parlare parlato parlavamo passata passato per perche piu \
    po poco poi possiamo potremmo precedente precedenti prima proposito puo puoi qual qualche \
    qualcosa quale quali quando quanti quanto quel quella quelle quelli quello questa queste \
    questi questo qui quindi ricorda ricordare ricordi riguardo rimasti riprendere sai sara scelto \
    scorsa scorse scorso se sei sempre senza sessione sessioni settimana si sia siamo solo sono \
    sopra sta stata stato stavamo stavo stesso su sua sue sugli sui sul sull sulla sulle suo te ti \
    tra tu tua tuo tutti tutto ultima ultime ultimi ultimo un una uno va vi via voi volta volte \
    vorrei";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::fold;

    fn of(question: &str) -> usize {
        let language = Language::of(question, &fold(question));
        let is_it = |other: &Language| std::ptr::eq(other, language);
        LANGUAGES.iter().position(is_it).unwrap_or(usize::MAX)
    }

    #[test]
    fn a_question_shows_its_language() {
        for (language, questions) in [
            [
                "What did we decide about the login page?",
                "login page",
                "",
                "walnut",
            ],
            [
                "hani giriş sayfası vardı ya",
                "kupon listesi nerede",
                "yönlendirme kuralı",
                "neydi",
            ],
            [
                "Was haben wir zum Warenkorb beschlossen?",
                "wie ging das",
                "woran lag es damals",
                "Weißt du noch",
            ],
            [
                "qu'est-ce qu'on a décidé pour l'équipe ?",
                "où est le panier",
                "tu te souviens",
                "pourquoi",
            ],
            [
                "¿Qué decidimos sobre el carrito?",
                "cuando hablamos del carrito",
                "¿y esto?",
                "luego",
            ],
            [
                "O que você disse sobre o carrinho?",
                "onde ficou isso",
                "você lembra",
                "não",
            ],
            [
                "Cosa abbiamo deciso per il carrello?",
                "di che parlavamo",
                "ti ricordi il carrello",
                "perché",
            ],
        ]
        .into_iter()
        .enumerate()
        {
            for question in questions {
                assert_eq!(of(question), language, "{question}");
            }
        }
    }

    #[test]
    fn endings_are_those_of_the_language() {
        let root = |language: usize, word| LANGUAGES[language].root(word);
        // In Turkish "-in" and "-le" are endings, and in English part of the word.
        assert_eq!(root(ENGLISH, "login"), ("login", false));
        assert_eq!(root(ENGLISH, "table"), ("table", false));
        assert_eq!(root(ENGLISH, "redirects"), ("redirect", false));
        assert_eq!(root(ENGLISH, "debugging"), ("debug", true));
        for (word, expected) in [
            ("oturumlarini", ("oturum", false)),
            ("ekranindaki", ("ekran", false)),
            ("dosyasini", ("dosya", false)),
            ("bagimliligini", ("bagimlili", true)),
            ("masada", ("masa", false)),
            ("veri", ("veri", false)),
            ("", ("", false)),
        ] {
            assert_eq!(root(TURKISH, word), expected, "{word}");
        }
        assert_eq!(root(2, "warenkorbs").0, "warenkorb");
        assert_eq!(root(3, "connexions").0, "connexion");
        assert_eq!(root(4, "carritos").0, "carrit");
        assert_eq!(root(6, "carrelli").0, "carrell");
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
