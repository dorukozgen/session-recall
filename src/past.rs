//! Whether a message asks about something that has happened.
//!
//! "Which limit did we pick" has no word that points to earlier work. All that
//! tells is a question together with a verb in the past tense.
//!
//! This is not a grammar. It knows the words that ask, the most usual verbs and
//! the endings that hardly any other word has. What it takes for a question by
//! mistake is only looked up, and nothing is said unless something fits.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::language::Language;
use crate::query::fold;

/// What a message asks about the past.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asks {
    /// What, which, why or how it was.
    What,
    /// Only whether it was.
    Whether,
}

/// Finds out whether a message asks about something that has happened, by
/// nothing but the tense of its verbs.
pub(crate) fn asks_about_the_past(message: &str) -> Option<Asks> {
    let mut found = None;
    for line in message.lines() {
        let clauses = clauses(line);
        for (at, clause) in clauses.iter().enumerate() {
            let before = at.checked_sub(1).map(|before| &clauses[before]);
            for tense in TENSES {
                let Some(asks) = tense.asks(clause, before) else {
                    continue;
                };
                // The same word can be another in the next language: "was" asks in German.
                if Language::is_rather_another(line, tense) {
                    continue;
                }
                if asks == Asks::What {
                    return Some(asks);
                }
                found = Some(asks);
            }
        }
    }
    found
}

/// A part of a sentence, with a verb of its own.
struct Clause {
    words: Vec<Word>,
    /// Whether it ends with a question mark, or begins like a question in French.
    is_question: bool,
    /// Whether it is followed by a colon, as in "What I tried: a restart".
    is_heading: bool,
}

/// A word in small letters, as it is written and without accents.
struct Word {
    written: String,
    plain: String,
}

/// Takes a line apart where one statement or question ends and another begins.
fn clauses(line: &str) -> Vec<Clause> {
    const BUT: &str = "but because ama fakat lakin cunku aber weil mais pero mas";
    let mut clauses = Vec::new();
    let mut words: Vec<Word> = Vec::new();
    let mut end = |words: &mut Vec<Word>, sign: Option<char>| {
        if !words.is_empty() {
            let is_in_french = |words: &[Word]| {
                words[0].plain == "est" && words[1].plain == "ce" && words[2].is_in("que qu")
            };
            let is_question = sign == Some('?') || words.windows(3).any(is_in_french);
            clauses.push(Clause {
                words: std::mem::take(words),
                is_question,
                is_heading: sign == Some(':'),
            });
        }
    };
    for piece in line.split_whitespace() {
        let piece: String = piece.nfc().collect::<String>().to_lowercase();
        let is_between = |c: char| !c.is_alphanumeric() && !is_combining_mark(c);
        for written in piece.split(is_between).filter(|word| !word.is_empty()) {
            let word = Word::new(written);
            if word.is_in(BUT) {
                end(&mut words, None);
            } else {
                words.push(word);
            }
        }
        let last = piece.trim_end_matches(['"', '\'', ')', '”', '’']);
        if last.ends_with([',', ';', ':', '.', '!', '?', '…']) {
            end(&mut words, last.chars().next_back());
        }
    }
    end(&mut words, None);
    clauses
}

impl Word {
    fn new(written: &str) -> Self {
        Self {
            written: written.to_owned(),
            plain: fold(written),
        }
    }

    /// Whether a list has the word. A star stands for any letters. What is in the
    /// list with an accent has to be written with it, and what has an equals sign
    /// before it without any.
    fn is_in(&self, list: &str) -> bool {
        let is = |entry: &str, word: &str| {
            if let Some(end) = entry.strip_prefix('*') {
                word.ends_with(end)
            } else if let Some(beginning) = entry.strip_suffix('*') {
                word.starts_with(beginning)
            } else {
                word == entry
            }
        };
        list.split_ascii_whitespace().any(|entry| {
            entry.strip_prefix('=').map_or_else(
                || is(entry, &self.written) || is(entry, &self.plain),
                |entry| self.written == entry,
            )
        })
    }
}

/// How questions and the past tense look in a language.
pub(crate) struct Tense {
    /// Words that ask, wherever they are.
    asks: &'static str,
    /// Words that ask what the verb after them says.
    asks_before: &'static str,
    /// Words that also join two parts of a sentence, as in "the file which was
    /// changed". They only ask something at the beginning.
    asks_in_front: &'static str,
    /// Words that mostly say when or where, as in "when i clicked it crashed".
    /// They only ask with a question mark, or with one of `begins` after them.
    asks_seldom: &'static str,
    /// What can come before a question: "so what", "for which", "can you tell me".
    fillers: &'static str,
    /// With one of these after it, a word asks wherever it is: "what limit did".
    inverts: &'static str,
    /// Verbs that begin a question for yes or no: "did it finish".
    begins: &'static str,
    /// Words that ask for yes or no, right after a verb or somewhere before one.
    whether: &'static str,
    /// What stands between two things: "was it this or that".
    or: &'static str,
    /// Verbs in the past tense, also those that `form` knows.
    past: &'static str,
    form: fn(&str) -> bool,
    /// What looks like one of them, but is not.
    not_past: &'static str,
    /// Words that make a description of the form before them: "marked as".
    describes: &'static str,
    /// Forms of the past that need a verb of `have` before them.
    participles: &'static str,
    participle: fn(&str) -> bool,
    have: &'static str,
    /// Those that need one of `be`, as in "ist gesunken" or "has written". With
    /// others `be` tells of a state: "is marked".
    gone: &'static str,
    be: &'static str,
    /// Before `be` these make a past of all of them: "si è risolto".
    reflexive: &'static str,
    /// Verbs that are the same in the present. After who did it they are taken for
    /// the past: "the limit we set".
    same: &'static str,
    /// How many words can be between a verb of `have` or `be` and its form.
    reach: usize,
    /// In English the same forms need no other verb, unless one of these is there.
    now: &'static str,
    /// Who did it. Before a verb they show that nothing is asked: "you did run it".
    subjects: &'static str,
}

static TENSES: [&Tense; 7] = [
    &ENGLISH,
    &TURKISH,
    &GERMAN,
    &FRENCH,
    &SPANISH,
    &PORTUGUESE,
    &ITALIAN,
];

const fn never(_: &str) -> bool {
    false
}

const NOTHING: Tense = Tense {
    asks: "",
    asks_before: "",
    asks_in_front: "",
    asks_seldom: "",
    fillers: "",
    inverts: "",
    begins: "",
    whether: "",
    or: "",
    past: "",
    form: never,
    not_past: "",
    describes: "",
    participles: "",
    participle: never,
    have: "",
    gone: "",
    be: "",
    reflexive: "",
    same: "",
    reach: 3,
    now: "",
    subjects: "",
};

impl Tense {
    /// What a clause asks about the past, with the one before it.
    fn asks(&self, clause: &Clause, before: Option<&Clause>) -> Option<Asks> {
        let words = &clause.words;
        // Most of what people write asks nothing, and that has to be found out quickly.
        let others = [self.begins, self.whether, self.or];
        let is_sign =
            |word: &Word| self.asks_with(word) || others.iter().any(|list| word.is_in(list));
        if clause.is_heading || !clause.is_question && !words.iter().any(is_sign) {
            return None;
        }
        let first = words.iter().position(|word| !word.is_in(self.fillers))?;
        let past = self.past_verbs(words);
        let has_past = |from: usize| past[from..].contains(&true);

        let mut asked = (0..words.len()).filter_map(|at| self.asks_from(clause, first, at));
        // "You suggested a library, which one?" has the verb before the question.
        let is_all_of_it = |before: &Clause| {
            let is_asking = |word: &Word| self.asks_with(word) || word.is_in("one ones ca o bu");
            words.iter().any(|word| self.asks_with(word))
                && words.iter().all(is_asking)
                && self.past_verbs(&before.words).contains(&true)
        };
        if asked.any(has_past) || before.is_some_and(is_all_of_it) {
            let is_command = |last: &Word| last.is_in(COMMANDS_AT_THE_END);
            return (!words.last().is_some_and(is_command)).then_some(Asks::What);
        }
        let is_about_it = |(at, word): (usize, &Word)| {
            let is_next = at > 0 && past[at - 1];
            word.is_in(self.whether) && (is_next || has_past(at))
                || word.is_in(self.or) && at > first && has_past(0)
        };
        // "You did run it" has who did it before the verb.
        let is_told = words[..first].iter().any(|word| word.is_in(self.subjects));
        let is_question = clause.is_question || words[first].is_in(self.begins) && !is_told;
        (is_question && has_past(0) || words.iter().enumerate().any(is_about_it))
            .then_some(Asks::Whether)
    }

    /// Where the verb can begin that a word asks about, if it asks at all.
    fn asks_from(&self, clause: &Clause, first: usize, at: usize) -> Option<usize> {
        let words = &clause.words;
        let word = &words[at];
        if word.is_in(self.asks) && !words[0].is_in(COMMANDS) {
            return Some(0);
        }
        let begins = |at: usize| words.get(at).is_some_and(|word| word.is_in(self.begins));
        if word.is_in(self.asks_before) {
            // It can also come last, right after the verb.
            let is_last = at > 0 && at + 1 == words.len();
            return Some(if is_last { at - 1 } else { at });
        }
        let is_asking = word.is_in(self.asks_in_front)
            && (at == first || self.is_inverted(words, at))
            || word.is_in(self.asks_seldom)
                && (at == first && clause.is_question || begins(at + 1));
        is_asking.then_some(at)
    }

    /// Whether a word can ask for something, and not only for yes or no.
    fn asks_with(&self, word: &Word) -> bool {
        self.question_words().iter().any(|list| word.is_in(list))
    }

    fn question_words(&self) -> [&'static str; 4] {
        [
            self.asks,
            self.asks_before,
            self.asks_in_front,
            self.asks_seldom,
        ]
    }

    /// Whether a piece of a text is a verb that says what was done.
    pub(crate) fn has_verb(&self, piece: &str) -> bool {
        let piece = piece.trim_matches(|c: char| !c.is_alphanumeric());
        let word = Word::new(&piece.nfc().collect::<String>().to_lowercase());
        let lists = [self.past, self.participles, self.gone];
        !word.is_in(self.not_past)
            && (lists.iter().any(|list| word.is_in(list))
                || (self.form)(&word.plain)
                || (self.participle)(&word.plain))
    }

    /// Whether a word without accents is one that asks.
    pub(crate) fn is_question_word(&self, word: &str) -> bool {
        let word = Word::new(word);
        let lists = self.question_words();
        lists.iter().any(|list| word.is_in(&fold(list)))
    }

    /// Whether the verb comes before who did it, as only questions have it. In
    /// "undo what you did" it does not.
    fn is_inverted(&self, words: &[Word], asks: usize) -> bool {
        const FAR: usize = 5;
        let after = words.iter().enumerate().skip(asks + 1).take(FAR);
        let mut after = after.take_while(|(_, word)| !word.is_in(self.subjects));
        let verb = after.find(|(_, word)| word.is_in(self.inverts));
        verb.is_some_and(|(at, _)| at > asks + 1 || !words[asks].is_in("who which"))
    }

    /// Which words of a clause are verbs in the past tense.
    fn past_verbs(&self, words: &[Word]) -> Vec<bool> {
        // "Can you tell me" says nothing about the time of what comes after it.
        let first = words.iter().position(|word| !word.is_in(self.fillers));
        let first = first.unwrap_or_default();
        let is_description = |at: usize| {
            let next = words.get(at + 1);
            next.is_some_and(|next| next.is_in(self.describes))
        };
        let is_past = |at: usize| {
            self.may_be_past(&words[first..], at - first)
                && !words[at].is_in(self.not_past)
                && !is_description(at)
        };
        let before = std::iter::repeat_n(false, first);
        before.chain((first..words.len()).map(is_past)).collect()
    }

    fn may_be_past(&self, words: &[Word], at: usize) -> bool {
        let word = &words[at];
        if word.is_in(self.past) || (self.form)(&word.plain) {
            return true;
        }
        let is_participle = word.is_in(self.participles) || (self.participle)(&word.plain);
        let has = |words: &[Word], list: &str| words.iter().any(|word| word.is_in(list));
        let near = at.saturating_sub(self.reach)..at;
        if !self.now.is_empty() {
            let is_done = at > 0 && words[at - 1].is_in(self.subjects);
            let is_now = has(&words[..at], self.now);
            // "What's the name you picked" is asked now, but was done before.
            let is_asked_now = at > 1 && has(&words[..2], "do does should can could will would");
            return is_participle && (is_done || !is_now)
                || word.is_in(self.same) && is_done && !is_asked_now
                || word.is_in(self.gone) && has(&words[near], self.be);
        }
        let is_reflexive =
            |be: usize| words[be].is_in(self.be) && be > 0 && words[be - 1].is_in(self.reflexive);
        is_participle && (has(&words[near.clone()], self.have) || near.clone().any(is_reflexive))
            || word.is_in(self.gone) && has(&words[near], self.be)
    }
}

/// These want something shown, not told: "montre moi quels tests ont échoué".
const COMMANDS: &str = "montre montrez affiche liste trouve explique verifie regarde \
    muestrame muestra lista busca explicame revisa ensename mostra mostre explica verifica \
    mira comprueba averigua fammi elenca trova spiegami controlla cerca";
/// In Turkish they come last.
const COMMANDS_AT_THE_END: &str = "goster gosterir listele bul bak yaz duzelt anlat acikla incele";

pub(crate) static ENGLISH: Tense = Tense {
    asks_in_front: "what whats which who whos whom whose why how",
    asks_seldom: "when where",
    fillers: "so and ok okay hey hi well btw also then wait sorry now or for in on at to from by \
        with about of under over after before since until tell me remind us say again quick \
        question please pls just could can would you do know",
    inverts: "did didnt didn",
    begins: "did didnt didn was wasnt wasn were werent weren had hadnt hadn",
    past: "did didnt didn was wasnt wasn were werent weren had hadnt hadn couldnt couldn went \
        came gave took chose broke wrote ran saw began became fell threw knew grew forgot drove \
        drew spoke stole swore tore wore woke rose shrank sank hid hung stuck struck",
    not_past: "need speed feed seed embed indeed exceed proceed succeed hundred red bed shed \
        weed breed",
    participles: "*ed got made said told found left kept lost built brought bought thought meant \
        sent spent won paid held led caught taught sold felt dealt",
    gone: "done gone taken given written broken chosen shown seen begun become come drawn driven \
        fallen forgotten frozen grown hidden run stolen thrown torn",
    be: "has have had been ive weve youve",
    same: "set put cut hit cost let split read reset",
    now: "is are am be being do does dont doesnt don doesn can cant cannot should shall will \
        wont would may might must if whats whos s re needs happens",
    subjects: "i we you they he she it",
    ..NOTHING
};

pub(crate) static TURKISH: Tense = Tense {
    asks_before: "ne neyi neye neyin neyle neyden nesi nesini neler neleri nelere nelerin \
        nelerden nelerdi nelermis neydi neymis neden nedendi niye niyeydi nicin nasil nasildi \
        nasilmis kac kaca kaci kacini kacinci kacinda kactan kacti kacmis hangi* nere* nerd* kim \
        kimi kime kimin kimden kimle kimler* kimdi kimmis noldu nolmus* naptik naptin napmis* \
        napiyordu* kacinci* kacinda* kacta* kimde* kimin*",
    whether: "mi mu",
    describes: "olarak olan gibi bir",
    form: is_turkish_past,
    past: "neydi nelerdi noldu naptik naptin napiyordu*",
    ..NOTHING
};

pub(crate) static GERMAN: Tense = Tense {
    asks_in_front: "was wer wen wem wessen wie wieviel* warum wieso weshalb weswegen wann wo \
        woran worauf wodurch wofur womit woruber wozu wovon woher wohin welche*",
    fillers: "und also ok okay hey hi na sag mal sagmal mir bitte auf in an bei mit fur von zu \
        aus uber um unter seit bis ab wegen nach gegen durch eigentlich nochmal kannst du sagen \
        weißt",
    begins: "hat hast haben habt hab habe hatte hatten hattest war waren warst wurde wurden \
        ist sind bin bist",
    past: "war waren warst wart wars hatte hatten hattest wurde wurden wurdest gab gabs ging \
        gingen kam kamen lag lagen lags stand standen blieb blieben hieß hiess hießen lief liefen \
        fand fanden nahm nahmen schlug schlugen brach fiel fielen wollte wollten wolltest konnte \
        konnten konntest musste mussten durfte machte machten sagte sagten sagtest dachte dachten \
        brachte brachten kostete dauerte brauchte brauchten nutzte klappte scheiterte passierte \
        fehlte fehlten entschied schrieb sah ließ liess hielt rief verlor trat stieg sank ergab \
        bekam bekamen benutzte benutzten verwendete lautete stammte stellte setzte legte baute \
        wählte löste meldete meinte startete stoppte landete verursachte verhinderte empfahl \
        begann erschien gelang half trug warf zog bestand entstand verschwand vergaß",
    participle: is_german_participle,
    have: "habe hab haben hat hast habt",
    gone: "*gesunken *gestiegen *gegangen *gekommen *geblieben *geworden *gewesen *gelaufen \
        *gefallen *gewachsen passiert worden abgesturzt verschwunden entstanden aufgetreten \
        gescheitert",
    be: "ist sind bin bist",
    reach: 40,
    subjects: "ich du wir ihr er sie es man",
    ..NOTHING
};

pub(crate) static FRENCH: Tense = Tense {
    asks: "quoi combien quel quelle quels quelles lequel laquelle lesquels lesquelles pourquoi où \
        pk pkoi pq",
    asks_in_front: "que qu qui comment ou",
    asks_seldom: "quand",
    fillers: "et alors du coup dis donc au fait euh bon ok hey salut en de d a pour par sur dans \
        avec depuis jusqu c est moi tu peux me dire sais pouvez vous",
    or: "=ou",
    past: "etait etaient etais etions avait avaient avais avions aviez faisais utilisais voulais \
        pouvais savais disais *ait *aient",
    not_past: "fait sait trait lait parfait portrait retrait extrait souhait attrait plait \
        parait connait disparait apparait nait satisfait refait abstrait distrait *erait \
        *drait serait aurait devrait saurait ferait irait dirait pourrait verrait *eraient \
        *draient auraient devraient pourraient iraient",
    participles: "*é *ée *és *ées choisi* fini finis finie reussi suivi servi etabli rempli \
        defini garanti pris prise* appris compris repris mis mise* remis permis promis dit dite* \
        ecrit* inscrit decrit fait faite* refait conduit produit traduit construit detruit reduit \
        introduit vu vue* revu prevu* eu lu lue* pu su voulu fallu tenu obtenu retenu maintenu \
        perdu* rendu* vendu repondu attendu entendu defendu etendu recu* apercu concu resolu* \
        connu reconnu disparu apparu battu interrompu convaincu conclu exclu ouvert* offert \
        couvert decouvert* ete sorties change casse decide teste utilise ajoute supprime garde \
        retire installe configure laisse donne cree regle bloque lance demande propose essaye \
        essaie remplace active desactive deploye marche echoue corrige trouve note parle prefere \
        modifie passe",
    have: "ai as =a ont avons avez",
    gone: "venu* devenu* descendu* revenu* apparu* mort* passé* parti partis tombé* arrivé* allé* \
        resté* sorti sortis entré entrés monté* né née nés nées",
    be: "est sont es suis",
    reflexive: "s m t nous vous",
    ..NOTHING
};

pub(crate) static SPANISH: Tense = Tense {
    asks: "qué cuál cuáles cómo quién quiénes cuándo dónde adónde cuánto cuánta cuántos cuántas",
    asks_in_front: "que cual cuales como quien quienes donde cuanto cuanta cuantos cuantas porque \
        pq xq",
    asks_seldom: "cuando",
    fillers: "y entonces oye ok vale bueno en de del a al para por con sobre desde hasta segun \
        dime me puedes decir decirme sabes",
    or: "o",
    past: "*ó *aste *iste *aron *ieron *eron *aba *abas *abamos *aban *amos *imos fue fueron fui \
        fuiste hizo hice hicieron dijo dije dijeron puso puse pusieron tuvo tuve tuvieron estuvo \
        estuve pudo pude quiso quise supo vino trajo hubo dio vio era eran eras eramos habia \
        habian habias habiamos tenia tenian teniamos decia podia queria querian hacía salia debia \
        servia ponia iba iban usé dejé pasé puesto* rompio decidio eligio resolvio quedo paso \
        fallo arreglo funciono costo tardo hacian perdia* salian recibia devolvia aparecia* \
        existia ocurria leia* *é *í *dujo *puso *tuvo *hizo *dijo",
    not_past: "existe insiste consiste resiste persiste asiste triste chiste contraste desgaste \
        graba acaba vamos estamos damos hagamos necesitamos ultimos proximos minimos maximos \
        optimos anonimos decimos ramos tramos qué sé té café bebé porqué esté dé comité así aquí \
        allí ahí sí mí ti casi",
    participles: "*ado *ada *ados *adas *ido *ida *idos *idas hecho* dicho puesto* visto* \
        escrito* roto* vuelto abierto* resuelto* cubierto descubierto",
    have: "he has ha hemos habeis han",
    ..NOTHING
};

pub(crate) static PORTUGUESE: Tense = Tense {
    asks: "quê qual quais quanto quanta quantos quantas",
    asks_in_front: "que como quem onde porque pq oq",
    asks_seldom: "quando",
    fillers: "e entao ok oi olha em de do da no na o a ao pra para por com sobre desde ate me diz \
        pode podes dizer voce sabe",
    or: "ou",
    past: "*ou *iu *ceu *veu *rreu *ndeu *rdeu *lheu leu deu *ei *aram *eram *iram *aste *iste \
        *ava *avam *avas *avamos *amos *imos foi foram fui fomos fez fiz fizemos fizeste disse \
        dissemos disseste teve tive tivemos pôs pus pusemos veio era eram eramos havia haviam \
        tinha* tínhamos podia podiam queria queriam fazia faziam dizia devia ia iam impedia* \
        perdia* acontecia* recebia* abria saia caia vinha* trouxe trouxeram quis quiseram soube \
        souberam pôde puderam *beu *teu",
    not_past: "ou sou vou estou dou you sei lei rei hei *arei *erei *irei existe insiste consiste \
        resiste persiste triste contraste java trava grava lava vamos estamos ultimos proximos \
        minimos maximos otimos anonimos teu",
    ..NOTHING
};

pub(crate) static ITALIAN: Tense = Tense {
    asks: "quale quali qual quanti quante",
    asks_in_front: "che cosa cos come com chi dove dov perche quanto quanta perke xke xche",
    asks_seldom: "quando",
    fillers: "e allora ok senti di da a in con su per tra fra dal nel sul dimmi mi dici puoi \
        dirmi sai",
    or: "o oppure",
    past: "era erano ero eri eravamo *ava *avano *avamo *avo *avi *eva *evano *evamo *evo \
        *evi *iva *ivano *ivamo fu furono disse",
    not_past: "java lava brava bravo bravi chiavi grava cava scava leva rileva preleva solleva \
        eleva alleva brevi iva arriva attiva nativa relativa \
        alternativa reattiva interattiva priva scriva viva deriva definitiva iniziativa negativa \
        positiva successiva esclusiva effettiva",
    participles: "*ato *ata *ati *ate *uto *uta *uti *ute *ito *ita *iti *ite fatto* fatta fatti \
        fatte detto* messo messa messi scelto scelta scelti scritto scritta letto letta visto \
        vista preso presa presi deciso decisa rotto rotta aperto aperta chiuso chiusa risolto \
        risolta corretto corretta tolto tolta aggiunto aggiunta perso persa chiesto risposto \
        successo speso mosso ridotto prodotto tradotto introdotto spento acceso rimosso rimossa \
        raccolto raggiunto messe scelte scritte lette prese chiuse aperte risolte tolte perse \
        rotte vinto spinto dipinto offerto scoperto coperto nascosto sospeso concesso permesso \
        ammesso trasmesso promesso omesso esteso difeso diviso escluso incluso concluso proposto \
        imposto esposto composto disposto posto espresso compresso",
    have: "ho hai ha abbiamo avete hanno",
    gone: "successo successa stato stata stati state andato andata andati venuto venuta venuti \
        diventato diventata arrivato arrivata uscito uscita usciti uscite caduto caduta \
        rimasto rimasta rimasti partito partita sceso scesa salito salita nato nata cambiato \
        sparito sparita costato durato finito finita",
    be: "è sono sei siamo",
    reflexive: "si mi ti ci vi",
    ..NOTHING
};

/// Whether a Turkish word ends like a verb in the past: "vazgectik",
/// "bildiriyorduk", "neymis". The ending is "-ti" after some letters and "-di"
/// after others, which leaves out most nouns that end the same way.
fn is_turkish_past(word: &str) -> bool {
    // "Now", "self", "help", "seventy" and the like.
    const OTHER_WORDS: &str = "simdi kendi* hadi haydi yardim* adim* kadin efendi yedi birdi idi \
        istatistik lojistik plastik elastik optik taktik karakteristik statistik ustun gumus \
        altmis yetmis gecmis anladim anlamadim anlayamadim bilemedim";
    // With another ending these look like one: "testi", "kodu", "scripti".
    const NOUNS: &str = "test host post list request manifest digest rust cost *script prompt react \
        project object select backend frontend trend build field thread *board *word record card \
        guard standard cloud feed speed grid android id uuid ad soyad tad kayd ust dost kred uyd \
        ked gid hat hatt kad";
    let is_in = |word: &str, list: &str| {
        list.split_ascii_whitespace().any(|entry| {
            let ending = entry.strip_prefix('*').map(|end| word.ends_with(end));
            let beginning = entry.strip_suffix('*').map(|start| word.starts_with(start));
            ending.or(beginning).unwrap_or(word == entry)
        })
    };
    if is_in(word, OTHER_WORDS) {
        return false;
    }
    let without = |persons: &'static str| {
        let persons = persons.split_ascii_whitespace();
        persons
            .filter_map(|person| word.strip_suffix(person))
            .chain([word])
    };
    let is_heard = |form: &str| {
        let stem = form.strip_suffix("mis").or(form.strip_suffix("mus"));
        stem.is_some_and(|stem| !stem.is_empty())
    };
    let is_seen = |form: &str| {
        let mut letters = form.chars().rev();
        let is_closed = matches!(letters.next(), Some('i' | 'u'));
        let is_after = match letters.next() {
            Some('t') => matches!(letters.next(), Some('s' | 't' | 'k' | 'c' | 'p')),
            Some('d') => match letters.next() {
                Some('o') => letters.next() == Some('y'),
                before => before.is_some_and(|before| !"cfhkpqstx".contains(before)),
            },
            _ => false,
        };
        is_closed && is_after && !is_in(&form[..form.len() - 1], NOUNS)
    };
    without("m n k niz nuz lar ler").any(is_seen)
        || without("im um sin sun iz uz siniz sunuz lar ler").any(is_heard)
}

/// Whether a German word is a participle: "geloscht", "angelegt", "entschieden".
fn is_german_participle(word: &str) -> bool {
    const APART: &str = "an ab auf aus ein um vor zu zuruck hoch runter raus rein fest weg hin her \
        nach los durch fertig frei zusammen weiter bei mit wieder wiederher herunter hinunter \
        hinzu heraus hinaus vorbei bereit kaputt sicher";
    const INSEPARABLE: [&str; 9] = [
        "be", "ver", "er", "ent", "zer", "miss", "uber", "unter", "um",
    ];
    // Those in "-en" that have no "ge" look like any other word.
    const IRREGULAR: &str = "besprochen entschieden beschlossen vergessen verloren verworfen \
        verschoben erhalten vergeben verglichen beschrieben unterschieden unterschrieben ubernommen \
        entnommen bekommen begonnen verstanden empfohlen versprochen verbunden betrieben vermieden \
        ubertragen uberschrieben verlassen erfunden verboten ergeben \
        erschienen erfahren hinterlassen uberschritten unterbrochen ubersehen ubergeben umgangen";
    const NOUNS: &str = "gerat geraten gebiet gewicht geschaft gesicht gericht gehalt gestalt gesamt \
        geeignet gegenden bericht bereit besteht enthalt erhalt versteht entsteht bekommt beginnt \
        betrifft bekannt beliebt verlust verbot";
    let is_in = |list: &str| list.split_ascii_whitespace().any(|entry| entry == word);
    let begins = |word: &str| word.starts_with("ge");
    let is_apart = |prefix: &str| word.strip_prefix(prefix).is_some_and(begins);
    let has_ge = begins(word) || APART.split_ascii_whitespace().any(is_apart);
    let is_long = word.len() > 5;
    let ends = has_ge && (word.ends_with('t') || word.ends_with("en"))
        || word.ends_with('t') && INSEPARABLE.iter().any(|prefix| word.starts_with(prefix));
    word.ends_with("iert") || is_in(IRREGULAR) || is_long && ends && !is_in(NOUNS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Those of the messages that ask something else than they should.
    fn others<'a>(messages: &[&'a str], expected: Option<Asks>) -> Vec<&'a str> {
        let messages = messages.iter().copied();
        messages
            .filter(|message| asks_about_the_past(message) != expected)
            .collect()
    }

    #[test]
    fn a_question_word_and_a_past_tense_ask_about_the_past() {
        let messages = [
            "which pull request did that break",
            "what limit was it for uploads",
            "why did you pick sqlite over postgres for the offline cache",
            "so what came out of the load test",
            "they rejected the build, what was the reason they gave",
            "whats the cron expression you wrote for the nightly export",
            "for the export job what limit did we set",
            "who broke the login page",
            "how many rows were skipped by the importer",
            "hangi pr çakışmaya düştü",
            "kaç gün önceden bildiriyorduk",
            "neden vazgeçtik",
            "sepet servisinde yanıt süresi kaça düşmüştü",
            "ödeme ekranındaki çökmenin sebebi neymiş",
            "openrouter için ne yapmamız gerekiyodu",
            "disk listede çıkmıyordu, sorun neymiş",
            "borçları da katınca neyi ekleyemedik",
            "siteye 1.0 yerine ne yazacaktık",
            "kim kapatmış bu özelliği",
            "auf wie viel ist die ladezeit gesunken",
            "warum hast du dich gegen graphql entschieden",
            "wo lag eigentlich der fehler im kalender",
            "wie viele worker haben wir dem dienst gegeben",
            "ich hatte dir eine obergrenze genannt, wie hoch war die",
            "on était descendu à combien sur le temps de build",
            "comment t'as réglé le souci de fuseau horaire",
            "quelle lib on a prise pour les graphiques",
            "où est passé le script d'export",
            "tu m'avais proposé un nom pour le service, lequel",
            "ils ont répondu quoi pour le quota",
            "cuánto bajó el consumo de memoria",
            "qué puerto le puse al servicio",
            "te pasé un límite por minuto, cuál era",
            "qué hemos cambiado en el carrito",
            "pra quanto caiu o tempo de resposta",
            "por que o container reiniciava sozinho",
            "que biblioteca eu acabei usando",
            "quantos testes quebraram com o django novo",
            "perché avevi scartato kafka per gli ordini",
            "che nome ho dato alla variabile",
            "cosa è venuto fuori dall'analisi",
            "la query era lenta per quale motivo",
            "cosa rallentiva la pagina, cosa appesantiva il sito",
            // Looks like Spanish as much as like Portuguese.
            "que biblioteca de imagem eu acabei usando",
            "a partir de cuántas líneas se perdía contenido",
            "o que impedia o app de voltar",
        ];
        assert_eq!(others(&messages, Some(Asks::What)), [""; 0]);
    }

    #[test]
    fn irregular_verbs_are_known() {
        let messages = [
            "whats the limit we set for uploads",
            "which key did it use and who sold it",
            "what drove the costs up",
            "how much it cost we knew, but what caught the bug",
            "was ergab der lasttest",
            "welchen port bekam der dienst",
            "wie lautete der befehl",
            "wer empfahl die bibliothek",
            "dónde guardé la copia",
            "qué escribí en el contrato",
            "qué redujo el tiempo de carga",
            "quién propuso el nombre",
            "quem trouxe esse erro",
            "por que ele recebeu dois emails",
            "o que a gente quis dizer com isso",
            "quali prove abbiamo escluso",
            "che cosa ha proposto il cliente",
            "kaçıncı sıradaydı bu ürün",
            "bu iş kimdeydi",
            "qu'est-ce qui rendait la page si lente",
        ];
        assert_eq!(others(&messages, Some(Asks::What)), [""; 0]);
    }

    #[test]
    fn a_question_can_be_built_in_other_ways() {
        let messages = [
            // The word that asks comes last.
            "rapor sayfası boş geliyodu neden",
            "dosyayı sildik niye",
            "what have you done with the old exporter",
            "which files has it written so far",
            "why have the snapshots broken",
            // Someone is asked to tell.
            "could you tell me how many strings were left",
            "can you tell me which one it was",
            "kannst du mir sagen woran es lag",
            "tu peux me dire pourquoi ça plantait",
            "me puedes decir por qué fallaba",
            "pode me dizer onde ficou o arquivo",
            "mi dici perché il plugin gracchiava",
            // Participles without the usual beginning.
            "was haben die lasttests ergeben",
            "womit habe ich die sicherung wiederhergestellt",
            "was habt ihr noch hinzugefügt",
            // As people write in a hurry.
            "pq a página reprovou na auditoria",
            "pk ça a planté",
            "deu quanto o teste de carga",
        ];
        assert_eq!(others(&messages, Some(Asks::What)), [""; 0]);
    }

    #[test]
    fn some_only_ask_whether_something_was() {
        let messages = [
            "did the migration on the invoices table ever finish",
            "i tried a longer timeout, did that do anything",
            "was it the cdn or the service worker",
            "push bildirimleri ios tarafında çalıştı mı",
            "jwt mi session mı seçtik",
            "hat das zertifikat am ende funktioniert",
            "haben wir den alten cronjob gelöscht oder nur deaktiviert",
            "ist aus dem test was geworden",
            "est-ce que le correctif a marché",
            "probamos a subir el pool, sirvió de algo?",
            "o cliente aprovou o layout novo?",
            "il problema delle email si è risolto?",
            "o erro no checkout era do front ou da api",
            "on a gardé ou supprimé l'ancienne page",
            "quedó activado o no el renderizado",
            "la pipeline girava su runner nostri o esterni",
        ];
        assert_eq!(others(&messages, Some(Asks::Whether)), [""; 0]);
    }

    #[test]
    fn a_question_about_now_or_a_statement_asks_nothing_about_the_past() {
        let messages = [
            "",
            "why is this endpoint deprecated",
            "how are the values stored",
            "which env vars are required",
            "show me which tests failed in the log",
            "i restarted the server and now it works, can you add a healthcheck",
            "the file which was changed is too long",
            "undo what you did",
            "what if the user closed the tab",
            "what do we need for speed",
            "when i clicked it crashed",
            "yaptım ama neden çalışmıyor",
            "sunucuyu yeniden başlattım şimdi ne yapalım",
            "bu kodu nasıl düzeltirim",
            "şimdi hangi testi çalıştıralım",
            "hangi testler patladı göster",
            "kendi modunu nasıl seçer",
            "warum ist diese methode als veraltet markiert",
            "was passiert wenn die api 429 zurückgibt",
            "ich hab den server neu gestartet, jetzt geht es",
            "welche versionen haben wir",
            "pourquoi cette fonction est dépréciée",
            "montre moi quels tests ont échoué",
            "liste les endpoints qui ont renvoyé une 500",
            "j'ai relancé le conteneur et ça marche",
            "por qué está obsoleto este método",
            "reinicié el servidor y ya funciona",
            "cuáles son los últimos cambios",
            "por que essa função está depreciada",
            "lista os arquivos que foram alterados",
            "perché questo metodo è deprecato",
            "come funziona java qui",
            "which set of icons is better",
            "what should we put there",
            "qué café hay aquí",
            "bu fonksiyon neden kaldırılmış olarak işaretli",
            "kapanmış gibi görünen sekme hangisi",
            "quelle est la différence entre un thread et une coroutine",
            "qu'est-ce qui reste à faire",
            "mira qué se rompió y arréglalo",
            "kannst du mir sagen welche tests fehlschlagen",
            "can you fix what broke",
            "du hast den server neu gestartet",
            "you did run the formatter",
            // These are headings.
            "what i tried: a restart and a new token",
            "was ich gemacht habe: neustart",
            "ne yaptık: sunucuyu yeniden başlattık",
            "how is it done in the other module",
            "quale iva si attiva qui",
            "o cliente quer o layout novo ou o antigo",
        ];
        assert_eq!(others(&messages, None), [""; 0]);
    }
}
