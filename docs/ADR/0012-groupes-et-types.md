# ADR 0012 : groupes et noms de types

- **Date** : 2026-12-29
- **État** : accepté
- **Code** : `outreverre-core::groupe`, `outreverre-shell::lieux::nom_du_type`, `outreverre-fichiers::types`

## Décision

- **Les groupes suivent la clé du tri** : première lettre, date, type ou taille. Les dossiers forment toujours le premier. `Ctrl+G` ou le bouton les montre et les cache, et chaque onglet s'en souvient.
- **Ils sont calculés sur le fil du dossier** et publiés avec la liste : une ligne à l'écran se retrouve ensuite par dichotomie, sans parcourir la liste.
- **Les dates se comparent en jours locaux.**
- **Le nom d'un type vient de Windows**, dans sa langue d'affichage, demandé une fois par extension, sans ouvrir de fichier. S'il n'a qu'un nom générique, nous écrivons « Fichier PNG ».

## Ce qui est démontré

- Par propriétés : chaque ligne porte un titre ou un élément, et chaque élément retrouve sa ligne, quel que soit le tri.
- Clavier rejoué dans une fenêtre simulée : grouper garde l'élément actif, les flèches passent par-dessus les titres.
- 100 000 fichiers groupés par lettre, puis par type : 9,9 ms de blocage au pire, sur trois passages.

## Ce qui manque

- Repli d'un groupe. Les autres vues ont leurs groupes depuis l'ADR 0014.
- Un groupe « Aujourd'hui » ne change pas à minuit : il faut un changement dans le dossier, ou `F5`.
- Le tri par type suit l'extension, pas le nom affiché.
