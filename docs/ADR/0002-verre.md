# ADR 0002 : le verre en HLSL

- **Date** : 2026-12-28
- **État** : accepté le 2026-12-28 pour la teinte et le budget, prototype (a) de la phase 0
- **Code** : `prototypes/verre`, jetable. Résultats bruts : [mesures.txt](0002-verre/mesures.txt)

## Question

Le verre de `docs/reference/verre.frag.glsl` peut-il tourner en HLSL sous 1,5 ms en 1440p sur un GPU intégré, avec une image prise à l'ouverture des panneaux ?

## Ce qui est démontré

Mesuré sur la machine de l'[ADR 0001](0001-machine-de-reference.md), hors écran, avec 300 images par ligne après 60 images de chauffe.

**L'aspect.** Le portage retrouve les formes, les plis et la réfraction des trois captures de référence, comparés à l'œil. Seul le verre est dessiné : ni texte, ni icônes. Captures : [nuit](0002-verre/nuit.png), [Soufrière et Démarrer](0002-verre/soufriere.png), [Aube et réglages](0002-verre/aube.png), [repli en aplat](0002-verre/nuit-repli.png).

**Le coût**, en ms GPU, médiane, Démarrer ouvert sur une fenêtre :

| 2560 x 1440 | Îlots | Fenêtre | Prise | Démarrer | Total |
|---|---|---|---|---|---|
| Portage fidèle, 3 x 32 échantillons | 0,33 | 6,82 | 0,17 | 2,86 | **10,18** |
| Flou préparé, 12 échantillons | 0,15 | 0,86 | 0,30 | 0,41 | **1,73** |

La version à flou préparé donne 1,02 ms en 1080p et 4,15 ms en 4K. Son écart avec la version fidèle est de 0,1 sur 255 en moyenne et de 12 au plus. Le fond et son flou se calculent une fois par taille d'écran, en 4 ms en 1440p.

**La prise à l'ouverture.** Une prise unique de l'écran prend 15 ms en médiane, 36 ms au pire sur 10 essais, par duplication DXGI comme par GDI (19 ms au pire). La première image rendue par la duplication était toujours noire : il faut la sauter. C'est compatible avec Démarrer en moins de 50 ms, mais cela en consomme une bonne part.

## Ce qui ne tient pas

1. **L'objectif de 1,5 ms est manqué de 15 %** quand tout est dessiné dans la même image en 1440p. Il est tenu pour les îlots et la fenêtre seuls (1,01 ms), et pour l'ouverture de Démarrer seule (0,71 ms). Rien n'étant redessiné au repos, ces cas séparés sont les plus courants.
2. **Les teintes de la section 9 ne garantissent pas 4,5:1.** Contraste minimal du texte mesuré :

| Fond | Contenu | Bandeau | Îlot | Panneau |
|---|---|---|---|---|
| Nuit sur sa soie | 10,3 | 9,8 | 13,3 | 8,4 |
| Aube sur sa soie | 7,8 | 5,3 | 8,0 | 5,2 |
| Nuit sur blanc | **3,4** | **1,6** | **1,2** | **2,3** |
| Aube sur noir | **3,2** | **1,1** | **1,1** | **1,4** |

Les deux ambiances essayées passent partout. Une photo claire de l'utilisateur, ou un document blanc derrière Démarrer, rend le texte illisible. Le repli en aplat passe toujours, à 6,4 au moins.

## Décision

- Retenir le flou préparé à demi-définition et 12 échantillons.
- **Le budget de 1,5 ms s'applique à chaque geste**, pas à la somme de toutes les surfaces. Mesuré : 1,01 ms pour les îlots et la fenêtre, 0,71 ms pour l'ouverture de Démarrer. Il est tenu en 1440p sur la machine de référence.
- **Adapter la teinte au fond, seulement quand il l'exige** : garder les valeurs de la section 9 quand le contraste suffit, l'épaissir sinon. Sur un fond blanc, le calcul donne un assombrissement total d'environ 54 % sous le texte.
- Prendre l'image des panneaux une seule fois, à l'ouverture.

## Ce qui n'est pas démontré

- Aucune fenêtre réelle : ni transparence par DirectComposition, ni intégration dans GPUI. C'est l'objet du prototype (b).
- La comparaison avec les brosses du compositeur n'a pas été faite.
- La prise n'a été essayée ni sur du contenu protégé, ni en HDR, ni sur plusieurs GPU, ni à distance.
- Le délai complet de Démarrer, de la touche à l'image, n'est pas mesuré.
- Trois ambiances sur six : Basalte, Lagon et Canopée ne sont pas réglées.
- Le repli est dessiné, mais sa détection (contraste élevé, énergie, session à distance) n'existe pas.
- Une seule machine, sur secteur. La fréquence du GPU varie : le premier essai 1440p à 12 échantillons a donné 2,83 ms, le second 2,20 ms.
