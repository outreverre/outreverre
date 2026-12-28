# ADR 0004 : recevoir les icônes de la zone de notification

- **Date** : 2026-12-28
- **État** : proposé, prototype (c) de la phase 0. Démontré avec cinq applications réelles
- **Code** : `prototypes/session`, jetable, modules `barre` et `zone`

## Question

Une fenêtre à nous, de classe `Shell_TrayWnd`, peut-elle recevoir les icônes des applications et leur rendre les clics ?

## Ce qui est démontré

Windows 11 26H2, machine virtuelle, session sans `explorer.exe`. Les clics droits viennent de la souris virtuelle d'Hyper-V.

| Application | Technique | Icône reçue | Menu ouvert au clic droit |
|---|---|---|---|
| Sécurité Windows | Win32, identifiée par GUID, version 4 | Oui | Oui |
| Everything 1.4.1 | Win32, version 0 | Oui | Oui |
| ShareX 22.5 | .NET | Oui | Oui |
| KeePassXC 2.8 | Qt 6 | Oui | Oui |
| OneDrive | Win32, version 4 | Oui | Oui |

![Icônes reçues et menu de ShareX](0004-zone/menu-sharex.png)

- Le message est un `WM_COPYDATA` de genre 1, en champs de 32 bits. Le format n'est pas documenté : les données sont lues avec bornes, et quatre tests couvrent les messages coupés ou faux.
- L'image de l'icône se copie avec `CopyIcon`, car l'application peut détruire la sienne.
- Une application fermée de force ne retire pas son icône : il faut vérifier que sa fenêtre existe encore.
- **Le genre 3 demande la place d'une icône** (`Shell_NotifyIconGetRect`). Sans réponse, OneDrive ouvrait son panneau en haut à gauche de l'écran. Avec une réponse, il se place au-dessus de la barre.

## Ce qui ne tient pas encore

- Le Gestionnaire des tâches a posé puis retiré ses icônes dans la même seconde. Cause non cherchée, et non comparée à l'Explorateur.
- Le menu de KeePassXC est resté ouvert après un clic sur une autre icône. Notre barre ne prend pas le focus, donc une application qui attend de le perdre ne referme pas son menu.
- Le genre 0, celui des barres d'application (`SHAppBarMessage`), n'est pas traité.
- Le mode Compagnon, où deux barres se disputent les messages, n'a pas été essayé.

## Décision proposée

Garder cette voie pour le mode Session. Lire le format dans un module sans code `unsafe`, avec tests et fuzzing, et tester au démarrage qu'une icône d'essai arrive bien.
