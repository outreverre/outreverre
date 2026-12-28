# ADR 0001 : machine de référence

- **Date** : 2026-12-28
- **État** : proposé

## Contexte

Les objectifs de performance de la section 10 du prompt fondateur ne valent que rapportés à une machine connue.

## Décision

La machine de référence est le poste de développement actuel.

| Élément | Valeur relevée |
|---|---|
| Système | Windows 11, 24H2 |
| Processeur | Intel de portable, 4 cœurs |
| Mémoire | 32 Go |
| GPU | Intel intégré |
| Écrans | Deux, 1920 x 1080 |
| Alimentation | Secteur, mode de gestion « Utilisation normale » |
| Machine virtuelle | Hyper-V disponible |

## Conséquences

- Le GPU intégré correspond à la cible de l'objectif du verre (1,5 ms en 1440p). Il n'y a pas d'écran 1440p : cette taille se mesure hors écran.
- Les éditions Entreprise et Éducation acceptent [Shell Launcher](https://learn.microsoft.com/windows/configuration/shell-launcher), la voie prévue pour le mode Session.
- Les essais UWP des phases 0 et 5 devront aussi passer sur une édition Professionnel ou Famille.
- Les prototypes (c), (d) et (e) demandent une machine virtuelle.
- Les deux écrans ont la même définition : l'essai à échelles différentes du prototype (b) demandera de régler l'un des deux à 125 % ou 150 %.
