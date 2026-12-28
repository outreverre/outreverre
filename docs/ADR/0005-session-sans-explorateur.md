# ADR 0005 : une session sans explorer.exe

- **Date** : 2026-12-28
- **État** : proposé, prototype (d) de la phase 0. Démontré, sauf Mica
- **Code** : `prototypes/session`, jetable. Machine : `outils/vm`

## Question

Que reste-t-il de Windows 11 quand `explorer.exe` ne démarre pas : applications UWP, Paramètres, notifications, Mica ?

## Ce qui est démontré

Windows 11 Entreprise 26H2 (évaluation), machine virtuelle sans réseau, compte local d'essai. Le shell est posé pour ce seul compte, par la valeur `Shell` de `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon`.

| Point | Sans rien de plus | Avec `ShellAppRuntime.exe` |
|---|---|---|
| Ouvrir la session, `explorer.exe` absent | Oui, barre visible 60 à 194 ms après le lancement | |
| Paramètres | **Échec** 0x80040900, après environ 45 s | S'ouvre |
| Calculatrice | **Échec**, même code | S'ouvre |
| Photos | **Échec**, même code | S'ouvre |
| Notification | **Acceptée par l'API, jamais affichée** | S'affiche |

![Paramètres, Photos et une notification, sans explorer.exe](0005-session/uwp-et-notification.png)

`ShellAppRuntime.exe` est livré avec Windows, dans `System32`. Le lancer dans la session suffit : aucun argument, aucun réglage. **Il n'est pas documenté.** Microsoft peut le changer à chaque mise à jour.

## Mica : pas de réponse

Le fond de Paramètres ne suit pas le fond d'écran dans cette machine, ni sans `explorer.exe`, ni avec. La couleur relevée est la même sur un fond bleu et sur un fond rouge. La machine virtuelle n'a pas de vrai GPU, donc l'essai ne permet pas de conclure. À refaire sur une vraie machine, ou avec une part du GPU donnée à la machine virtuelle.

## Ce que l'essai a montré en plus

- Le fond d'écran reste noir : c'est à nous de le peindre.
- Les notifications couvrent la barre tant que nous ne réservons pas sa place.
- Rien ne lance les applications du démarrage automatique : c'est à nous de le faire (SES-06 à SES-09).

## Ce qui n'est pas démontré

- Shell Launcher, la voie prise en charge par Microsoft, prévue sur Entreprise et Éducation.
- Les éditions Professionnel et Famille.
- Une mise à jour mensuelle de Windows, le verrouillage, plusieurs écrans, la recherche et les sélecteurs de fichiers.
