# ADR 0008 : icônes et vignettes dans un processus à part

- **Date** : 2026-12-28
- **État** : accepté
- **Code** : `outreverre-hote` (programme), `outreverre-ipc` (messages), `outreverre-shell::images` (client)

## Contexte

La vignette d'un PDF ou d'une vidéo est fabriquée par du code installé par d'autres. Chargé dans la fenêtre, il pourrait la faire planter ou la figer.

## Décision

- **Un processus hôte, jetable.** Il reçoit un chemin et une taille, rend des pixels. Rien d'autre ne passe.
- **S'il plante, ou ne répond pas en 8 secondes, il est tué et remplacé.** Le fichier fautif garde notre icône dessinée, les suivants sont servis.
- **Il ne survit pas à la fenêtre** : un groupe de processus Windows le ferme avec elle.
- **Seul ce qui est à l'écran est demandé.** Faire défiler remplace la file d'attente.
- **Un fichier présent en ligne seulement ne montre que l'icône de son type.** Demander sa vignette pourrait le télécharger.
- **Les dossiers gardent notre dessin ambre**, prévu par la direction artistique.
- Les réponses de l'hôte sont lues avec bornes : 512 pixels de côté au plus.

## Ce qui est démontré

- Icône d'un programme et vignette d'une image, par le vrai hôte.
- Hôte qui plante, puis hôte figé : la demande suivante aboutit dans les deux cas. La panne est provoquée par nous, pas par une vraie extension défaillante.
- Vue icônes sur 100 000 fichiers : pire délai de réponse de la fenêtre 14,5 ms en relisant tout (trois passages), 2,8 ms en faisant défiler et 7,7 ms à l'ouverture (un passage).

## Ce qui manque

- L'hôte tourne avec les droits de l'utilisateur, sans bac à sable. Il protège des pannes, pas d'un code malveillant.
- Un seul hôte à la fois : une vignette lente retarde les suivantes.
- La vue en grandes vignettes, et l'essai d'un vrai dossier OneDrive.
