# ADR 0016 : la finition du verre

- **Date** : 2027-01-02
- **État** : proposé, à juger à l'œil par le mainteneur
- **Code** : `outreverre-vitre` (`vitre.hlsl`, `apercu.rs`), `outreverre-verre` pour le repli

## But

Le mainteneur prend pour référence le verre de Yadokari, un habillage payant pour Windows 11. Nous n'avons regardé que les images publiques de son site : ni code, ni binaire, ni image repris.

Ce qu'on y observe : un trait de bord qui prend la couleur du fond au lieu d'être blanc, des couleurs ravivées, une irisation visible dans les coins, et un corps qui se devine même devant du noir. Son dock est aussi nettement flouté : **nous ne le suivons pas là-dessus**, le mainteneur ayant écarté l'effet dépoli. Le flou reste à 2,5 px, sous la liste seulement.

## Décision

- **Trait et halo teintés par le fond** : la couleur qui arrive au bord, à pleine clarté, avec un tiers de blanc.
- **Saturation relevée de 35 %**, comme dans `verre.frag.glsl`. Elle manquait à la vitre en direct.
- **Courbure plus large** : profil d'exposant 3 au lieu de 4, dans les mêmes 26 px.
- **Indices plus écartés** : 1,465, 1,5 et 1,545.
- **Une lueur froide**, faible, devant un fond noir.
- **Le halo et l'ombre du bord passent avant la teinte** qui garantit le contraste. Seul le trait net passe après.

## Vérifié

- Un test dessine le vrai nuanceur hors écran, avec le moteur logiciel de Direct3D, sur sept fonds unis ou en damier et dans les deux ambiances. Contraste d'au moins 4,5:1 à partir de 8 px du bord pour le texte principal, et sous le voile de la liste pour le texte doux. L'ancien nuanceur le manquait de justesse, à 4,497, au bord droit de la liste devant du noir en ambiance claire.
- `OUTREVERRE_APERCU=<dossier> cargo test -p outreverre-vitre` écrit les images à comparer.

## Ce que cela coûte

Bord du repli, calculé sur le processeur, fenêtre de 1600 x 1000, médiane de 200 calculs sur la même machine : 1,5 ms au lieu de 1,0.

## Reste à vérifier

- Le coût sur la carte graphique de la vitre en direct, non mesuré à nouveau.
- L'aspect devant de vraies fenêtres, et à 125 % ou 150 %.
- Le survol et la sélection, que le test ne couvre pas.
