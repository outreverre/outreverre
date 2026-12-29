# Dépendances non documentées

Chaque comportement interne de Windows dont Outreverre dépend est inscrit ici avant d'être utilisé, testé au démarrage, et se dégrade proprement. Outreverre n'en appelle aucun lui-même à ce jour. La première ligne vient de GPUI ; les suivantes sont des candidats, essayés ou non dans les prototypes, tirés de la section 4 du prompt fondateur et de `PARITE.md`.

| Dépendance | Sert à | Test au démarrage | Dégradation | État |
|---|---|---|---|---|
| `SetWindowCompositionAttribute`, appelée par GPUI 0.3.0 | Fond transparent de la barre et de la fenêtre de fichiers | À définir | Fenêtre opaque, verre du fond d'écran | Utilisé par la fenêtre de fichiers et le prototype (b) |
| `ShellAppRuntime.exe` | Ouvrir les applications UWP et afficher les notifications sans explorer.exe | Ouvrir une application UWP d'essai, prototype (d) | Retour à l'Explorateur, mode Compagnon | Essayé en 26H2 : indispensable, [ADR 0005](ADR/0005-session-sans-explorateur.md) |
| Classe `Shell_TrayWnd` et format `WM_COPYDATA` | Recevoir les icônes et les barres d'application | Poser une icône d'essai et la voir arriver | Mode Compagnon | Icônes essayées en 26H2, [ADR 0004](ADR/0004-zone-de-notification.md). Barres d'application non essayées |
| Événement `ShellDesktopSwitchEvent` | Annoncer que le shell est prêt | L'ouvrir ; absent, continuer | Attente possible à l'ouverture de session | Signalé par le prototype (d), effet non mesuré |
| COM interne des bureaux virtuels | Lister, créer et changer de bureau | À définir | API publique `IVirtualDesktopManager` seule | Non essayé |
| Lecture des listes de raccourcis d'autres applications | Listes de raccourcis | À définir | Menu réduit : ouvrir, épingler, fermer | Non essayé |
