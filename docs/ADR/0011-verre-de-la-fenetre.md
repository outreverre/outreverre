# ADR 0011 : le verre de la fenêtre de fichiers

- **Date** : 2026-12-29, revu deux fois le même jour après essai : trop opaque, puis encore dépoli
- **État** : provisoire. L'utilisateur veut voir la fenêtre située derrière, pas seulement le fond d'écran : cela remplace le choix de la section 9 du prompt fondateur et fera l'objet d'un prototype à part
- **Code** : `outreverre-verre` (bord réfractant), `outreverre-hote::fond` (préparation), `outreverre-shell::ecran`, `outreverre-fichiers::verre`

## Décision

- **La fenêtre montre le fond d'écran**, recalé selon sa position, comme prévu par la direction artistique. Les autres applications n'y paraissent pas.
- **L'ambiance suit le fond** : texte sombre sur verre clair (« Aube ») ou texte clair sur verre sombre (« Nuit caraïbe »), selon celle qui oblige à teinter le moins. La première version n'avait que la sombre : sur un fond blanc, il fallait l'assombrir presque entièrement.
- **La teinte s'adapte point par point.** Elle est de 10 % partout, et plus forte seulement là où le texte ne serait pas lisible.
- **Presque pas de flou** : 1,2 px au lieu de 7, et un voile de 14 % sous la liste au lieu de 34. Au-delà, le verre paraît dépoli.
- **Le bord réfracte**, avec l'optique de `verre.frag.glsl` : 26 px, trois indices, liseré éclairé en haut à gauche. GPUI n'ouvre pas de passe de nuanceur, donc le bord est calculé sur le processeur quand la fenêtre bouge ou change de taille. Le centre est plan : c'est une image posée par le GPU. Nous ajoutons une ombre légère au ras du bord, sans laquelle une vitre sur fond blanc ne se voit pas.
- **Le fond est préparé une fois** dans l'hôte, à la taille de l'écran : une image nette pour le bord, une à peine adoucie pour le centre. Cela occupe 17 Mo en 1920 x 1080, et quatre fois plus en 4K.
- **Aucune surveillance continue.** Un fond ou un réglage changé se voit au retour sur la fenêtre.
- **Repli** sur notre dégradé : transparence coupée dans Windows, contraste élevé, économie d'énergie, session à distance ou fond illisible.

## Ce qui est démontré

- Contraste d'au moins 4,5:1 par calcul sur blanc, noir, deux couleurs vives et trois damiers, avant l'ombre et le liseré du bord. Le survol et la sélection ne sont pas vérifiés.
- Aspect vérifié à l'écran sur un fond presque blanc et deux fonds sombres colorés.
- Bord d'une fenêtre de 1600 x 1000 : environ 2 ms, médiane de 200 calculs. Déplacer une fenêtre de 1060 x 660 à 100 % retient l'interface 11,7 ms au pire sur quatre passages de 120 pas.
- 100 000 fichiers en grandes miniatures : 9,3 ms au pire sur trois passages. Avant de libérer l'ancienne liste hors de l'interface, actualiser montait à 17,1 ms.

## Ce qui manque

- Le réglage de « clair » à « dense », et le choix de l'ambiance par l'utilisateur.
- Fonds en mosaïque ou étendus sur plusieurs écrans, seulement approchés. Deux écrans et replis non essayés.
- Coût GPU, et redimensionnement à la souris, non mesurés.
