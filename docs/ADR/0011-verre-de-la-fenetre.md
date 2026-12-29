# ADR 0011 : le verre de la fenêtre de fichiers

- **Date** : 2026-12-29
- **État** : accepté, sans réfraction pour l'instant
- **Code** : `outreverre-hote::fond` (préparation), `outreverre-shell::ecran`, `outreverre-fichiers::verre`

## Décision

- **La fenêtre montre le fond d'écran**, recalé selon sa position, comme prévu par la direction artistique. Les autres applications n'y paraissent pas.
- **L'image est préparée une fois** dans l'hôte, à demi-taille : flou de 7 px, saturation relevée d'un tiers, teinte. La fenêtre ne fait que la poser.
- **La teinte s'adapte.** Elle part de 20 % et monte jusqu'à ce que le texte garde un contraste de 4,5:1 sur le point le plus clair. Un fond sans couleur prend le bleu de « Nuit caraïbe ».
- **Aucune surveillance continue.** Un fond ou un réglage changé se voit au retour sur la fenêtre.
- **Repli** sur notre dégradé : transparence coupée dans Windows, contraste élevé, économie d'énergie, session à distance ou fond illisible.

Le contraste est calculé sur le verre et sur le voile de la liste. Le survol et la sélection éclaircissent un peu le fond et ne sont pas vérifiés.

## Ce qui est démontré

- Contraste d'au moins 4,5:1 par calcul sur blanc, noir, deux couleurs vives et un damier.
- Aspect vérifié à l'écran sur un fond presque blanc, le pire cas pour lire.
- 100 000 fichiers en grandes miniatures, avec le verre. Actualiser retenait la fenêtre jusqu'à 17,1 ms, au-delà de l'objectif de 16. La cause était la libération de l'ancienne liste, faite désormais ailleurs : 8,4 ms au pire sur trois passages.

## Ce qui manque

- **La réfraction des bords** et le liseré de lumière : GPUI n'ouvre pas de passe de nuanceur, voir l'ADR 0003.
- Le réglage de « clair » à « dense », et l'ambiance claire.
- Fonds en mosaïque ou étendus sur plusieurs écrans, seulement approchés. Deux écrans et replis non essayés.
- Coût GPU non mesuré.
