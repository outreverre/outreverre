<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/banniere-sombre.png">
    <img src="assets/github/banniere-claire.png" alt="Outreverre, le shell de Windows 11, réécrit en Rust" width="100%">
  </picture>
</p>

Outreverre veut remplacer `explorer.exe` en entier : barre des tâches, menu Démarrer, zone de notification, bureau et fenêtres de fichiers. Natif, en Rust, avec un verre qui réfracte vraiment.

> [!IMPORTANT]
> **Projet en conception.** Il n'y a encore rien à installer. Les images ci-dessous viennent de la maquette, pas d'un logiciel qui tourne.

![Maquette du bureau, ambiance Nuit caraïbe](docs/reference/bureau-nuit.png)

## Ce qu'on vise

- **Jamais d'écran noir.** En cas de problème, l'Explorateur de Windows revient tout seul.
- **Jamais de fichier perdu.** Chaque opération est journalisée avant d'être exécutée.
- **Rien ne se fige.** Aucun accès disque ou réseau sur le fil de l'interface.
- **Aucune télémétrie, aucun compte, aucune publicité.**

## Trois façons de l'utiliser

| Mode | Ce qui change |
|---|---|
| Fenêtre | Outreverre remplace seulement les fenêtres de fichiers |
| Compagnon | Outreverre affiche sa barre et son menu Démarrer, `explorer.exe` reste derrière |
| Session | `explorer.exe` ne démarre plus. Jugé viable en machine virtuelle, [sous conditions](docs/ADR/0006-retour-a-l-explorateur.md) |

## Où en est-on

- [x] Phase 0 : lever les risques techniques, en machine virtuelle
- [ ] Phase 1 : parcourir les fichiers (en cours)
- [ ] Phase 2 : copier, déplacer, supprimer sans perte
- [ ] Phase 3 : barre et menu Démarrer en mode Compagnon
- [ ] Phase 4 : fidélité à l'Explorateur
- [ ] Phase 5 : mode Session
- [ ] Phase 6 : distribution

Le détail est dans [le document fondateur](PROMPT_FONDATEUR.md).

## Licence

Au choix, [MIT](LICENSE-MIT) ou [Apache-2.0](LICENSE-APACHE).

---

Outreverre est un projet indépendant, sans lien avec Microsoft. Windows est une marque de Microsoft Corporation.
