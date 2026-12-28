# Dépendances non documentées

Chaque comportement interne de Windows dont Outreverre dépend est inscrit ici avant d'être utilisé, testé au démarrage, et se dégrade proprement. Outreverre n'en appelle aucun lui-même à ce jour. La première ligne vient de GPUI ; les suivantes sont des candidats tirés de la section 4 du prompt fondateur et de `PARITE.md`.

| Dépendance | Sert à | Test au démarrage | Dégradation | État |
|---|---|---|---|---|
| `SetWindowCompositionAttribute`, appelée par GPUI 0.3.0 | Fond transparent de la barre | À définir | Barre opaque, sans verre dessous | Utilisé par le prototype (b) |
| `ShellAppRuntime.exe` | Activer les applications UWP sans explorer.exe | À définir, prototype (d) | Mode Compagnon | Non essayé |
| Classe `Shell_TrayWnd` et format `WM_COPYDATA` | Recevoir les icônes et les barres d'application | À définir, prototype (c) | Mode Compagnon | Non essayé |
| COM interne des bureaux virtuels | Lister, créer et changer de bureau | À définir | API publique `IVirtualDesktopManager` seule | Non essayé |
| Lecture des listes de raccourcis d'autres applications | Listes de raccourcis | À définir | Menu réduit : ouvrir, épingler, fermer | Non essayé |
