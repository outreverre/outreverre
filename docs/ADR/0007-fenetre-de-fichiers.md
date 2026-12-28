# ADR 0007 : lire un grand dossier sans figer la fenêtre

- **Date** : 2026-12-28
- **État** : accepté, première version de la phase 1
- **Code** : `outreverre-core` (modèle), `outreverre-shell` (lecture et suivi), `outreverre-fichiers` (fenêtre)

## Décision

- **Un fil par dossier ouvert.** Il lit, trie, filtre et suit les changements. La fenêtre reçoit des listes finies et immuables, et n'attend jamais.
- **Voie rapide pour les disques.** `GetFileInformationByHandleEx` lit par lots de 64 Ko. Le premier lot s'affiche tout de suite, les suivants toutes les 150 ms.
- **Le suivi démarre avant la lecture**, avec `ReadDirectoryChangesExW` : aucun changement ne passe entre les deux. Si Windows en perd, on relit tout. Si le volume ne détaille pas, on relit à chaque alerte.
- **La sélection retient des identités**, pas des positions. Trier, filtrer ou renommer un fichier ailleurs ne la déplace pas.
- **L'ordre des noms est celui de Windows**, par des clés de tri calculées une fois (`LCMapStringEx`).

## Mesures

Machine de l'[ADR 0001](0001-machine-de-reference.md), disque local, 100 000 fichiers vides, version optimisée.

| Mesure | Résultat | Objectif |
|---|---|---|
| Premier lot lu et trié (483 noms), 5 passes | 17 à 20 ms | < 100 ms, affichage compris |
| Tout lu et trié | 132 à 158 ms | |
| Changer de tri | 78 à 99 ms, hors du fil d'interface | |

Blocages du fil d'interface, vus d'un autre processus qui demande sans arrêt à la fenêtre de répondre, en deux passages :

| Geste | Pire délai |
|---|---|
| Flèche bas, 100 fois | 2,2 ms |
| Page suivante, 100 fois | 4,5 ms |
| Début et fin, 20 fois | 4,4 ms |
| Recherche à la frappe, 20 fois | 3,5 ms |
| Relire tout, 5 fois | 12,6 ms |
| Ouverture de la fenêtre et première lecture | 38,6 ms au premier passage, 5,4 ms au second |

L'objectif est de 16 ms. Il est tenu pendant l'usage, **pas toujours à l'ouverture de la fenêtre**. Cause non cherchée.

Pour refaire les mesures : exemples `mesure` de `outreverre-shell` et `blocage` de `outreverre-fichiers`.

## Tests

- Modèle : 14 tests, dont l'ordre total du tri, la vue exacte après une suite de changements au hasard, et la sélection après une suite de gestes au hasard.
- Vrais dossiers temporaires : 10 000 créations en rafale mêlées de suppressions, renommages, dossier supprimé puis recréé, chemin de plus de 260 caractères.
- Fenêtre simulée par GPUI : parcours complet au clavier, onglets et vues. Cinquante onglets écrits puis relus à l'identique.

## Ce qui manque

- L'espace de noms du Shell : bibliothèques, réseau, téléphones, archives. Seuls les disques, les dossiers et `shell:` vers un dossier marchent.
- Vignettes, vraies icônes, colonnes de propriétés, vrais noms de types, verre.
- La souris et l'aspect n'ont été vérifiés que sur des captures. Le lecteur d'écran n'a pas été essayé.
- Aucune comparaison avec l'Explorateur, aucun essai sur un partage réseau ou une clé USB.
- Une fenêtre ouverte sur une clé peut empêcher de l'éjecter.

## Onglets et vues

- Chaque onglet a son lieu, sa sélection et sa vue : détails, liste ou icônes. Un onglet caché continue de suivre son dossier.
- Les onglets rouvrent au lancement suivant, depuis `%LOCALAPPDATA%\Outreverre\onglets.txt`. Un onglet rouvert ne lit son dossier que lorsqu'on le regarde.
- Lancée avec un dossier, la fenêtre ne lit ni n'écrit ce fichier.
