//! Copier, déplacer, renommer, jeter, annuler depuis la fenêtre.
//!
//! Rien ne s'écrit d'ici : un programme à part fait le travail, et ce module le suit. Voir
//! `docs/ADR/0015-ecrire-sans-perdre.md`.

use std::{
    collections::{HashSet, VecDeque},
    io,
    path::Path,
};

use gpui::WeakEntity;
use outreverre_ipc::{
    Jete,
    travail::{Consigne, Fin, Reponse, Suite, Travail},
};
use outreverre_shell::{
    eleve, glisser,
    operation::{self, Fait, Historique, Operation, Origine, a_retenir},
    presse::{self, Fichiers},
};

use super::{
    Adresse, AnyElement, Arc, Cible, Context, Div, Duration, Entree, Fenetre, Instant,
    InteractiveElement as _, IntoElement, KeyDownEvent, Lieu, Mode, Nouvelle, ParentElement as _,
    PathBuf, Pixels, Render, ScrollStrategy, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, ailleurs, chemin, div, hote, milliers, px, taille_lisible, theme,
};
use gpui::{
    AppContext as _, DragMoveEvent, ExternalPaths, MouseButton, Point, prelude::FluentBuilder as _,
    relative,
};

/// En deçà, une opération finit avant qu'on ait le temps de lire son avancement.
const DISCRET: Duration = Duration::from_millis(400);
/// Un élément créé qui n'est toujours pas dans la liste n'y viendra plus : un filtre le cache.
const PATIENCE: Duration = Duration::from_secs(5);

/// Ne perd rien : Windows demande encore l'accord.
const EN_ADMINISTRATEUR: &str = "Continuer en administrateur";

/// Ce que les fils d'écriture rapportent. Le numéro est celui de l'opération.
pub(crate) enum Ecrit {
    Lancee(u64, Operation),
    Suite(u64, Suite),
    /// Rien n'a commencé.
    Rate(u64, String),
    /// Le presse-papiers porte ces fichiers, sous ce numéro. Vrai s'ils sont coupés.
    Pose(Result<(u32, Vec<PathBuf>, bool), String>),
    /// Ce qu'il faut coller, et où.
    Presse(Result<Option<Fichiers>, String>, PathBuf),
    /// Un autre programme a repris le presse-papiers.
    PresseChangee,
    Jetes(u64, Vec<PathBuf>, Result<Vec<Jete>, String>),
    /// Sortis de la Corbeille, et ceux qui n'ont pas pu l'être.
    Rendus(u64, Vec<PathBuf>, Vec<(PathBuf, PathBuf)>, Option<String>),
    /// Un glisser vers un autre programme n'a pas pu se faire.
    GlisseRate(String),
    /// Opérations qu'une coupure a laissées au milieu.
    Coupees(usize),
}

/// Les programmes à part, et le dossier où ils tiennent leurs journaux.
#[derive(Clone)]
pub(super) struct Atelier {
    pub(super) travail: PathBuf,
    pub(super) hote: PathBuf,
    pub(super) journaux: PathBuf,
    pub(super) accord: Accord,
}

/// Comment s'obtiennent les droits d'administrateur. Un essai n'a personne pour répondre à Windows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Accord {
    Demande,
    /// Même chemin, avec les droits ordinaires.
    #[cfg(test)]
    Suppose,
    #[cfg(test)]
    Refuse,
}

impl Atelier {
    #[cfg(not(test))]
    fn new() -> Self {
        let base = crate::memoire::fichier().unwrap_or_default();
        Self {
            travail: operation::programme(),
            hote: hote::programme(),
            journaux: base.with_file_name("journaux"),
            accord: Accord::Demande,
        }
    }

    /// Les programmes sont plus haut que les essais, à une profondeur qui dépend de Cargo. Jamais les
    /// vrais journaux.
    #[cfg(test)]
    fn new() -> Self {
        let haut = |p: PathBuf| {
            let nom = p.file_name().unwrap_or_default().to_owned();
            let mut dessus = p.ancestors().skip(1).map(|d| d.join(&nom));
            dessus.find(|p| p.exists()).unwrap_or(p)
        };
        let nom = format!("outreverre-f-journaux-{}", std::process::id());
        Self {
            travail: haut(operation::programme()),
            hote: haut(hote::programme()),
            journaux: std::env::temp_dir().join(nom),
            accord: Accord::Suppose,
        }
    }
}

/// Des éléments de la liste, pris à un instant. Leurs chemins s'écrivent hors du fil d'interface.
#[derive(Clone)]
pub(super) struct Lot {
    lieu: Lieu,
    entrees: Vec<Arc<Entree>>,
}

/// Un téléphone, une archive ou un disque entier n'ont pas de chemin où travailler.
fn a_un_chemin(lieu: &Lieu, e: &Entree) -> bool {
    match &e.adresse {
        Some(Adresse::Disque(_)) => true,
        Some(Adresse::Shell(_)) => false,
        None => matches!(lieu, Lieu::Dossier(_)),
    }
}

impl Lot {
    fn chemins(&self) -> Vec<PathBuf> {
        let e = self.entrees.iter();
        e.map(|e| chemin(&self.lieu, e)).collect()
    }
}

#[derive(Clone)]
pub(super) enum Cibles {
    Lot(Lot),
    Chemins(Vec<PathBuf>),
}

impl Cibles {
    fn len(&self) -> usize {
        match self {
            Self::Lot(l) => l.entrees.len(),
            Self::Chemins(v) => v.len(),
        }
    }

    /// Le nom s'il n'y en a qu'un, sinon le compte.
    fn nom(&self) -> String {
        match self {
            Self::Lot(l) if l.entrees.len() == 1 => {
                l.entrees.iter().map(|e| format!("« {} »", e.nom)).collect()
            }
            Self::Chemins(v) if v.len() == 1 => {
                let noms = v.iter().map(|p| nom(&p.to_string_lossy()));
                noms.map(|n| format!("« {n} »")).collect()
            }
            _ => elements(self.len()),
        }
    }

    fn chemins(self) -> Vec<PathBuf> {
        match self {
            Self::Lot(l) => l.chemins(),
            Self::Chemins(v) => v,
        }
    }
}

fn texte(p: PathBuf) -> Result<String, String> {
    let illisible = |p| {
        format!(
            "Windows ne sait pas écrire ce nom : {}",
            Path::new(&p).display()
        )
    };
    p.into_os_string().into_string().map_err(illisible)
}

fn textes(v: Vec<PathBuf>) -> Result<Vec<String>, String> {
    v.into_iter().map(texte).collect()
}

fn nom(p: &str) -> String {
    let n = Path::new(p).file_name();
    n.map_or_else(|| p.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// Nom du dossier qui contient cet élément. Un chemin entier ne tiendrait pas dans la fenêtre.
fn dossier(p: &str) -> String {
    let d = Path::new(p).parent().unwrap_or(Path::new(p));
    nom(&d.to_string_lossy())
}

/// Ce que Windows dit d'un refus, d'après son `HRESULT`.
fn motif(code: i32) -> String {
    let c = code.cast_unsigned();
    if c >> 16 != 0x8007 {
        return format!("Windows a refusé, code {c:08X}");
    }
    let t = io::Error::from_raw_os_error((c & 0xffff).cast_signed()).to_string();
    t.split(" (os error ").next().unwrap_or_default().to_owned()
}

fn elements(n: usize) -> String {
    match n {
        1 => "1 élément".into(),
        n => format!("{} éléments", milliers(n as u64)),
    }
}

enum Question {
    Conflit {
        source: String,
        finale: String,
        remplacable: bool,
    },
    Echec {
        chemin: String,
        message: String,
        droits: bool,
    },
}

/// Une opération qui n'a pas fini.
struct Cours {
    numero: u64,
    origine: Origine,
    titre: String,
    operation: Option<Operation>,
    /// Dit avant que le programme ait démarré.
    attente: Vec<Consigne>,
    total: (u64, u64),
    avance: (u64, u64),
    pause: bool,
    /// On a demandé l'arrêt : inutile de le redemander.
    arret: bool,
    question: Option<Question>,
    debut: Instant,
    /// Fichiers coupés que cette opération déplace.
    presse: Option<u32>,
    /// Ce que l'historique a donné à défaire, à lui rendre si rien ne commence.
    pris: Option<Fait>,
    /// Un seul geste : rien à passer, pas de question suivante.
    seul: bool,
    /// Ce que le programme de travail met lui-même à la Corbeille.
    jette: Vec<PathBuf>,
}

impl Cours {
    fn dit(&mut self, c: Consigne) {
        match &mut self.operation {
            Some(o) => o.dit(c),
            None => self.attente.push(c),
        }
    }
}

/// Une question que la fenêtre pose d'elle-même.
enum Demande {
    Definitif {
        cibles: Cibles,
        /// La Corbeille n'en a pas voulu.
        refuses: bool,
    },
    Reprise(usize),
    /// Mettre ces éléments à la Corbeille demande des droits.
    Droits(Vec<PathBuf>, Origine),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Repond(u64, Reponse),
    Arrete(u64),
    Pause(u64),
    Efface,
    Renonce,
    Reprend,
    Oublie,
    JetteAvecDroits,
    PourTous,
}

/// Une question telle qu'elle se montre. Le dernier choix est celui d'Échap.
struct Boite {
    titre: String,
    detail: String,
    choix: Vec<(&'static str, Action)>,
    /// Celui d'Entrée. Jamais un choix qui fait perdre quelque chose.
    sur: usize,
    /// La réponse peut valoir pour les questions suivantes.
    repetable: bool,
}

pub(super) struct Ecriture {
    pub(super) atelier: Atelier,
    historique: Historique,
    numeros: u64,
    cours: Vec<Cours>,
    demande: Option<Demande>,
    /// Annulations demandées pendant qu'une autre se fait.
    a_defaire: VecDeque<Origine>,
    /// Choix visé au clavier. Rien : le choix sûr.
    vise: Option<usize>,
    pour_tous: bool,
    /// Numéro du presse-papiers, et les fichiers coupés qu'il porte.
    coupes: Option<(u32, HashSet<PathBuf>)>,
    /// Élément déjà choisi sous la souris : il peut partir en glissant avec les autres.
    pub(super) appui: Option<u32>,
    traine: Option<Lot>,
}

impl Ecriture {
    pub(super) fn new() -> Self {
        Self {
            atelier: Atelier::new(),
            historique: Historique::default(),
            numeros: 0,
            cours: Vec::new(),
            demande: None,
            a_defaire: VecDeque::new(),
            vise: None,
            pour_tous: false,
            coupes: None,
            appui: None,
            traine: None,
        }
    }

    fn un(&mut self, numero: u64) -> Option<&mut Cours> {
        self.cours.iter_mut().find(|c| c.numero == numero)
    }

    fn retire(&mut self, numero: u64) -> Option<Cours> {
        let i = self.cours.iter().position(|c| c.numero == numero)?;
        let c = self.cours.remove(i);
        if c.question.is_some() {
            self.vise = None;
            self.pour_tous = false;
        }
        Some(c)
    }

    pub(super) fn est_coupe(&self, lieu: &Lieu, e: &Entree) -> bool {
        let c = self.coupes.as_ref();
        c.is_some_and(|c| c.1.contains(&chemin(lieu, e)))
    }

    /// La question à montrer, s'il y en a une.
    fn boite(&self) -> Option<Boite> {
        if let Some(d) = &self.demande {
            return Some(match d {
                Demande::Definitif { cibles, refuses } => Boite {
                    titre: format!("Supprimer définitivement {} ?", cibles.nom()),
                    detail: if *refuses {
                        "La Corbeille ne peut pas s'en charger ici, et cela ne pourra pas s'annuler."
                    } else {
                        "Cela ne passera pas par la Corbeille et ne pourra pas s'annuler."
                    }
                    .into(),
                    choix: vec![
                        ("Supprimer définitivement", Action::Efface),
                        ("Annuler", Action::Renonce),
                    ],
                    sur: 1,
                    repetable: false,
                },
                Demande::Reprise(n) => Boite {
                    titre: if *n > 1 {
                        format!("{n} opérations se sont arrêtées avant la fin")
                    } else {
                        "Une opération s'est arrêtée avant la fin".into()
                    },
                    detail: "Aucun fichier n'est perdu. Elle peut se terminer maintenant.".into(),
                    choix: vec![
                        ("Terminer", Action::Reprend),
                        ("Laisser en l'état", Action::Oublie),
                        ("Plus tard", Action::Renonce),
                    ],
                    sur: 2,
                    repetable: false,
                },
                Demande::Droits(v, _) => Boite {
                    titre: format!(
                        "Mettre {} à la Corbeille demande les droits d'administrateur",
                        Cibles::Chemins(v.clone()).nom()
                    ),
                    detail: "Windows demandera votre accord.".into(),
                    choix: vec![
                        (EN_ADMINISTRATEUR, Action::JetteAvecDroits),
                        ("Annuler", Action::Renonce),
                    ],
                    sur: 0,
                    repetable: false,
                },
            });
        }
        let c = self.cours.iter().find(|c| c.question.is_some())?;
        let n = c.numero;
        let arrete = ("Tout arrêter", Action::Arrete(n));
        let passe = ("Passer", Action::Repond(n, Reponse::Passe));
        Some(match c.question.as_ref()? {
            Question::Conflit {
                source,
                finale,
                remplacable,
            } => {
                let mut choix = vec![
                    ("Garder les deux", Action::Repond(n, Reponse::LesDeux)),
                    passe,
                    arrete,
                ];
                if *remplacable {
                    choix.insert(1, ("Remplacer", Action::Repond(n, Reponse::Remplace)));
                }
                Boite {
                    titre: format!("« {} » existe déjà à l'arrivée", nom(finale)),
                    detail: format!("De « {} » vers « {} »", dossier(source), dossier(finale)),
                    choix,
                    sur: 0,
                    repetable: true,
                }
            }
            Question::Echec {
                chemin,
                message,
                droits,
            } => {
                let mut choix = vec![("Réessayer", Action::Repond(n, Reponse::Reessaie))];
                if c.seul {
                    choix.push(("Annuler", Action::Arrete(n)));
                } else {
                    choix.extend([passe, arrete]);
                }
                if *droits {
                    choix.insert(0, (EN_ADMINISTRATEUR, Action::Repond(n, Reponse::Cede)));
                }
                Boite {
                    titre: format!("« {} » : {message}", nom(chemin)),
                    detail: chemin.clone(),
                    choix,
                    sur: 0,
                    repetable: !c.seul,
                }
            }
        })
    }
}

/// Ce que la souris emporte.
pub(super) struct Traine {
    id: u32,
    source: WeakEntity<Fenetre>,
}

/// L'étiquette qui suit la souris.
struct Etiquette(String, Point<Pixels>);

impl Render for Etiquette {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        // L'élément entier est large : l'étiquette se tient près de la souris.
        div().pl(self.1.x + px(14.0)).pt(self.1.y + px(10.0)).child(
            div()
                .px_3()
                .py_1()
                .max_w(px(260.0))
                .truncate()
                .rounded(px(8.0))
                .bg(theme::fond())
                .border_1()
                .border_color(theme::actif())
                .font_family(theme::TEXTE)
                .text_size(px(12.0))
                .text_color(theme::clair())
                .child(self.0.clone()),
        )
    }
}

impl Fenetre {
    /// Une coupure a pu laisser une opération au milieu. Celles qui vivent encore sont ignorées.
    pub(super) fn cherche_les_coupees(&self) {
        let j = self.ecriture.atelier.journaux.clone();
        ailleurs(&self.envoi, move || {
            let n = outreverre_ops::interrompues(&j).map_or(0, |v| v.len());
            (n > 0).then_some(Nouvelle::Ecrit(Ecrit::Coupees(n)))
        });
    }

    /// Les éléments choisis, ou une explication au pied de la fenêtre.
    fn choisis(&mut self) -> Option<Lot> {
        let lieu = self.o.lieux.actuel().clone();
        let entrees: Vec<_> = self.entrees_choisies().cloned().collect();
        if entrees.is_empty() {
            return None;
        }
        if !entrees.iter().all(|e| a_un_chemin(&lieu, e)) {
            self.o.message = Some("Cet élément n'est pas un fichier du disque".into());
            return None;
        }
        Some(Lot { lieu, entrees })
    }

    fn entrees_choisies(&self) -> impl Iterator<Item = &Arc<Entree>> {
        let l = &self.o.vue.liste;
        (0..l.len())
            .filter(|&r| l.id(r).is_some_and(|id| self.o.selection.contient(id)))
            .filter_map(|r| l.entree(r))
    }

    /// Tout ce qui est choisi est un fichier ou un dossier du disque.
    pub(super) fn selection_sur_disque(&self) -> bool {
        let lieu = self.o.lieux.actuel();
        self.entrees_choisies().all(|e| a_un_chemin(lieu, e))
    }

    /// Un chemin par ligne, entre guillemets, comme l'Explorateur.
    pub(super) fn chemins_en_texte(&self) -> String {
        let lieu = self.o.lieux.actuel();
        let v: Vec<_> = self
            .entrees_choisies()
            .map(|e| format!("\"{}\"", chemin(lieu, e).display()))
            .collect();
        v.join("\r\n")
    }

    pub(super) fn peut_defaire(&self, o: Origine) -> bool {
        self.ecriture.historique.peut(o)
    }

    /// Le dossier montré, s'il peut recevoir des fichiers.
    fn ici(&mut self) -> Option<PathBuf> {
        if let Lieu::Dossier(p) = self.o.lieux.actuel() {
            return Some(p.clone());
        }
        self.o.message = Some("Ce lieu ne peut pas recevoir de fichiers".into());
        None
    }

    fn commence(
        &mut self,
        titre: String,
        origine: Origine,
        pris: Option<Fait>,
        cx: &mut Context<'_, Self>,
    ) -> u64 {
        self.o.message = None;
        let e = &mut self.ecriture;
        e.numeros += 1;
        e.cours.push(Cours {
            numero: e.numeros,
            origine,
            titre,
            operation: None,
            attente: Vec::new(),
            total: (0, 0),
            avance: (0, 0),
            pause: false,
            arret: false,
            question: None,
            debut: Instant::now(),
            presse: None,
            pris,
            seul: false,
            jette: Vec::new(),
        });
        // Une opération muette doit quand même se montrer si elle dure.
        cx.spawn(async move |f, cx| {
            let t = DISCRET + Duration::from_millis(20);
            cx.background_executor().timer(t).await;
            let _ = f.update(cx, |f, cx| {
                if !f.ecriture.cours.is_empty() {
                    cx.notify();
                }
            });
        })
        .detach();
        e.numeros
    }

    /// Lance le travail que `prepare` décrit, hors du fil d'interface. Rien à faire : `None`.
    fn travaille(
        &self,
        n: u64,
        prepare: impl FnOnce() -> Result<Option<Travail>, String> + Send + 'static,
    ) {
        let (a, envoi) = (self.ecriture.atelier.clone(), self.envoi.clone());
        ailleurs(&self.envoi, move || {
            let t = match prepare() {
                Ok(Some(t)) => t,
                Ok(None) => {
                    return Some(Nouvelle::Ecrit(Ecrit::Suite(n, Suite::Fin(Fin::default()))));
                }
                Err(m) => return Some(Nouvelle::Ecrit(Ecrit::Rate(n, m))),
            };
            let o = Operation::lance(&a.travail, &a.journaux, &t, move |s| {
                let _ = envoi.send_blocking(Nouvelle::Ecrit(Ecrit::Suite(n, s)));
            });
            Some(Nouvelle::Ecrit(match o {
                Ok(o) => Ecrit::Lancee(n, o),
                Err(e) => Ecrit::Rate(
                    n,
                    format!("Le programme qui écrit sur le disque n'a pas démarré : {e}"),
                ),
            }))
        });
    }

    // Presse-papiers

    pub(super) fn copie(&mut self, coupe: bool) {
        let Some(lot) = self.choisis() else { return };
        self.o.message = None;
        ailleurs(&self.envoi, move || {
            let v = lot.chemins();
            let r = presse::depose(&v, coupe);
            Some(Nouvelle::Ecrit(Ecrit::Pose(
                r.map(|n| (n, v, coupe)).map_err(|e| e.message()),
            )))
        });
    }

    pub(super) fn colle(&mut self) {
        let Some(vers) = self.ici() else { return };
        ailleurs(&self.envoi, move || {
            let r = presse::lit().map_err(|e| e.message());
            Some(Nouvelle::Ecrit(Ecrit::Presse(r, vers)))
        });
    }

    pub(super) fn colle_ceci(&mut self, f: Fichiers, vers: PathBuf, cx: &mut Context<'_, Self>) {
        let numero = f.coupe.then_some(f.numero);
        self.transporte(Cibles::Chemins(f.chemins), vers, f.coupe, numero, cx);
    }

    /// Les fichiers coupés ont-ils encore le presse-papiers ?
    pub(super) fn verifie_la_coupe(&self) {
        if let Some((n, _)) = self.ecriture.coupes {
            ailleurs(&self.envoi, move || {
                let f = presse::lit().ok()?;
                f.is_none_or(|f| f.numero != n || !f.coupe)
                    .then_some(Nouvelle::Ecrit(Ecrit::PresseChangee))
            });
        }
    }

    // Opérations

    fn transporte(
        &mut self,
        cibles: Cibles,
        vers: PathBuf,
        deplace: bool,
        presse: Option<u32>,
        cx: &mut Context<'_, Self>,
    ) {
        let titre = format!(
            "{} de {} vers « {} »",
            if deplace { "Déplacement" } else { "Copie" },
            elements(cibles.len()),
            Lieu::Dossier(vers.clone()).nom(),
        );
        let n = self.commence(titre, Origine::Neuve, None, cx);
        if let Some(c) = self.ecriture.un(n) {
            c.presse = presse;
        }
        self.travaille(n, move || {
            let mut v = cibles.chemins();
            // Lâcher plusieurs éléments sur l'un d'eux est un geste manqué.
            if v.contains(&vers) {
                return if v.len() > 1 {
                    Ok(None)
                } else {
                    Err("Un dossier ne peut pas aller dans lui-même".into())
                };
            }
            if deplace {
                v.retain(|p| p.parent() != Some(&vers));
            }
            if v.is_empty() {
                return Ok(None);
            }
            let (sources, vers) = (textes(v)?, texte(vers)?);
            Ok(Some(if deplace {
                Travail::Deplace { sources, vers }
            } else {
                Travail::Copie { sources, vers }
            }))
        });
    }

    fn d_un_seul_geste(&mut self, n: u64) {
        if let Some(c) = self.ecriture.un(n) {
            c.seul = true;
        }
    }

    pub(super) fn cree_un_dossier(&mut self, cx: &mut Context<'_, Self>) {
        let Some(ici) = self.ici() else { return };
        let n = self.commence("Nouveau dossier".into(), Origine::Neuve, None, cx);
        self.d_un_seul_geste(n);
        self.travaille(n, move || {
            Ok(Some(Travail::CreeDossier {
                parent: texte(ici)?,
                nom: "Nouveau dossier".into(),
            }))
        });
    }

    /// Ouvre le champ du nom sur l'élément actif.
    pub(super) fn edite_le_nom(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(rang) = self.o.rang_actif() else {
            return;
        };
        let l = &self.o.vue.liste;
        let (Some(id), Some(e)) = (l.id(rang), l.entree(rang).cloned()) else {
            return;
        };
        if !a_un_chemin(self.o.lieux.actuel(), &e) {
            self.o.message = Some("Cet élément ne se renomme pas ici".into());
            return;
        }
        self.o.message = None;
        self.o.selection.seul(l, rang);
        self.o.defile_a(rang, ScrollStrategy::Nearest);
        self.mode = Mode::Nom(id);
        // L'extension reste hors de la sélection, comme dans l'Explorateur.
        let point = e.nom.rfind('.').filter(|&i| i > 0 && !e.est_dossier());
        let choisi = point.unwrap_or(e.nom.len());
        self.saisie.update(cx, |s, cx| {
            s.remplit(e.nom.to_string(), choisi, cx);
            window.focus(&s.focus, cx);
        });
    }

    /// Donne le nom tapé. Rend faux s'il ne convient pas : le message dit pourquoi.
    pub(super) fn donne_le_nom(&mut self, id: u32, nom: &str, cx: &mut Context<'_, Self>) -> bool {
        let l = &self.o.vue.liste;
        // L'élément a pu disparaître pendant la saisie.
        let Some(e) = l.rang(id).and_then(|r| l.entree(r)).cloned() else {
            return true;
        };
        let nom = nom.trim().to_owned();
        if *e.nom == *nom {
            return true;
        }
        if let Err(m) = outreverre_ops::verifie(&nom) {
            self.o.message = Some(m.into());
            return false;
        }
        let p = chemin(self.o.lieux.actuel(), &e);
        let titre = format!("« {} » devient « {nom} »", e.nom);
        let n = self.commence(titre, Origine::Neuve, None, cx);
        self.d_un_seul_geste(n);
        self.travaille(n, move || {
            Ok(Some(Travail::Renomme(vec![(texte(p)?, nom)])))
        });
        true
    }

    /// Un clic ailleurs valide le nom, comme dans l'Explorateur.
    pub(super) fn quitte_le_nom(&mut self, cx: &mut Context<'_, Self>) {
        if let Mode::Nom(id) = self.mode {
            let nom = self.saisie.read(cx).texte().to_owned();
            self.donne_le_nom(id, &nom, cx);
            self.mode = Mode::Liste;
        }
    }

    pub(super) fn supprime(&mut self, definitif: bool, cx: &mut Context<'_, Self>) {
        let Some(lot) = self.choisis() else { return };
        if definitif {
            self.demande(Demande::Definitif {
                cibles: Cibles::Lot(lot),
                refuses: false,
            });
        } else {
            self.jette(Cibles::Lot(lot), Origine::Neuve, None, cx);
        }
    }

    fn demande(&mut self, d: Demande) {
        self.ecriture.demande = Some(d);
        self.ecriture.vise = None;
        self.ecriture.pour_tous = false;
    }

    fn jette(
        &mut self,
        cibles: Cibles,
        origine: Origine,
        pris: Option<Fait>,
        cx: &mut Context<'_, Self>,
    ) {
        let titre = format!("{} à la Corbeille", elements(cibles.len()));
        let n = self.commence(titre, origine, pris, cx);
        let hote = self.ecriture.atelier.hote.clone();
        ailleurs(&self.envoi, move || {
            let v = cibles.chemins();
            let r = hote::jette(&hote, &v);
            Some(Nouvelle::Ecrit(Ecrit::Jetes(n, v, r)))
        });
    }

    /// Annule ou rétablit la dernière chose faite.
    pub(super) fn defait(&mut self, origine: Origine, cx: &mut Context<'_, Self>) {
        if !self.ecriture.cours.is_empty() {
            // Dans l'ordre : la suivante peut dépendre de celle qui se défait.
            if self
                .ecriture
                .cours
                .iter()
                .all(|c| c.origine != Origine::Neuve)
            {
                self.ecriture.a_defaire.push_back(origine);
            } else {
                self.o.message = Some("Attendez la fin de l'opération en cours".into());
            }
            return;
        }
        let Some(fait) = self.ecriture.historique.prends(origine) else {
            self.ecriture.a_defaire.clear();
            return;
        };
        let titre = match origine {
            Origine::Retablissement => "Rétablissement",
            _ => "Annulation",
        };
        match fait.clone() {
            Fait::Operation(id) => {
                let n = self.commence(titre.into(), origine, Some(fait), cx);
                self.travaille(n, move || Ok(Some(Travail::Annule(id))));
            }
            Fait::Crees(v) => self.jette(Cibles::Chemins(v), origine, Some(fait), cx),
            Fait::Jetes(v) => {
                let n = self.commence(titre.into(), origine, None, cx);
                ailleurs(&self.envoi, move || {
                    let (mut rendus, mut restes, mut message) = (Vec::new(), Vec::new(), None);
                    for (avant, ou) in v {
                        match outreverre_ops::restaure(&ou, &avant) {
                            Ok(()) => rendus.push(avant),
                            Err(e) => {
                                let code = e.raw_os_error();
                                let m = code.map_or_else(
                                    || "sa place est prise, ou il n'est plus là".into(),
                                    |c| motif((0x8007_0000 | c.cast_unsigned()).cast_signed()),
                                );
                                message = Some(format!(
                                    "« {} » reste dans la Corbeille : {m}",
                                    nom(&avant.to_string_lossy())
                                ));
                                restes.push((avant, ou));
                            }
                        }
                    }
                    Some(Nouvelle::Ecrit(Ecrit::Rendus(n, rendus, restes, message)))
                });
            }
        }
    }

    // Nouvelles

    pub(super) fn apprend_d_ecrire(
        &mut self,
        e: Ecrit,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match e {
            Ecrit::Lancee(n, mut o) => {
                // Finie avant d'avoir été annoncée : il n'y a plus rien à lui dire.
                if let Some(c) = self.ecriture.un(n) {
                    c.attente.drain(..).for_each(|x| o.dit(x));
                    c.operation = Some(o);
                }
            }
            Ecrit::Suite(n, s) => self.suit(n, s, window, cx),
            Ecrit::Rate(n, m) => {
                if let Some(c) = self.ecriture.retire(n)
                    && let Some(f) = c.pris
                {
                    self.ecriture.historique.rends(c.origine, f);
                }
                self.ecriture.a_defaire.clear();
                self.o.message = Some(m);
            }
            Ecrit::Pose(Ok((n, v, coupe))) => {
                self.ecriture.coupes = coupe.then(|| (n, v.into_iter().collect()));
            }
            Ecrit::Presse(Ok(Some(f)), vers) => self.colle_ceci(f, vers, cx),
            Ecrit::Presse(Ok(None), _) => {
                self.o.message = Some("Aucun fichier à coller".into());
            }
            Ecrit::Pose(Err(m)) | Ecrit::Presse(Err(m), _) => {
                self.o.message = Some(format!("Le presse-papiers ne répond pas : {m}"));
            }
            Ecrit::GlisseRate(m) => {
                self.o.message = Some(format!("Windows n'a pas pu glisser ces fichiers : {m}"));
            }
            Ecrit::PresseChangee => self.ecriture.coupes = None,
            Ecrit::Jetes(n, v, r) => self.apprend_les_jetes(n, v, r, false),
            Ecrit::Rendus(n, rendus, restes, message) => {
                let Some(c) = self.ecriture.retire(n) else {
                    return;
                };
                let h = &mut self.ecriture.historique;
                if !restes.is_empty() {
                    h.rends(c.origine, Fait::Jetes(restes));
                }
                if !rendus.is_empty() {
                    h.range(c.origine, Fait::Crees(rendus));
                }
                if message.is_some() {
                    self.ecriture.a_defaire.clear();
                }
                self.o.message = message;
            }
            Ecrit::Coupees(n) => {
                if self.ecriture.demande.is_none() {
                    self.demande(Demande::Reprise(n));
                }
            }
        }
        if self.ecriture.cours.is_empty()
            && let Some(o) = self.ecriture.a_defaire.pop_front()
        {
            self.defait(o, cx);
        }
    }

    fn suit(&mut self, n: u64, s: Suite, window: &mut Window, cx: &mut Context<'_, Self>) {
        match s {
            Suite::Total { octets, elements } => {
                if let Some(c) = self.ecriture.un(n) {
                    c.total = (octets, elements);
                }
            }
            Suite::Avance { octets, elements } => {
                if let Some(c) = self.ecriture.un(n) {
                    c.avance = (octets, elements);
                }
            }
            Suite::Conflit {
                source,
                finale,
                remplacable,
            } => self.pose(
                n,
                Question::Conflit {
                    source,
                    finale,
                    remplacable,
                },
            ),
            Suite::Echec {
                chemin,
                message,
                droits,
            } => self.pose(
                n,
                Question::Echec {
                    chemin,
                    message,
                    droits,
                },
            ),
            Suite::Fin(f) => self.finit(n, f, window, cx),
            Suite::Cede(t) => self.eleve(n, t, window),
            Suite::Jetes(r) => {
                let c = self.ecriture.un(n);
                let v = c.map(|c| std::mem::take(&mut c.jette));
                self.apprend_les_jetes(n, v.unwrap_or_default(), Ok(r), true);
            }
            Suite::Refus(m) => {
                // Une annulation refusée le serait encore : elle ne revient pas dans l'historique.
                self.ecriture.retire(n);
                self.ecriture.a_defaire.clear();
                self.o.message = Some(m);
            }
        }
    }

    /// Confie ce travail au même programme, avec les droits d'administrateur, pour lui seul.
    fn eleve(&mut self, n: u64, t: Travail, window: &Window) {
        if let Some(c) = self.ecriture.un(n) {
            c.operation = None;
        }
        let (a, envoi) = (self.ecriture.atelier.clone(), self.envoi.clone());
        let ou = crate::verre::poignee(window);
        ailleurs(&self.envoi, move || {
            let suit = move |s| {
                let _ = envoi.send_blocking(Nouvelle::Ecrit(Ecrit::Suite(n, s)));
            };
            let oui = a.accord == Accord::Demande;
            let o = match a.accord {
                #[cfg(test)]
                Accord::Refuse => Err(io::Error::from_raw_os_error(1223)),
                _ => Operation::lance_eleve(&a.travail, &a.journaux, &t, oui, ou, suit.clone()),
            };
            let e = match o {
                Ok(o) => return Some(Nouvelle::Ecrit(Ecrit::Lancee(n, o))),
                Err(e) => e,
            };
            if matches!(t, Travail::Jette(_)) {
                return Some(Nouvelle::Ecrit(Ecrit::Rate(
                    n,
                    if eleve::renonce(&e) {
                        "Sans les droits d'administrateur, rien n'a été jeté".into()
                    } else {
                        format!("Windows n'a pas pu donner les droits d'administrateur : {e}")
                    },
                )));
            }
            // Accord refusé : la question revient, pour passer l'élément ou tout arrêter.
            let o = Operation::lance(&a.travail, &a.journaux, &t, suit);
            Some(Nouvelle::Ecrit(match o {
                Ok(o) => Ecrit::Lancee(n, o),
                Err(e) => Ecrit::Rate(
                    n,
                    format!("Le programme qui écrit sur le disque n'a pas démarré : {e}"),
                ),
            }))
        });
    }

    fn pose(&mut self, n: u64, q: Question) {
        let occupee = self.ecriture.boite().is_some();
        if let Some(c) = self.ecriture.un(n) {
            // L'arrêt est déjà demandé : cette question l'a croisé, et il y répond.
            if c.arret {
                return;
            }
            c.question = Some(q);
        }
        if !occupee {
            self.ecriture.vise = None;
            self.ecriture.pour_tous = false;
        }
    }

    fn finit(&mut self, n: u64, f: Fin, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(c) = self.ecriture.retire(n) else {
            return;
        };
        if f.remplaces > 0 {
            self.o.message = Some(format!(
                "{} remplacé(s) par cette copie : leur ancien contenu ne peut pas revenir",
                elements(f.remplaces as usize)
            ));
        }
        if !f.a_jeter.is_empty() {
            let m = self.o.message.take();
            let v = f.a_jeter.into_iter().map(Into::into).collect();
            self.jette(Cibles::Chemins(v), c.origine, None, cx);
            self.o.message = m;
            return;
        }
        if let Some(fait) = a_retenir(&f) {
            self.ecriture.historique.range(c.origine, fait);
        }
        if let Some(numero) = c.presse.filter(|_| f.faits > 0) {
            self.ecriture.coupes = None;
            ailleurs(&self.envoi, move || {
                presse::oublie(numero);
                None
            });
        }
        if f.passes > 0 || f.echecs > 0 || f.arretee {
            let mut t = if f.arretee {
                "Arrêté".to_owned()
            } else {
                "Terminé".to_owned()
            };
            for (n, quoi) in [(f.passes, "de côté"), (f.echecs, "en échec")] {
                if n > 0 {
                    t = format!("{t}, {} {quoi}", elements(n as usize));
                }
            }
            self.o.message = Some(t);
        }
        if c.origine == Origine::Neuve
            && let Some(p) = f.crees.first().map(Path::new)
            && matches!(self.o.lieux.actuel(), Lieu::Dossier(d) if p.parent() == Some(d))
        {
            self.o.cree = Some((nom(&p.to_string_lossy()), Instant::now()));
            self.nomme_le_cree(window, cx);
        }
    }

    /// Choisit l'élément créé dès qu'il est dans la liste, et propose de le nommer.
    pub(super) fn nomme_le_cree(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((nom, depuis)) = &self.o.cree else {
            return;
        };
        let l = &self.o.vue.liste;
        let rang = (0..l.len()).find(|&i| l.entree(i).is_some_and(|e| *e.nom == **nom));
        if let Some(r) = rang {
            self.o.cree = None;
            self.o.selection.seul(l, r);
            self.o.defile_a(r, ScrollStrategy::Nearest);
            // On a pu commencer à écrire ailleurs.
            if self.mode == Mode::Liste {
                self.edite_le_nom(window, cx);
            }
        } else if depuis.elapsed() > PATIENCE {
            self.o.cree = None;
        }
    }

    /// `eleve` : ce sort est celui que donnent les droits d'administrateur.
    fn apprend_les_jetes(
        &mut self,
        n: u64,
        v: Vec<PathBuf>,
        r: Result<Vec<Jete>, String>,
        eleve: bool,
    ) {
        let Some(c) = self.ecriture.retire(n) else {
            return;
        };
        let r = match r {
            Ok(r) => r,
            Err(m) => {
                if let Some(f) = c.pris {
                    self.ecriture.historique.rends(c.origine, f);
                }
                self.ecriture.a_defaire.clear();
                self.o.message = Some(m);
                return;
            }
        };
        let (mut partis, mut refuses, mut rates) = (Vec::new(), Vec::new(), Vec::new());
        for (p, j) in v.into_iter().zip(r) {
            match j {
                Jete::Corbeille(ou) => partis.push((p, ou.into())),
                Jete::SansCorbeille => refuses.push(p),
                Jete::Erreur(code) => rates.push((p, code)),
            }
        }
        if !partis.is_empty() {
            self.ecriture
                .historique
                .range(c.origine, Fait::Jetes(partis));
        }
        // Une seule question à la fois : celle d'une suppression définitive passe avant.
        if !eleve && refuses.is_empty() && self.ecriture.demande.is_none() {
            let (droits, autres): (Vec<_>, Vec<_>) = rates
                .into_iter()
                .partition(|(_, code)| hote::faute_de_droits(*code));
            rates = autres;
            if !droits.is_empty() {
                let v = droits.into_iter().map(|d| d.0).collect();
                self.demande(Demande::Droits(v, c.origine));
            }
        }
        if let Some((p, code)) = rates.first() {
            let autres = match rates.len() {
                1 => String::new(),
                n => format!(", et {} de plus", elements(n - 1)),
            };
            self.o.message = Some(format!(
                "« {} » n'est pas parti{autres} : {}",
                nom(&p.to_string_lossy()),
                motif(*code)
            ));
        }
        if !refuses.is_empty() {
            self.demande(Demande::Definitif {
                cibles: Cibles::Chemins(refuses),
                refuses: true,
            });
        }
    }

    // Réponses

    fn agit(&mut self, a: Action, window: &Window, cx: &mut Context<'_, Self>) {
        let tous = self.ecriture.pour_tous;
        match a {
            Action::PourTous => {
                self.ecriture.pour_tous = !tous;
                return;
            }
            Action::Pause(n) => {
                if let Some(c) = self.ecriture.un(n) {
                    c.pause = !c.pause;
                    let p = c.pause;
                    c.dit(Consigne::Pause(p));
                }
                return;
            }
            Action::Arrete(n) => {
                if let Some(c) = self.ecriture.un(n) {
                    c.question = None;
                    c.arret = true;
                    c.dit(Consigne::Arrete);
                }
            }
            Action::Repond(n, choix) => {
                if let Some(c) = self.ecriture.un(n) {
                    c.question = None;
                    c.dit(Consigne::Reponse {
                        choix,
                        pour_tous: tous,
                    });
                }
            }
            Action::Renonce => self.ecriture.demande = None,
            Action::Efface => {
                if let Some(Demande::Definitif { cibles, .. }) = self.ecriture.demande.take() {
                    let titre = format!("Suppression de {}", elements(cibles.len()));
                    let n = self.commence(titre, Origine::Neuve, None, cx);
                    self.travaille(n, move || {
                        Ok(Some(Travail::Supprime(textes(cibles.chemins())?)))
                    });
                }
            }
            Action::JetteAvecDroits => {
                if let Some(Demande::Droits(v, origine)) = self.ecriture.demande.take() {
                    let titre = format!("{} à la Corbeille", elements(v.len()));
                    let n = self.commence(titre, origine, None, cx);
                    match textes(v.clone()) {
                        Ok(t) => {
                            if let Some(c) = self.ecriture.un(n) {
                                c.jette = v;
                            }
                            self.eleve(n, Travail::Jette(t), window);
                        }
                        Err(m) => {
                            self.ecriture.retire(n);
                            self.o.message = Some(m);
                        }
                    }
                }
            }
            Action::Reprend | Action::Oublie => {
                self.ecriture.demande = None;
                let n = self.commence("Reprise".into(), Origine::Neuve, None, cx);
                let t = match a {
                    Action::Reprend => Travail::Reprend,
                    _ => Travail::Oublie,
                };
                self.travaille(n, move || Ok(Some(t)));
            }
        }
        self.ecriture.vise = None;
        self.ecriture.pour_tous = false;
    }

    /// Répond à la question montrée. Rend faux si la touche ne la concerne pas.
    fn touche_question(
        &mut self,
        e: &KeyDownEvent,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let m = e.keystroke.modifiers;
        let Some(b) = self.ecriture.boite().filter(|_| !m.control && !m.alt) else {
            return false;
        };
        let n = b.choix.len() + usize::from(b.repetable);
        let ici = self.ecriture.vise.unwrap_or(b.sur);
        match e.keystroke.key.as_str() {
            "tab" if m.shift => self.ecriture.vise = Some((ici + n - 1) % n),
            "left" => self.ecriture.vise = Some((ici + n - 1) % n),
            "tab" | "right" => self.ecriture.vise = Some((ici + 1) % n),
            // Une touche tenue ne doit pas répondre à la question qui vient d'apparaître.
            "enter" | "space" if e.is_held => {}
            "enter" | "space" => {
                let a = b.choix.get(ici).map_or(Action::PourTous, |c| c.1);
                self.agit(a, window, cx);
            }
            "escape" => {
                if let Some(c) = b.choix.last() {
                    self.agit(c.1, window, cx);
                }
            }
            _ => return false,
        }
        true
    }

    /// Touches qui écrivent sur le disque, quand la liste a le clavier. Rend vrai si c'en est une.
    pub(super) fn touche_ecriture(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if self.touche_question(e, window, cx) {
            return true;
        }
        let m = e.keystroke.modifiers;
        if m.alt || m.platform {
            return false;
        }
        match (e.keystroke.key.as_str(), m.control, m.shift) {
            // Tenue, chacune de ces touches recommencerait.
            ("c" | "x" | "v" | "delete", ..)
                if e.is_held && (m.control || e.keystroke.key == "delete") => {}
            ("c", true, false) => self.copie(false),
            ("x", true, false) => self.copie(true),
            ("v", true, false) => self.colle(),
            ("z", true, false) => self.defait(Origine::Annulation, cx),
            ("y", true, false) | ("z", true, true) => self.defait(Origine::Retablissement, cx),
            ("n", true, true) => self.cree_un_dossier(cx),
            ("f2", false, false) => self.edite_le_nom(window, cx),
            ("delete", false, definitif) => self.supprime(definitif, cx),
            _ => return false,
        }
        true
    }

    // Glisser

    /// Laisse prendre cet élément, et y déposer si c'est un dossier.
    pub(super) fn glissant(
        &self,
        d: Stateful<Div>,
        id: u32,
        e: &Entree,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        if !a_un_chemin(self.o.lieux.actuel(), e) {
            return d;
        }
        let source = cx.weak_entity();
        let d = d.on_drag(Traine { id, source }, |t: &Traine, prise, _, cx| {
            let lot = t.source.update(cx, |f, _| {
                f.ecriture.appui = None;
                f.ecriture.traine = f.choisis();
                f.ecriture.traine.clone()
            });
            let texte = match lot.ok().flatten() {
                Some(l) => match l.entrees.as_slice() {
                    [e] => e.nom.to_string(),
                    v => elements(v.len()),
                },
                None => String::new(),
            };
            cx.new(|_| Etiquette(texte, prise))
        });
        if !e.est_dossier() {
            return d;
        }
        d.can_drop(move |t, _, _| t.downcast_ref::<Traine>().is_none_or(|t| t.id != id))
            .drag_over::<Traine>(|s, _, _, _| s.bg(theme::choisi()))
            .on_drop(cx.listener(move |f, t: &Traine, window, cx| {
                let cible = f.o.vue.liste.rang(id).and_then(|r| f.cible(r));
                if let Some(Cible::Lieu(l)) = cible {
                    f.recueille(t, &l, window, cx);
                }
            }))
            .drag_over::<ExternalPaths>(|s, _, _, _| s.bg(theme::choisi()))
            .on_drop(cx.listener(move |f, p: &ExternalPaths, window, cx| {
                let cible = f.o.vue.liste.rang(id).and_then(|r| f.cible(r));
                if let Some(Cible::Lieu(l)) = cible {
                    f.recueille_du_dehors(p, &l, window, cx);
                }
            }))
    }

    /// Un lieu hors de la liste où l'on peut déposer.
    pub(super) fn accueille(
        d: Stateful<Div>,
        l: Lieu,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        if !matches!(l, Lieu::Dossier(_)) {
            return d;
        }
        let meme = l.clone();
        d.drag_over::<Traine>(|s, _, _, _| s.bg(theme::choisi()))
            .on_drop(cx.listener(move |f, t: &Traine, window, cx| f.recueille(t, &l, window, cx)))
            .drag_over::<ExternalPaths>(|s, _, _, _| s.bg(theme::choisi()))
            .on_drop(cx.listener(move |f, p: &ExternalPaths, window, cx| {
                f.recueille_du_dehors(p, &meme, window, cx);
            }))
    }

    /// Reçoit des fichiers d'un autre programme. Son curseur annonce toujours une copie : on copie,
    /// et seule Maj déplace.
    pub(super) fn recueille_du_dehors(
        &mut self,
        p: &ExternalPaths,
        vers: &Lieu,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Lieu::Dossier(vers) = vers else {
            self.o.message = Some("Ce lieu ne peut pas recevoir de fichiers".into());
            return cx.notify();
        };
        // Un chemin relatif ne dit pas de quel dossier il part.
        let v: Vec<_> = p
            .paths()
            .iter()
            .filter(|p| p.is_absolute())
            .cloned()
            .collect();
        if v.is_empty() {
            return;
        }
        window.focus(&self.focus, cx);
        self.transporte(Cibles::Chemins(v), vers.clone(), glisser::maj(), None, cx);
        cx.notify();
    }

    /// Hors de la fenêtre, ou sur une autre qui la couvre, le geste passe à Windows.
    pub(super) fn sort_peut_etre(
        &mut self,
        e: &DragMoveEvent<Traine>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if e.event.pressed_button != Some(MouseButton::Left)
            || !crate::verre::poignee(window).is_some_and(glisser::sur_une_autre)
        {
            return;
        }
        let Some(lot) = self.ecriture.traine.take() else {
            return;
        };
        cx.stop_active_drag(window);
        let fil = glisser::ce_fil();
        ailleurs(&self.envoi, move || {
            let r = glisser::emporte(&lot.chemins(), fil);
            r.err()
                .map(|e| Nouvelle::Ecrit(Ecrit::GlisseRate(e.message())))
        });
        cx.notify();
    }

    /// Reçoit ce que la souris lâche. Ctrl copie, Maj déplace ; sinon, même disque : on déplace.
    pub(super) fn recueille(
        &mut self,
        t: &Traine,
        vers: &Lieu,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let lot = if t.source == cx.weak_entity() {
            self.ecriture.traine.take()
        } else {
            let autre = t.source.update(cx, |f, _| f.ecriture.traine.take());
            autre.ok().flatten()
        };
        let (Some(lot), Lieu::Dossier(vers)) = (lot, vers) else {
            return;
        };
        let Some(premier) = lot.entrees.first().map(|e| chemin(&lot.lieu, e)) else {
            return;
        };
        let m = window.modifiers();
        let deplace = !m.control && (m.shift || presse::deplace_par_defaut(&premier, vers));
        window.focus(&self.focus, cx);
        self.transporte(Cibles::Lot(lot), vers.clone(), deplace, None, cx);
        cx.notify();
    }

    // Dessin

    /// Questions et avancement, sous la liste : rien ne la recouvre.
    pub(super) fn cartes(&self, cx: &mut Context<'_, Self>) -> Vec<AnyElement> {
        let boite = self.ecriture.boite();
        let mut v: Vec<_> = self
            .ecriture
            .cours
            .iter()
            .filter(|c| c.question.is_none() && (c.pause || c.debut.elapsed() > DISCRET))
            .map(|c| Self::avancement(c, cx).into_any_element())
            .collect();
        v.extend(boite.map(|b| self.question(b, cx).into_any_element()));
        v
    }

    fn carte() -> Div {
        div()
            .flex_none()
            .mb_1()
            .px_4()
            .py_3()
            .rounded(px(12.0))
            .bg(theme::courant())
    }

    fn touche_de_carte(
        id: impl Into<gpui::ElementId>,
        texte: &'static str,
        vise: bool,
        a: Action,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .aria_label(texte)
            .flex_none()
            .px_3()
            .py(px(5.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(if vise {
                theme::lumiere()
            } else {
                theme::trait_fin()
            })
            .hover(|s| s.bg(theme::survol()))
            .when(vise, |d| d.bg(theme::choisi()))
            .child(texte)
            .on_click(cx.listener(move |f, _, window, cx| {
                f.agit(a, window, cx);
                window.focus(&f.focus, cx);
                cx.notify();
            }))
    }

    fn question(&self, b: Boite, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let vise = self.ecriture.vise.unwrap_or(b.sur);
        let n = b.choix.len();
        let tous = self.ecriture.pour_tous;
        Self::carte()
            .flex()
            .flex_col()
            .gap_2()
            .child(theme::gras(div()).truncate().child(b.titre))
            .child(
                div()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(theme::doux())
                    .child(b.detail),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .children(b.choix.into_iter().enumerate().map(|(i, (t, a))| {
                        Self::touche_de_carte(("choix", i), t, i == vise, a, cx)
                    }))
                    .when(b.repetable, |d| {
                        let t = if tous {
                            "✓ Pour toutes les suivantes"
                        } else {
                            "Pour toutes les suivantes"
                        };
                        d.child(
                            Self::touche_de_carte("pour-tous", t, vise == n, Action::PourTous, cx)
                                .when(!tous, |d| d.text_color(theme::doux())),
                        )
                    }),
            )
    }

    fn avancement(c: &Cours, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let (octets, faits) = c.avance;
        let part = |a: u64, b: u64| if b > 0 { a as f32 / b as f32 } else { 0.0 };
        // Un déplacement sur le même disque ne copie aucun octet.
        let fraction = part(octets, c.total.0).max(part(faits, c.total.1)).min(1.0);
        let detail = match (octets > 0, c.total) {
            _ if c.arret => "Arrêt en cours…".into(),
            _ if c.pause => "En pause".into(),
            (true, (t, _)) if t >= octets => {
                format!("{} sur {}", taille_lisible(octets), taille_lisible(t))
            }
            (true, _) => taille_lisible(octets),
            (_, (_, n)) if n > 0 => format!("{} sur {}", milliers(faits), elements(n as usize)),
            _ => "En cours…".into(),
        };
        let n = c.numero;
        // Seul le programme de travail sait s'arrêter au milieu.
        let parle = c.operation.is_some() && !c.arret;
        Self::carte()
            .flex()
            .items_center()
            .gap_4()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_4()
                            .child(div().min_w_0().truncate().child(c.titre.clone()))
                            .child(div().flex_none().text_color(theme::doux()).child(detail)),
                    )
                    .child(
                        div()
                            .h(px(4.0))
                            .w_full()
                            .rounded(px(2.0))
                            .bg(theme::trait_fin())
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(fraction))
                                    .rounded(px(2.0))
                                    .bg(theme::lumiere()),
                            ),
                    ),
            )
            .when(parle, |d| {
                let t = if c.pause { "Reprendre" } else { "Pause" };
                let pause = ("pause", n as usize);
                let arret = ("arret", n as usize);
                d.child(Self::touche_de_carte(pause, t, false, Action::Pause(n), cx))
                    .child(Self::touche_de_carte(
                        arret,
                        "Arrêter",
                        false,
                        Action::Arrete(n),
                        cx,
                    ))
            })
    }
}

#[cfg(test)]
mod essais;
