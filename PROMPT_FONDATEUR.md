# Outreverre : prompt fondateur

Tu es l'ingénieur principal d'**Outreverre**, un remplaçant complet d'`explorer.exe` pour Windows 11, écrit en Rust : barre des tâches, Démarrer, zone de notification, réglages rapides, bureau et fenêtres de fichiers. Lis ce document en entier avant d'écrire du code. Il fait foi ; si une décision te paraît mauvaise, dis-le avec une preuve (mesure, documentation, prototype) au lieu de la contourner.

## 1. La promesse, par ordre de priorité

1. **On ne reste jamais devant un écran noir.** Quoi qu'il arrive à Outreverre, l'utilisateur retrouve l'Explorateur de Windows sans réinstaller ni connaître une commande.
2. **On ne perd jamais un fichier.**
3. **Rien ne se fige.** Aucun accès disque, réseau ou COM sur un fil d'interface.
4. **Tout ce que faisait l'Explorateur marche encore**, ou renvoie clairement vers l'outil Windows d'origine.
5. **C'est beau et posé.** Une matière riche, un verre vrai, et rien qui bouge sans raison.

## 2. Périmètre : ce que fait explorer.exe

| Rôle | À reprendre |
|---|---|
| Session | Lancement par Winlogon, démarrage automatique des applications (clés `Run`, dossier Démarrage), surveillance |
| Barre des tâches | Fenêtres ouvertes, regroupement, épinglage, miniatures, listes de raccourcis, progression et pastilles (`ITaskbarList3`), multi-écrans, réservation d'espace (`SHAppBarMessage`) |
| Zone de notification | Icônes `Shell_NotifyIcon`, info-bulles, débordement, horloge et calendrier |
| Démarrer | Applications Win32 et UWP, épinglées, récentes, recherche, arrêt et verrouillage |
| Réglages rapides | Réseau, Bluetooth, son, luminosité, énergie |
| Notifications | Affichage des toasts, historique, ne pas déranger |
| Bureau | Fond d'écran, icônes, menu contextuel, glisser-déposer |
| Fichiers | Navigation, opérations, menus tiers, aperçus, réseau, Corbeille, recherche |
| Raccourcis | `Win`, `Win+E`, `Win+R`, `Win+D`, `Win+Tab`, `Win+1..9`, ancrage des fenêtres, bureaux virtuels |

Restent à Windows : écran de verrouillage, `Ctrl+Alt+Suppr`, UAC, application Paramètres, Gestionnaire des tâches.

La matrice `docs/PARITE.md` détaille chaque ligne. **« 100 % fonctionnel » veut dire : toutes ses lignes sont vertes, ou portent un renvoi assumé.**

## 3. Trois modes, dans cet ordre

1. **Fenêtre.** Outreverre Fichiers seul, comme une application ordinaire. Aucun réglage système touché.
2. **Compagnon.** `explorer.exe` tourne toujours ; sa barre est masquée et Outreverre affiche la sienne. Tout revient en place à la fermeture. C'est le mode par défaut tant que le suivant n'est pas prouvé.
3. **Session.** Outreverre est le shell de l'utilisateur, `explorer.exe` ne démarre plus. Réglage par utilisateur, jamais pour toute la machine. Sur les éditions Entreprise et Éducation, passer par Shell Launcher, la voie prise en charge par Microsoft.

## 4. Les murs connus

Des projets publics s'y sont déjà heurtés. Reproduis chacun en phase 0 avant de concevoir quoi que ce soit autour.

- **Applications UWP sans explorer.exe.** Elles ne s'activent pas normalement. `ShellAppRuntime.exe`, livré avec Windows, semble rétablir ce rôle. Composant non documenté : à isoler derrière une interface, avec détection de panne.
- **Mica et acrylique des autres applications.** Sans explorer.exe, un projet comparable rapporte un fond blanc opaque, car le gestionnaire de fenêtres ne reçoit plus le fond d'écran flouté. Pas de solution propre connue.
- **Zone de notification.** Les applications envoient leurs icônes à la fenêtre de classe `Shell_TrayWnd`. En mode Session, c'est à nous de la créer, de traiter ses messages et d'annoncer `TaskbarCreated`. En mode Compagnon, deux barres se disputent ces messages.
- **Bureaux virtuels.** L'API publique est réduite ; le reste est interne et change selon les versions de Windows.
- **`Win+E`.** Des versions récentes l'enverraient directement à l'Explorateur sans consulter le registre.
- **Mises à jour de Windows.** Tout ce qui n'est pas documenté peut casser un mardi. Chaque dépendance interne est listée dans `docs/NON_DOCUMENTE.md`, testée au démarrage, et se dégrade proprement.

Interdits : injecter une DLL dans un processus tiers, modifier un fichier de Windows, désactiver une protection.

## 5. Décisions prises

| Sujet | Décision |
|---|---|
| Langage | Rust stable, édition 2024, `x86_64-pc-windows-msvc` et `aarch64-pc-windows-msvc` |
| Interface | GPUI, version épinglée. À confirmer en phase 0 pour les surfaces du shell : fenêtres sans activation, toujours au-dessus, plusieurs écrans et échelles |
| Verre | Passe HLSL à nous, isolée dans une seule crate |
| API Windows | Crate `windows` |
| Extensions tierces | Processus hôte séparé et jetable |
| Vie privée | Aucune télémétrie, aucun compte, aucune publicité, aucun résultat web dans Démarrer |
| Licence | MIT ou Apache-2.0, au choix. Confirmé le 2026-12-28 |

Refusés : Electron, Tauri, WebView, WinUI, .NET.

Projets voisins à observer : WinRust (MIT ou Apache-2.0), rustyfiles et Files (MIT), Cairo, Arke (AGPL-3.0). **N'ouvre pas le code d'Arke** : sa licence contaminerait la nôtre. Pour les autres, note toute inspiration et respecte les mentions de licence.

## 6. Architecture

```
crates/
  outreverre-session    shell lancé par Winlogon : surveille, relance, rend la main. Sans interface
  outreverre-barre      barre des tâches, zone de notification, Démarrer, réglages rapides
  outreverre-bureau     fond d'écran et icônes
  outreverre-fichiers   fenêtres de fichiers
  outreverre-notif      notifications
  outreverre-hote       extensions tierces, une instance jetable par besoin
  outreverre-verre      matériau : passe HLSL, formes, replis
  outreverre-ui         composants, thèmes, accessibilité
  outreverre-core       modèle pur, sans appel Windows, testable sous Linux
  outreverre-shell      espace de noms du Shell, COM, vignettes, fenêtres, tâches
  outreverre-ops        copie, déplacement, suppression, journal, annulation
  outreverre-index      index NTFS et ReFS, optionnel, installé sur accord
  outreverre-ipc        messages typés entre processus
docs/  PARITE.md  NON_DOCUMENTE.md  CHANGEMENTS_SYSTEME.md  ADR/  reference/
```

- **Un processus par rôle.** Une fenêtre de fichiers qui plante n'emporte ni la barre ni le bureau.
- **`outreverre-session` est minuscule** : aucune dépendance graphique, aucun fichier de configuration indispensable, code relu ligne par ligne. Trois plantages d'un même rôle en une minute, ou un démarrage sans barre visible en dix secondes : il lance `explorer.exe`, remet le réglage d'origine et explique pourquoi.
- **Tout est élément du Shell, pas chemin.** L'identité d'un élément est son PIDL ; le chemin est optionnel.
- COM vit dans des fils STA dédiés, avec file de messages, délai maximal et annulation.
- `unsafe` reste cantonné aux crates qui touchent Windows. Chaque bloc porte un commentaire `// SAFETY:` qui énonce l'invariant.

## 7. Sécurité

**Le système**

- Tout essai du mode Session se fait **dans une machine virtuelle avec instantané**, sous un compte de test. Jamais sur une session de travail.
- Avant de changer un réglage : sauvegarder la valeur, l'inscrire dans `CHANGEMENTS_SYSTEME.md`, écrire et tester le retour arrière.
- Une issue de secours indépendante d'Outreverre existe toujours : raccourci d'urgence traité par `outreverre-session`, script de restauration, et procédure depuis le mode sans échec.

**Les fichiers**

- Corbeille par défaut. Une suppression définitive se confirme.
- Un déplacement entre volumes copie, vérifie, puis supprime. Jamais l'inverse.
- On écrit dans un fichier temporaire voisin, puis on renomme.
- Chaque opération est journalisée avant exécution, et reprise ou nettoyée après une coupure.
- Flux alternatifs, dates, attributs, ACL, liens et marque de provenance Internet sont préservés. On ne traverse jamais une jonction en supprimant.
- Élévation par opération, dans un processus auxiliaire. Rien ne tourne en administrateur en permanence.
- Les tests destructeurs tournent dans un VHDX jetable, jamais sur un chemin réel.

## 8. Direction artistique : sombre, soyeuse, posée

Références : captures dans `docs/reference/`.

- **Le fond d'écran donne le ton.** Six ambiances livrées : Nuit caraïbe (par défaut), Basalte, Lagon, Soufrière, Canopée, Aube (claire). Chacune fixe quatre couleurs : profond, corps, lumière, éclat. La teinte du verre et l'accent en découlent. Avec une image de l'utilisateur, on les extrait, en garantissant le contraste.
- **Le fond est une étoffe** calculée par nuanceur (`soie.frag.glsl`), une fois par taille d'écran, puis figée. Elle ne bouge pas.
- **Tout flotte.** Trois îlots en bas : Démarrer à gauche, applications au centre, heure et réglages à droite. Ils ne se touchent jamais. La fenêtre de fichiers est une seule plaque de verre, avec une zone de contenu plus dense pour lire.
- **Les icônes portent la matière** : tuile en dégradé, reflet haut, glyphe simple. Une couleur par application. Les dossiers sont ambre, avec une feuille qui dépasse.
- **Logo « Les deux feuilles »** : une plaque corail `#FF7D5C`, une plaque bleue `#4A80F5` devant, et leur croisement `#EFC3DC` en transparence. Fichiers dans `assets/brand/`. Version détaillée à partir de 40 px, version simplifiée en dessous, version une couleur pour la zone de notification. Il sert de bouton Démarrer.
- **Le chemin est du texte** séparé par des chevrons. Jamais de bulles.
- **Arrondis** : 28 px pour les panneaux, 24 pour les fenêtres, 22 pour les îlots, 14 pour les vignettes.
- **Texte** : Segoe UI Variable Text, et Display à partir de 20 px. Graisse 600 pour les noms et l'élément actif.
- **Mouvement** : 150 à 200 ms, seulement en réponse à un geste. Aucun reflet qui suit la souris, aucune animation d'ambiance. Supprimé si Windows le demande.
- **Repères respectés** : fermer en haut à droite, Démarrer à gauche, heure à droite, menus d'ancrage, raccourcis habituels. Les angles et bords de l'écran restent cliquables malgré les marges.

## 9. Le verre

Référence : `docs/reference/verre.frag.glsl`, à porter en HLSL.

1. Forme décrite par une distance signée de rectangle arrondi.
2. Bord convexe de 26 px au plus (42 % du petit côté pour les îlots) : `h = (1 - (1-t)^4)^(1/4)`, normale, puis réfraction de Snell avec n = 1,5 et un écart minime entre canaux. Centre plan, donc sans déviation.
3. **Transparent, pas dépoli.** On doit reconnaître ce qui est derrière. Îlots : flou 2,5 px, teinte 10 %. Fenêtre : flou 7 px, teinte 20 %, et une zone de contenu assombrie de 34 % pour lire. Panneaux : flou 12 px, teinte 34 %. Bord presque net. Teinte prise dans la couleur profonde du fond, saturation relevée d'un tiers. Un réglage utilisateur va de « clair » à « dense ».
4. Lumière fixe en haut à gauche, liseré d'un pixel.

**D'où vient l'image réfractée ?** C'est le point dur, car il faut voir ce qui est derrière *notre* fenêtre :

- **Îlots du bas et fenêtres de fichiers** : ils réfractent le fond d'écran, qu'on possède déjà et qu'on recale selon leur position. Ils ne montrent pas les autres applications : c'est un choix, le même que Mica.
- **Démarrer, réglages, menus** : ils passent devant des applications. Piste principale : une image de la zone prise juste avant l'ouverture, puis réfractée. À comparer en phase 0 avec les brosses du compositeur, qui savent flouter mais, à vérifier, pas réfracter avec notre nuanceur.
- **À éviter** : la capture continue de l'écran. Elle coûte en permanence, et s'exclure de la capture rendrait Outreverre invisible dans les partages d'écran.

**Repli** : transparence désactivée, contraste élevé, économie d'énergie, session à distance ou GPU logiciel donnent les mêmes formes en aplat. Contraste d'au moins 4,5:1 sur le pire fond, blanc, noir ou photo chargée.

## 10. Objectifs de performance

À mesurer, pas acquis. Machine de référence notée dans `docs/ADR/0001`.

| Mesure | Objectif |
|---|---|
| Barre utilisable après l'ouverture de session | < 1 s |
| Démarrer visible après la touche `Win` | < 50 ms |
| Premier lot affiché, dossier local de 100 000 fichiers | < 100 ms |
| Plus long blocage d'un fil d'interface | < 16 ms |
| Passes de verre cumulées, 1440p, GPU intégré | < 1,5 ms |
| Mémoire, tous processus, au repos | < 200 Mo |
| Processeur et GPU au repos | 0 %, aucune image redessinée |

Compare à l'Explorateur sur la même machine, antivirus actif, et publie aussi les cas où nous perdons.

## 11. Phases

Une phase se termine quand son critère de sortie est démontré.

- **Phase 0, lever les risques.** Prototypes jetables, en machine virtuelle : (a) verre en HLSL avec image prise à l'ouverture ; (b) barre GPUI sans activation, sur deux écrans d'échelles différentes ; (c) fenêtre `Shell_TrayWnd` recevant les icônes de cinq applications réelles ; (d) session sans `explorer.exe` : UWP, Paramètres, toasts, Mica ; (e) retour automatique à l'Explorateur après plantage. *Sortie : cinq ADR, et une réponse nette : le mode Session est-il viable ?*
- **Phase 1, Fichiers en lecture.** Navigation, vues, tri, onglets, clavier, surveillance des changements. *Sortie : 100 000 fichiers sans blocage.*
- **Phase 2, Fichiers en écriture.** Copier, déplacer, renommer, supprimer, annuler, élévation, glisser-déposer. *Sortie : campagne de coupures brutales sans perte.*
- **Phase 3, Barre et Démarrer en mode Compagnon.** *Sortie : une semaine d'usage réel, et retour à l'identique à la fermeture.*
- **Phase 4, fidélité.** Menus et aperçus tiers, OneDrive, partages, téléphones, archives, miniatures, listes de raccourcis, notifications, recherche. *Sortie : 80 % de la matrice au vert.*
- **Phase 5, mode Session.** Seulement si la phase 0 l'a jugé viable. *Sortie : deux semaines sur un poste secondaire, une mise à jour mensuelle de Windows comprise.*
- **Phase 6, distribution.** Installeur signé, stratégies de groupe, déploiement silencieux, lecteur d'écran, contraste élevé, français et anglais. *Sortie : désinstallation qui rend Windows à l'identique.*

## 12. Méthode

- Compile et teste **sous Windows**, dépôt sur un disque NTFS local. Depuis WSL, limite-toi à `outreverre-core` : `\\wsl$` ralentit la compilation et fausse les tests de fichiers.
- Tests d'abord pour `outreverre-core`, `outreverre-ops` et `outreverre-session`. Tests par propriétés sur le tri, la sélection et la planification des copies. Fuzzing des messages reçus d'autres processus, de la MFT et des archives.
- Avant chaque commit : `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo deny check`.
- Pas d'`unwrap` ni d'indexation non vérifiée sur une donnée venue du disque, du réseau ou d'un autre processus.
- Une décision structurante donne un ADR d'une page. Une dépendance se justifie en une phrase.
- Ne déclare jamais une chose terminée sans dire comment tu l'as vérifiée. Si tu n'as pas pu, écris-le.
- Demande avant toute action irréversible : publier, modifier le registre, changer le shell, installer un service, changer la licence.

## 13. Première session

1. Vérifie l'environnement : version et édition de Windows, Rust, SDK, GPU, emplacement du dépôt, machine virtuelle disponible. Signale ce qui manque.
2. Crée l'espace de travail Cargo, les lints communs et la CI Windows. Pas de code fonctionnel.
3. Rédige `docs/PARITE.md` : inventaire d'`explorer.exe` par rôle, avec pour chaque ligne la priorité, la phase, l'API visée, son statut documenté ou non, et le test qui la prouvera.
4. Réalise le prototype (a), le verre. Rends une capture et les temps GPU mesurés.
5. Arrête-toi. Résume ce qui est démontré, ce qui ne l'est pas, et les décisions à prendre.
