# ADR 0006 : revenir à l'Explorateur après un plantage

- **Date** : 2026-12-28
- **État** : proposé, prototype (e) de la phase 0. Démontré, avec un trou connu
- **Code** : `prototypes/session`, jetable, module `garde`

## Question

Si la barre plante en mode Session, l'Explorateur revient-il tout seul ?

## Ce qui est démontré

Même machine que l'[ADR 0005](0005-session-sans-explorateur.md). Un programme sans interface, le surveillant, est le shell de la session et lance la barre.

| Panne provoquée | Résultat |
|---|---|
| La barre plante 4 s après chaque lancement | Relancée deux fois. Au troisième plantage, barre de l'Explorateur visible en 338 ms |
| La barre tourne sans jamais s'afficher | Abandon au bout de 10 s, puis Explorateur visible en 332 ms |
| Le surveillant est tué, la barre vit | La barre rend la main, Explorateur visible en 394 ms |
| Redémarrage normal | Le réglage reste en place, notre barre revient |

Un passage par panne. À chaque retour, la valeur `Shell` d'origine est rétablie et le bureau est complet.

**L'ordre compte** : rétablir le réglage, puis lancer `explorer.exe`. Le surveillant fait toujours les deux dans cet ordre. L'ordre inverse n'a pas été essayé.

## Le trou

**Winlogon ne relance pas notre shell quand il est tué.** Avec le surveillant et la barre tués ensemble, il ne restait ni barre ni bureau, et rien n'était revenu dix secondes après. C'est l'écran noir que le projet promet d'éviter. Aucun de nos deux programmes ne peut le couvrir, puisqu'ils sont morts.

Pistes à essayer avant la phase 5 : Shell Launcher, qui sait relancer un shell arrêté, ou une tâche planifiée qui vérifie qu'un shell tourne.

## Décision proposée

- Surveillance croisée : le surveillant surveille la barre, la barre surveille le surveillant.
- Ne pas livrer le mode Session tant que la mort des deux n'est pas couverte.

## Le mode Session est-il viable ?

**Oui, sous trois conditions.** Les cinq prototypes de la phase 0 ont leur réponse, et rien de bloquant n'est apparu. Il faut :

1. couvrir la mort simultanée du surveillant et de la barre ;
2. accepter une dépendance à `ShellAppRuntime.exe`, non documenté, testée à chaque démarrage, avec retour à l'Explorateur si elle manque ;
3. vérifier Mica sur un vrai GPU, et le tout sur les éditions Professionnel et Famille.

L'ordre du plan ne change pas : le mode Session reste en phase 5, après le mode Compagnon.
