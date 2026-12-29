# ADR 0009 : réseau, téléphones, bibliothèques et archives

- **Date** : 2026-12-29
- **État** : accepté
- **Code** : `outreverre-hote::lieux` (lecture), `outreverre-shell::hote` (client), `Lieu::Virtuel`

## Contexte

Ces lieux ne sont pas des dossiers du disque. Seul le Shell de Windows sait les lire, avec du code qui peut être lent, se figer ou planter.

## Décision

- **Un dossier du disque garde son chemin rapide.** Le Shell ne sert que là où lui seul sait lire.
- **Un hôte par lieu ouvert**, tué dès qu'on le quitte. Un téléphone muet ne retient ni la fenêtre ni les autres onglets.
- **Les éléments arrivent par lots**, toutes les 100 ms environ. Après 30 secondes de silence, le lieu est déclaré muet.
- **Une archive s'ouvre dans la fenêtre seulement si Windows l'associe à l'Explorateur.** Sinon, l'application choisie par l'utilisateur s'ouvre.
- **Un fichier d'archive ou de téléphone est ouvert par l'hôte**, hors du groupe de processus : l'application survit à la fenêtre.
- **Pas de vignette dans ces lieux** : elle pourrait obliger à transférer la photo entière.
- **Deux éléments de même nom**, possibles sur un téléphone, sont distingués par « (2) ».

## Ce qui est démontré

- Archive créée puis parcourue, sous-dossier et accents compris. Son adresse tapée à la main retrouve le chemin complet.
- Lieu qui plante : message d'erreur. Lieu figé : quitté en moins de 2 secondes. Pannes provoquées par nous.
- Bibliothèques, distributions Linux de WSL et serveur introuvable (réponse en moins de 3 secondes).
- Le voisinage réseau et Ce PC montrent le même nombre d'éléments que Windows sur le poste d'essai. Le réseau y est vide : la découverte est arrêtée.

## Ce qui manque

- Un téléphone apparaît dans Ce PC, vu par l'utilisateur. **Son contenu n'a pas été parcouru**, et aucun vrai partage réseau n'a été essayé.
- L'ouverture d'un fichier d'archive n'est pas démontrée. Windows accepte la demande, mais l'environnement d'essai ne trouvait aucune application associée, même pour un fichier texte ordinaire.
- Un programme lancé depuis une archive attend une confirmation de Windows, qui peut s'afficher derrière la fenêtre.
- Ces lieux ne se mettent pas à jour seuls : `F5` les relit.
- Rien n'explique à l'utilisateur pourquoi le réseau est vide quand la découverte est arrêtée.
- Panneau de configuration et Corbeille.
