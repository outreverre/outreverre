# ADR 0003 : la barre en GPUI

- **Date** : 2026-12-28
- **État** : proposé, prototype (b) de la phase 0. Incomplet : l'essai sur deux écrans d'échelles différentes manque
- **Code** : `prototypes/barre`, jetable. Résultats bruts : [mesures.txt](0003-barre/mesures.txt)

## Question

GPUI peut-il afficher une barre sans activation, toujours au-dessus, sur deux écrans d'échelles différentes ?

## Ce qui est démontré

Essayé avec GPUI 0.3.0 sur la machine de l'[ADR 0001](0001-machine-de-reference.md), deux écrans 1920 x 1080 à 100 %.

| Point | GPUI seul | Avec nos corrections |
|---|---|---|
| Focus à l'ouverture de deux barres | Gardé | Gardé |
| Focus après un vrai clic | **Volé** (1 clic) | Gardé, 27 clics sur 27, tous reçus |
| Placement | **Déborde de 8 px** à gauche, à droite et vers la barre de l'Explorateur | Exact au pixel sur les deux écrans |
| Toujours au-dessus | Style présent | Style présent |

Les 27 clics viennent de deux passages : 20 sur 20 au premier (10 par écran), dont la sortie n'est pas conservée, et 7 sur 7 au second, celui de `mesures.txt`. Le second s'est arrêté quand une autre fenêtre a couvert les barres : le style « toujours au-dessus » ne protège pas d'une fenêtre qui le porte aussi.

Les corrections tiennent dans une fonction, `finit_fenetre`, par des API documentées : `WS_EX_NOACTIVATE`, `WS_POPUP` et `SetWindowPos`. GPUI donne le `HWND`, donc aucune modification de GPUI n'est nécessaire pour cela.

**Échelle réelle de 125 %, sur un écran.** La barre fait 1920 x 60, exacte au pixel, GPUI dessine à 125 %, et 10 clics sur 10 sont reçus sans perte de focus. Mesuré dans un passage séparé, écran réglé à 125 % dans Windows.

**Changement d'échelle à chaud, par simulation.** Le message `WM_DPICHANGED` a été envoyé à la barre du second écran pour 125, 150, puis 100 %. GPUI prend chaque fois la bonne taille et redessine à la bonne échelle, et l'autre barre ne bouge pas. Captures : [100 %](0003-barre/barre-2.png), [125 %](0003-barre/barre-2-125pc.png), [150 %](0003-barre/barre-2-150pc.png). Le noir des captures est la zone transparente.

**Au repos, sur 20 s** : aucune image redessinée, 62 Mo de mémoire privée, mais 172 et 203 ms de processeur selon le passage, soit environ 1 % d'un cœur.

## Ce qui ne tient pas

1. **Le « 0 % au repos » de la section 10 n'est pas atteint.** D'après son code, GPUI garde un fil qui se réveille à chaque rafraîchissement de l'écran et invalide toutes ses fenêtres, même quand rien ne change. Aucune option ne l'arrête. C'est à corriger dans GPUI, par une contribution ou une version modifiée de `gpui_platform_windows` (Apache-2.0).
2. **GPUI 0.3.0 n'a pas de passe de shader ouverte aux applications.** Le verre ne peut pas être dessiné dans sa scène. Contourné par l'assemblage décrit plus bas.

## Le verre sous la barre

Assemblage essayé à 100 puis 125 % : une fenêtre à nous, composée par DirectComposition, porte le verre ; la barre GPUI, transparente, pose le texte et reçoit les clics. Résultats bruts à 125 % : [mesures-verre.txt](0003-barre/mesures-verre.txt).

![Barre et verre à 125 %](0003-barre/verre-1.png)

Le fond de l'image est une soie dessinée par l'essai, pas le bureau. L'image est rognée.

- **L'aspect tient.** Le verre réfracte ce qui se trouve derrière, le texte GPUI se pose dessus, aligné. Cela confirme aussi la transparence de GPUI à l'écran.
- **L'ordre des fenêtres tient si le verre est propriétaire de la barre** (`GWLP_HWNDPARENT`). Sans ce lien, un verre remonté de force recouvre la barre.
- **Les clics tiennent** : 10 sur 10 reçus sans perte de focus à chaque échelle. L'ombre du verre laisse passer les clics vers les autres applications.
- **Le coût** : une prise d'écran de 10 ms (47 ms au premier essai à 125 %), puis 3 à 6 ms de dessin et de pose, une seule fois. Au repos, rien n'est redessiné, mais les 35 à 40 Mo ajoutés pèsent sur l'objectif de 200 Mo.

Limites : le verre est une image figée, donc une fenêtre qui passe derrière ne s'y voit pas. Au bord bas, la réfraction attrape un peu de la barre de l'Explorateur. La teinte adaptative de l'ADR 0002 n'est pas encore appliquée. Déplacer les deux fenêtres ensemble n'a pas été essayé.

## Décision proposée

- Garder GPUI, version figée à `=0.3.0`, avec `finit_fenetre` pour chaque surface du shell.
- Recalculer nous-mêmes le rectangle de la barre quand l'échelle, l'écran ou la zone de travail change : Windows propose un rectangle, il ne garantit pas que la barre reste collée au bord.
- Traiter le réveil permanent avant la phase 3.
- Assembler le verre et GPUI en deux fenêtres, le verre propriétaire de la barre.

## Ce qui n'est pas démontré

- **Deux échelles réelles en même temps**, qui est le cœur de la question. Il faut deux écrans branchés, dont un seul à 125 % ou 150 %.
- Le débranchement d'un écran, une application en plein écran, le toucher, le stylet et le lecteur d'écran.
- La réservation d'espace (`SHAppBarMessage`), volontairement laissée de côté : elle déplacerait les fenêtres ouvertes.
- L'effet du réveil permanent sur le GPU et sur la batterie.
