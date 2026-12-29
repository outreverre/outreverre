# ADR 0013 : voir les fenêtres situées derrière

- **Date** : 2026-12-29
- **État** : but décidé par le mainteneur ; voie recommandée, pas encore intégrée
- **Code** : `prototypes/vitre`, jetable

## But

Le verre doit montrer la fenêtre située juste derrière, nette et déformée sur les bords, sans effet dépoli. Cela remplace le choix de la section 9 du prompt fondateur, où la fenêtre de fichiers ne montrait que le fond d'écran.

## Recommandation

**Capturer chaque fenêtre de derrière avec `Windows.Graphics.Capture`, et les assembler nous-mêmes sur la carte graphique.** L'API est documentée, n'injecte rien et ne demande aucun droit particulier. Notre fenêtre n'est jamais dans ses propres images : il n'y a donc rien à exclure du partage d'écran.

## Voies comparées

| Voie | Net | Réfraction | Teinte selon le contenu | Verdict |
|---|---|---|---|---|
| Capture de chaque fenêtre | oui | oui, au pixel | oui | recommandée |
| Miniatures de DWM | oui | par bandes droites seulement | non, les pixels restent chez Windows | repli possible |
| `HostBackdropBrush`, acrylique | non, flou imposé d'après la documentation d'un projet tiers | non | non | écartée sans essai |
| Capture de l'écran entier | oui | oui | oui | écartée sans essai : il faudrait nous exclure des captures, donc disparaître des partages d'écran |
| API Loupe | non essayée | | | écartée sans essai |

## Mesures

Vitre de 1060 x 660 à 100 %, trois fenêtres d'essai derrière, carte graphique intégrée Intel Iris Xe, dix secondes par temps, un seul passage retenu. La part du compositeur comprend le reste de la session.

| | Immobile | Une fenêtre s'anime | Une fenêtre bouge | La vitre bouge |
|---|---|---|---|---|
| Capture : notre processeur, % d'un cœur | 0,0 | 11,9 | 7,8 | 18,5 |
| Capture : notre carte graphique, % | 0,0 | 6,4 | 6,7 | 6,1 |
| Capture : carte graphique du compositeur, % | 0,5 | 4,6 | 3,7 | 3,9 |
| Miniatures : notre processeur, % d'un cœur | 0,6 | 0,6 | 3,6 | 8,3 |
| Miniatures : carte graphique du compositeur, % | 0,1 | 2,6 | 2,2 | 6,6 |
| Sans vitre : carte graphique du compositeur, % | 0,1 | 1,9 | 1,7 | 0,6 |

- Immobile, la capture ne redessine rien : aucune image en dix secondes.
- Une image coûte 0,8 ms de carte graphique. La cadence est de 53 à 56 images par seconde.
- La vitre s'ouvre en 0,15 à 0,19 s et le prototype occupe 60 Mo.

## Ce qui a été vérifié

- **Partage de l'écran entier** : une capture de l'écran montre la vitre exactement comme à l'œil.
- **Partage de la seule fenêtre** : la vitre y apparaît avec ce qu'il y a derrière. **Partager uniquement Outreverre montrerait donc aussi les fenêtres de derrière.** Il faudra un réglage, ou revenir au fond d'écran dans ce cas.
- **Bordure jaune** : Windows a accepté de la retirer sans rien demander. La documentation parle d'un accord de l'utilisateur ; ce comportement peut donc varier.
- **Fenêtre protégée contre la capture** : elle n'apparaît pas dans la vitre, on voit ce qui est derrière elle. Avec les miniatures, elle devient un rectangle noir.
- Le bureau et ses icônes se capturent aussi. Un essai devant de vraies fenêtres n'a compté que des nombres : aucune image n'a été écrite.

## Limites

- **Lire du texte par-dessus du texte net est pénible**, même avec un contraste suffisant. Sur un fond qui mêle clair et sombre, la teinte nécessaire grise aussi les parties sombres. C'est le vrai arbitrage, à juger à l'œil.
- Non mesuré : le retard entre une fenêtre de derrière et son reflet, la consommation sur batterie, deux écrans d'échelles différentes, une vidéo protégée, un jeu en plein écran, dix fenêtres ou plus.

## Pour intégrer

1. La vitre devient une fenêtre à part, placée sous la fenêtre GPUI rendue transparente, comme pour la barre (ADR 0003).
2. La capture s'arrête quand la fenêtre est réduite, cachée ou couverte.
3. Sans capture possible, on revient au verre actuel (ADR 0011).
