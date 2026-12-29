# ADR 0010 : colonnes adaptées et dossiers épinglés

- **Date** : 2026-12-29
- **État** : accepté
- **Code** : `outreverre-hote::proprietes`, `outreverre-fichiers::colonnes`, `outreverre-fichiers::reserve`

## Décision

- **Les colonnes suivent le contenu.** Si plus de la moitié des fichiers sont des photos, de la musique ou des vidéos, la colonne « Type » laisse place à leurs propriétés. Une fenêtre étroite garde les colonnes ordinaires.
- **Les valeurs viennent des gestionnaires de Windows, dans l'hôte**, avec la mise en forme de Windows. Seules les lignes à l'écran sont demandées.
- **Rien n'est lu pour un fichier en ligne seulement**, ni sur un téléphone : il faudrait le transférer.
- **Le volet de gauche reprend les épingles de l'Explorateur**, dans leur ordre. Sans épingle, il montre les dossiers habituels.

## Ce qui est démontré

- Huit photos et trois musiques fabriquées pour l'essai : date de prise de vue, dimensions, artiste, album et durée identiques à ce que rend le Shell de Windows, valeurs absentes comprises.
- Autant d'épingles que Windows sur le poste d'essai.
- 100 000 fichiers en vue détails : pire délai de réponse 11,4 ms, un passage. Ce dossier mélange les types : il n'affiche pas de colonnes ajoutées.

## Ce qui manque

- Trier par ces colonnes : il faudrait lire tous les fichiers, donc l'index.
- Choisir ses colonnes, et les propriétés des documents.
- Mesure sur un très grand dossier de photos. Colonnes des vidéos non comparées.
- Épingler ou retirer depuis Outreverre, et suivre une épingle ajoutée pendant que la fenêtre est ouverte.
