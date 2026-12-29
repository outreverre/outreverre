//! Réponses de l'hôte déjà reçues, et celles qui manquent à l'écran.

use std::{collections::HashMap, hash::Hash, path::PathBuf, time::Duration};

use outreverre_shell::{
    hote,
    service::{Demande, Service},
};

/// Octets gardés par génération. Deux générations vivent à la fois.
const GENERATION: usize = 24 << 20;
/// Au-delà, l'extension est tenue pour figée. Une vidéo sur le réseau peut être lente.
const PATIENCE: Duration = Duration::from_secs(8);

/// Fichier présent en ligne seulement : le lire le téléchargerait.
pub(crate) const EN_LIGNE: u32 = 0x1000 | 0x4_0000 | 0x40_0000;

pub(crate) struct Reserve<K, V, D> {
    service: Option<Service<K, D>>,
    recentes: HashMap<K, V>,
    anciennes: HashMap<K, V>,
    manquantes: Vec<(K, D)>,
    /// Dernière liste envoyée, pour ne pas répéter la même à chaque image dessinée.
    envoyees: Vec<K>,
    /// Poids de la génération récente.
    poids: usize,
}

impl<K: Clone + Eq + Hash + Send + 'static, V: Clone, D: Demande + Clone> Reserve<K, V, D> {
    /// Sans l'hôte à côté du programme, rien n'arrive et rien n'est demandé.
    pub(crate) fn new(rend: impl Fn(K, D::Reponse) + Send + 'static) -> Self {
        let hote: Option<PathBuf> = Some(hote::programme()).filter(|p| p.exists());
        Self {
            service: hote.map(|h| Service::new(h, PATIENCE, rend)),
            recentes: HashMap::new(),
            anciennes: HashMap::new(),
            manquantes: Vec::new(),
            envoyees: Vec::new(),
            poids: 0,
        }
    }

    /// Un nouveau dessin commence.
    pub(crate) fn commence(&mut self) {
        self.manquantes.clear();
    }

    /// La réponse si elle est arrivée. Sinon elle est notée comme manquante.
    pub(crate) fn prends(&mut self, cle: K, demande: impl FnOnce() -> D) -> Option<V> {
        self.service.as_ref()?;
        if let Some(v) = self.recentes.get(&cle) {
            return Some(v.clone());
        }
        if let Some(v) = self.anciennes.remove(&cle) {
            self.recentes.insert(cle, v.clone());
            return Some(v);
        }
        if self.manquantes.iter().all(|(c, _)| *c != cle) {
            self.manquantes.push((cle, demande()));
        }
        None
    }

    /// Demande ce qui manque à l'écran. Ce qui en est sorti n'est plus attendu.
    pub(crate) fn demande(&mut self) {
        let cles: Vec<_> = self.manquantes.iter().map(|(c, _)| c.clone()).collect();
        if cles != self.envoyees
            && let Some(s) = &self.service
        {
            s.demande(self.manquantes.clone());
            self.envoyees = cles;
        }
    }

    /// Range une réponse. Rend celles qui n'ont plus de place.
    pub(crate) fn recoit(&mut self, cle: K, v: V, poids: usize) -> Vec<V> {
        self.recentes.insert(cle, v);
        // Une clé pèse aussi : un chemin, et sa place dans la table.
        self.poids += poids + 512;
        if self.poids <= GENERATION {
            return Vec::new();
        }
        self.poids = 0;
        let recentes = std::mem::take(&mut self.recentes);
        std::mem::replace(&mut self.anciennes, recentes)
            .into_values()
            .collect()
    }
}
