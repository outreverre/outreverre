# Matrice de parité avec explorer.exe

Cette matrice dit ce que « 100 % fonctionnel » veut dire : toutes les lignes sont vertes, ou portent un renvoi assumé vers l'outil Windows d'origine.

**Provenance.** Inventaire dressé à partir du prompt fondateur et de la connaissance des API Windows. Les statuts « documenté » n'ont pas encore été revérifiés un par un dans Microsoft Learn, et seules les lignes en couleur ont été essayées. Une ligne se corrige dès qu'un prototype la contredit.

**Priorité.** P0 : sans elle, on ne peut pas utiliser le rôle. P1 : usage quotidien. P2 : usage occasionnel.
**Statut de l'API.** D : documentée. P : partiellement documentée, ou documentée mais au comportement interne. N : non documentée, donc à inscrire dans [NON_DOCUMENTE.md](NON_DOCUMENTE.md).
**État.** ⬜ à faire, 🟡 en cours, 🟢 prouvé par son test, ↗ renvoi assumé.
**Phase.** Celle où la ligne doit passer au vert. « 0 puis 5 » : un prototype en phase 0, le produit en phase 5.

## 1. Session (SES)

| N° | Fonction | Prio | Phase | API visée | Statut | Test qui la prouve | État |
|---|---|---|---|---|---|---|---|
| SES-01 | Être lancé comme shell de l'utilisateur | P0 | 0 puis 5 | Shell Launcher (`WESL_UserSetting`) sur Entreprise, Éducation et IoT Entreprise ; valeur `Shell` par utilisateur ailleurs | D / P | En VM, ouvrir la session de test : barre visible en moins de 10 s, `explorer.exe` absent | ⬜ |
| SES-02 | Rendre la main à l'Explorateur après trois plantages en une minute | P0 | 0 puis 5 | `CreateProcessW`, attente sur les descripteurs de processus | D | Tuer un rôle trois fois : Explorateur affiché, réglage d'origine rétabli, message expliqué | ⬜ |
| SES-03 | Rendre la main si aucune barre n'est visible en dix secondes | P0 | 5 | Événement nommé, minuterie | D | Barre remplacée par un programme qui se bloque : Explorateur affiché en moins de 15 s | ⬜ |
| SES-04 | Raccourci d'urgence | P0 | 5 | `RegisterHotKey` dans `outreverre-session` | D | Barre et bureau figés : le raccourci ramène l'Explorateur | ⬜ |
| SES-05 | Restauration depuis le mode sans échec | P0 | 5 | Script autonome, sans Outreverre | D | En VM, binaires d'Outreverre supprimés : le script rend une session normale | ⬜ |
| SES-06 | Démarrage automatique : clés `Run` et `RunOnce` | P0 | 5 | Registre, `CreateProcessW` | D | Dix entrées de test, machine et utilisateur, 32 et 64 bits : chacune lancée une seule fois | ⬜ |
| SES-07 | Démarrage automatique : dossiers Démarrage | P0 | 5 | `SHGetKnownFolderPath`, `ShellExecuteExW` | D | Raccourcis des deux dossiers lancés une fois | ⬜ |
| SES-08 | Respecter les entrées désactivées dans le Gestionnaire des tâches | P1 | 5 | Clé `StartupApproved` | N | Entrée désactivée dans le Gestionnaire : non lancée | ⬜ |
| SES-09 | Tâches de démarrage des applications empaquetées | P1 | 5 | Extension `windows.startupTask` | P | Application de test empaquetée lancée à l'ouverture | ⬜ |
| SES-10 | Arrêt, redémarrage, veille, déconnexion | P0 | 3 | `ExitWindowsEx`, `SetSuspendState`, `WM_QUERYENDSESSION` | D | Chaque action, avec un document non enregistré ouvert | ⬜ |
| SES-11 | Verrouillage et changement d'utilisateur | P0 | 3 | `LockWorkStation`, `WTSDisconnectSession` | D | Verrouiller puis revenir : barre intacte | ⬜ |
| SES-12 | Activer des applications UWP sans explorer.exe | P0 | 0 puis 5 | `IApplicationActivationManager`, `ShellAppRuntime.exe` | N | Calculatrice, Paramètres et Photos ouverts en VM | ⬜ |
| SES-13 | Annoncer que le shell est prêt | P1 | 5 | Événement attendu par l'ouverture de session | N | Pas d'écran d'attente prolongé, mesuré à l'ouverture | ⬜ |

## 2. Barre des tâches (BAR)

| N° | Fonction | Prio | Phase | API visée | Statut | Test qui la prouve | État |
|---|---|---|---|---|---|---|---|
| BAR-01 | Lister les fenêtres ouvertes | P0 | 3 | `EnumWindows`, `SetWinEventHook`, `DWMWA_CLOAKED` | D | Comparaison avec la barre de Windows sur 20 applications | ⬜ |
| BAR-02 | Suivre ouverture, fermeture, titre, icône, activation | P0 | 3 | `RegisterShellHookWindow`, `WM_GETICON` avec délai | P | Mille ouvertures et fermetures : aucune entrée orpheline | ⬜ |
| BAR-03 | Activer, réduire, restaurer d'un clic | P0 | 3 | `SetForegroundWindow`, `ShowWindowAsync` | D | Application figée au premier plan : la barre répond | ⬜ |
| BAR-04 | Regrouper par application | P0 | 3 | `PKEY_AppUserModel_ID`, `GetApplicationUserModelId` | D | Fenêtres Win32, UWP et applications web groupées comme sous Windows | ⬜ |
| BAR-05 | Épingler et réordonner | P0 | 3 | Modèle propre à Outreverre | D | Ordre conservé après redémarrage | ⬜ |
| BAR-06 | Reprendre les épingles existantes de Windows | P2 | 3 | Dossier et clé `Taskband` | N | Import d'une barre de dix épingles | ⬜ |
| BAR-07 | Miniatures au survol | P1 | 3 | `DwmRegisterThumbnail` | D | Vidéo en lecture visible dans la miniature | ⬜ |
| BAR-08 | Boutons dans la miniature | P2 | 4 | `ITaskbarList3::ThumbBarAddButtons`, reçu par messages | N | Lecteur multimédia piloté depuis la miniature | ⬜ |
| BAR-09 | Progression sur l'icône | P1 | 4 | `ITaskbarList3::SetProgressValue`, côté réception | N | Copie de fichiers et téléchargement suivis | ⬜ |
| BAR-10 | Pastille superposée | P1 | 4 | `SetOverlayIcon`, côté réception | N | Messagerie avec messages non lus | ⬜ |
| BAR-11 | Badges des applications UWP | P2 | 4 | `BadgeUpdateManager`, côté réception | N | Badge numérique affiché puis effacé | ⬜ |
| BAR-12 | Listes de raccourcis | P1 | 4 | `ICustomDestinationList` pour écrire ; lecture interne | N | Fichiers récents d'un éditeur, tâches d'un navigateur | ⬜ |
| BAR-13 | Clignotement d'une fenêtre qui réclame l'attention | P1 | 3 | `HSHELL_FLASH` | D | `FlashWindowEx` depuis une application de test | ⬜ |
| BAR-14 | Réserver l'espace en bas de l'écran | P0 | 3 | `SHAppBarMessage` ; en mode Session, `SPI_SETWORKAREA` | D | Fenêtre agrandie : elle s'arrête au-dessus des îlots | ⬜ |
| BAR-15 | Servir les barres d'application tierces | P2 | 5 | Réception des `ABM_*` par `Shell_TrayWnd` | N | Barre tierce ancrée en haut, zone de travail juste | ⬜ |
| BAR-16 | Plusieurs écrans, échelles différentes | P0 | 0 puis 3 | `EnumDisplayMonitors`, DPI par moniteur v2 | D | Écrans à 100 % et 150 %, débranchés et rebranchés | ⬜ |
| BAR-17 | S'effacer devant le plein écran | P0 | 3 | `ABN_FULLSCREENAPP`, `SHQueryUserNotificationState` | D | Vidéo et jeu en plein écran, sur chaque écran | ⬜ |
| BAR-18 | Masquage automatique | P2 | 3 | `ABM_SETAUTOHIDEBAR` | D | Révélation au bord, aucun vol de focus | ⬜ |
| BAR-19 | Ne jamais prendre le focus | P0 | 0 puis 3 | `WS_EX_NOACTIVATE`, `WM_MOUSEACTIVATE` | D | Saisie dans un éditeur pendant des clics sur la barre | ⬜ |
| BAR-20 | Masquer la barre de Windows, puis la rendre | P0 | 3 | `ShowWindow` sur `Shell_TrayWnd`, `ABM_SETSTATE` | P | Outreverre tué brutalement : barre de Windows revenue à l'identique | ⬜ |
| BAR-21 | Afficher le Bureau dans l'angle | P2 | 3 | `IShellDispatch4::ToggleDesktop` ; à nous en mode Session | P | Aller et retour sans changer l'ordre des fenêtres | ⬜ |
| BAR-22 | Glisser un fichier sur une application | P2 | 4 | `IDropTarget` | D | Survol prolongé : la fenêtre s'ouvre et reçoit le fichier | ⬜ |

## 3. Zone de notification (ZON)

| N° | Fonction | Prio | Phase | API visée | Statut | Test qui la prouve | État |
|---|---|---|---|---|---|---|---|
| ZON-01 | Recevoir les icônes des applications | P0 | 0 puis 3 | Classe `Shell_TrayWnd`, `WM_COPYDATA` | N | Cinq applications réelles, 32 et 64 bits | ⬜ |
| ZON-02 | Annoncer la barre aux applications déjà lancées | P0 | 0 puis 3 | Message enregistré `TaskbarCreated` | D | Icônes revenues après relance d'Outreverre | ⬜ |
| ZON-03 | Clics, menus, clavier, versions 0 à 4 | P0 | 3 | `NIN_*`, `NOTIFYICON_VERSION_4` | D | Menu contextuel ouvert au bon endroit et refermé au clic extérieur | ⬜ |
| ZON-04 | Info-bulles | P1 | 3 | `NIF_TIP`, `NIF_SHOWTIP` | D | Texte mis à jour en direct | ⬜ |
| ZON-05 | Position d'une icône | P1 | 3 | Réponse à `Shell_NotifyIconGetRect` | N | Panneau d'une application ouvert au-dessus de son icône | ⬜ |
| ZON-06 | Débordement et choix des icônes visibles | P1 | 3 | Modèle propre à Outreverre | D | Choix conservé après redémarrage | ⬜ |
| ZON-07 | Retirer les icônes d'une application morte | P1 | 3 | `IsWindow`, attente du processus | D | Processus tué : icône retirée sans survol | ⬜ |
| ZON-08 | Bulles anciennes `NIF_INFO` | P1 | 4 | `Shell_NotifyIcon`, côté réception | N | Bulle convertie en notification | ⬜ |
| ZON-09 | Horloge | P0 | 3 | `GetLocalTime`, `GetDateFormatEx`, `WM_TIMECHANGE` | D | Changement d'heure et de fuseau ; aucun réveil inutile entre deux minutes | ⬜ |
| ZON-10 | Calendrier | P1 | 3 | `GetCalendarInfoEx` | D | Premier jour de semaine selon la région | ⬜ |
| ZON-11 | Indicateur de langue de saisie | P1 | 3 | `ITfInputProcessorProfileMgr`, `Win+Espace` | P | Bascule entre deux claviers suivie | ⬜ |
| ZON-12 | Indicateurs micro, caméra, position | P1 | 4 | Clé `CapabilityAccessManager` | N | Appel vidéo : indicateur affiché puis retiré | ⬜ |

## 4. Démarrer (DEM)

| N° | Fonction | Prio | Phase | API visée | Statut | Test qui la prouve | État |
|---|---|---|---|---|---|---|---|
| DEM-01 | Ouvrir par la touche `Win` ou le bouton, en moins de 50 ms | P0 | 3 | Crochet clavier `WH_KEYBOARD_LL` | P | Mesure de la touche à l'image, médiane et 95e centile | ⬜ |
| DEM-02 | Applications Win32 et UWP | P0 | 3 | Dossier `shell:AppsFolder`, `IShellItem` | D | Même liste que `Get-StartApps` | ⬜ |
| DEM-03 | Lancer, en administrateur, à un emplacement | P0 | 3 | `ShellExecuteExW`, `runas` | D | Win32, UWP, et refus de l'invite UAC | ⬜ |
| DEM-04 | Suivre installations et désinstallations | P1 | 3 | `SHChangeNotifyRegister`, `PackageCatalog` | D | Application installée visible sans relance | ⬜ |
| DEM-05 | Épingler et ranger | P1 | 3 | Modèle propre à Outreverre | D | Ordre conservé | ⬜ |
| DEM-06 | Applications et fichiers récents | P1 | 4 | `FOLDERID_Recent`, `IApplicationDocumentLists` | D | Fichier ouvert puis visible ; option pour tout couper | ⬜ |
| DEM-07 | Recherche d'applications et de réglages, locale | P0 | 3 | Index en mémoire ; adresses `ms-settings:` | D | Résultat à chaque frappe, aucune requête réseau observée | ⬜ |
| DEM-08 | Recherche de fichiers | P1 | 4 | Windows Search (`ISearchQueryHelper`), puis `outreverre-index` | D | Résultats comparés à ceux de l'Explorateur | ⬜ |
| DEM-09 | Compte, verrouillage, arrêt | P0 | 3 | Voir SES-10 et SES-11 | D | Voir SES-10 | ⬜ |
| DEM-10 | Désinstaller une application | P2 | 4 | Renvoi vers `ms-settings:appsfeatures` | D | La page s'ouvre | ⬜ |
| DEM-11 | Menu `Win+X` | P1 | 3 | Liste propre à Outreverre, outils de Windows | D | Chaque entrée ouvre son outil | ⬜ |

## 5. Réglages rapides (REG)

| N° | Fonction | Prio | Phase | API visée | Statut | Test qui la prouve | État |
|---|---|---|---|---|---|---|---|
| REG-01 | Volume et muet | P0 | 3 | `IAudioEndpointVolume` | D | Synchronisé avec les touches du clavier | ⬜ |
| REG-02 | Choisir la sortie audio | P1 | 3 | `IMMDeviceEnumerator` pour lister ; changement par interface interne | N | Bascule entre haut-parleurs et casque | ⬜ |
| REG-03 | Volume par application | P2 | 4 | `IAudioSessionManager2` | D | Deux applications réglées séparément | ⬜ |
| REG-04 | Wi-Fi : état, liste, connexion | P0 | 3 | `WlanGetAvailableNetworkList2`, `WlanConnect` | D | Réseau connu, nouveau, d'entreprise ; autorisation de localisation refusée | ⬜ |
| REG-05 | Ethernet et état d'Internet | P0 | 3 | `INetworkListManager` | D | Câble débranché : icône juste en moins de 2 s | ⬜ |
| REG-06 | VPN | P2 | 4 | `RasDialW`, renvoi vers Paramètres | D | Profil Windows connecté ; VPN tiers renvoyé à son application | ⬜ |
| REG-07 | Bluetooth : allumer, éteindre | P1 | 3 | `Windows.Devices.Radios` | D | Bascule suivie dans Paramètres | ⬜ |
| REG-08 | Bluetooth : appareils | P2 | 4 | `DeviceInformation`, renvoi pour l'association | D | Casque connu reconnecté | ⬜ |
| REG-09 | Luminosité interne | P0 | 3 | WMI `WmiMonitorBrightnessMethods` | D | Curseur et touches du clavier synchronisés | ⬜ |
| REG-10 | Luminosité des écrans externes | P2 | 4 | `SetMonitorBrightness` (DDC/CI) | D | Écran compatible réglé ; écran incompatible masqué | ⬜ |
| REG-11 | Batterie et économie d'énergie | P0 | 3 | `GetSystemPowerStatus`, `RegisterPowerSettingNotification` | D | Débrancher : icône et estimation à jour | ⬜ |
| REG-12 | Éclairage nocturne | P1 | 4 | Donnée interne du registre | N | Bascule visible ; sinon renvoi vers `ms-settings:nightlight` | ⬜ |
| REG-13 | Mode avion | P1 | 4 | Interface interne | N | Toutes les radios coupées ; sinon renvoi | ⬜ |
| REG-14 | Projeter, `Win+P` | P1 | 3 | `SetDisplayConfig` | D | Quatre modes sur deux écrans | ⬜ |
| REG-15 | Contrôle du média en cours | P2 | 4 | `GlobalSystemMediaTransportControlsSessionManager` | D | Lecture suspendue depuis le panneau | ⬜ |

## 6. Notifications (NOT)

| N° | Fonction | Prio | Phase | API visée | Statut | Test qui la prouve | État |
|---|---|---|---|---|---|---|---|
| NOT-01 | Lire les notifications des applications | P0 | 4 | `UserNotificationListener`, sur autorisation | D | Notifications de trois applications reçues | ⬜ |
| NOT-02 | Afficher un toast sans explorer.exe | P0 | 0 puis 5 | Hôte interne de Windows | N | En VM, toast visible en mode Session | ⬜ |
| NOT-03 | Boutons et réponse dans la notification | P1 | 4 | Activation COM de l'application émettrice | N | Réponse envoyée depuis une messagerie | ⬜ |
| NOT-04 | Historique | P1 | 4 | `UserNotificationListener::GetNotificationsAsync` | D | Effacement répercuté dans Windows | ⬜ |
| NOT-05 | Ne pas déranger | P1 | 4 | État interne | N | Aucun toast pendant l'activation ; sinon renvoi | ⬜ |

## 7. Bureau (BUR)

| N° | Fonction | Prio | Phase | API visée | Statut | Test qui la prouve | État |
|---|---|---|---|---|---|---|---|
| BUR-01 | Fond d'écran, un par écran | P0 | 3 | `IDesktopWallpaper` ; fenêtre propre en mode Session | D | Deux écrans, deux images ; changement depuis Paramètres suivi | ⬜ |
| BUR-02 | Ambiances d'Outreverre | P1 | 3 | Nuanceur de soie, figé | D | Aucun redessin au repos | ⬜ |
| BUR-03 | Icônes, position conservée | P0 | 3 | `FOLDERID_Desktop`, `IShellFolder` | D | Positions gardées après changement de résolution | ⬜ |
| BUR-04 | Bureau public et icônes système | P1 | 3 | Espace de noms du Shell | D | Corbeille et Ce PC affichés selon les réglages | ⬜ |
| BUR-05 | Menu contextuel | P0 | 3 | `IContextMenu`, `CDefFolderMenu_Create2` | D | Menu Nouveau et entrées tierces, dans l'hôte | ⬜ |
| BUR-06 | Glisser-déposer | P0 | 3 | `IDropTarget`, `DoDragDrop` | D | Depuis un navigateur, une archive, une messagerie | ⬜ |
| BUR-07 | Répondre aux programmes qui cherchent le bureau | P2 | 5 | Classes `Progman` et `WorkerW` | N | Partage d'écran et fond animé tiers en mode Session | ⬜ |

## 8. Fichiers (FIC)

| N° | Fonction | Prio | Phase | API visée | Statut | Test qui la prouve | État |
|---|---|---|---|---|---|---|---|
| FIC-01 | Parcourir tout l'espace de noms du Shell | P0 | 1 | `IShellItem2`, `IEnumShellItems`, PIDL | D | Ce PC, bibliothèques, réseau, téléphone, archive | 🟢 |
| FIC-02 | 100 000 fichiers sans blocage | P0 | 1 | `GetFileInformationByHandleEx`, voie rapide pour les disques locaux | D | Premier lot en moins de 100 ms, aucun blocage au-delà de 16 ms | 🟢 |
| FIC-03 | Vues détails, liste, icônes, vignettes | P0 | 1 | Modèle propre à Outreverre | D | Changement de vue sans perte de sélection | 🟢 |
| FIC-04 | Tri, groupes, filtres | P0 | 1 | `StrCmpLogicalW`, `IPropertyStore` | D | Tests par propriétés : ordre total et stable | 🟢 |
| FIC-05 | Colonnes de propriétés | P1 | 1 | `IPropertySystem` | D | Photos, musique et documents comparés à l'Explorateur | 🟢 |
| FIC-06 | Onglets et plusieurs fenêtres | P1 | 1 | Modèle propre à Outreverre | D | Cinquante onglets, restaurés après relance | 🟢 |
| FIC-07 | Chemin cliquable et saisie | P0 | 1 | `SHParseDisplayName` | D | Chemin long, UNC, `shell:`, variable d'environnement | 🟢 |
| FIC-08 | Tout au clavier | P0 | 1 | Raccourcis habituels | D | Parcours complet sans souris | 🟢 |
| FIC-09 | Suivre les changements | P0 | 1 | `ReadDirectoryChangesExW`, `SHChangeNotifyRegister` | D | Dix mille créations en rafale : vue exacte | 🟢 |
| FIC-10 | Icônes et vignettes | P0 | 1 | `IShellItemImageFactory`, dans l'hôte | D | Extension défaillante : l'hôte tombe, pas la fenêtre | 🟢 |
| FIC-11 | Accès rapide et favoris | P1 | 1 | `FOLDERID_QuickAccess` et liste propre | P | Épingles de l'Explorateur reprises | 🟢 |
| FIC-12 | Ouvrir, ouvrir avec | P0 | 1 | `ShellExecuteExW`, `SHOpenWithDialog` | D | Type inconnu : dialogue de Windows affiché | 🟢 |
| FIC-13 | Copier et déplacer | P0 | 2 | `CopyFile2`, `IFileOperation` hors disque local | D | Coupures brutales dans un VHDX : aucune perte | 🟡 |
| FIC-14 | Conserver flux, dates, attributs, ACL, liens | P0 | 2 | `BackupRead`, `SetNamedSecurityInfoW` | D | Comparaison octet et métadonnées, avant et après | 🟡 |
| FIC-15 | Renommer, en série aussi | P0 | 2 | `SetFileInformationByHandle` | D | Permutation de noms, casse seule, échec au milieu | 🟡 |
| FIC-16 | Corbeille | P0 | 2 | `IFileOperation`, `FOFX_RECYCLEONDELETE` | D | Restauration ; volume sans Corbeille : confirmation | 🟡 |
| FIC-17 | Suppression définitive | P0 | 2 | `FileDispositionInfoEx`, sans suivre les jonctions | D | Jonction vers un dossier témoin : témoin intact | 🟡 |
| FIC-18 | Annuler et rétablir | P0 | 2 | Journal d'`outreverre-ops` | D | Suites aléatoires d'opérations, puis retour à l'état initial | 🟡 |
| FIC-19 | Conflits, pause, reprise, file | P0 | 2 | Modèle propre à Outreverre | D | Fichier verrouillé, disque plein, réseau coupé | 🟡 |
| FIC-20 | Élévation par opération | P0 | 2 | `ShellExecuteExW`, `runas`, processus auxiliaire | D | Copie dans `Program Files` ; UAC refusé | 🟡 |
| FIC-21 | Presse-papiers et glisser-déposer | P0 | 2 | `IDataObject`, `CFSTR_*`, fichiers virtuels | D | Échanges avec l'Explorateur, une messagerie, une archive | 🟡 |
| FIC-22 | Nouveau fichier ou dossier | P0 | 2 | Clés `ShellNew` | D | Modèles Office présents | 🟡 |
| FIC-23 | Menus contextuels tiers classiques | P0 | 4 | `IContextMenu3`, dans l'hôte | D | 7-Zip, antivirus et extension défaillante | ⬜ |
| FIC-24 | Menus contextuels modernes | P1 | 4 | `IExplorerCommand`, manifeste d'application | P | Terminal et applications empaquetées | ⬜ |
| FIC-25 | Volet d'aperçu | P1 | 4 | `IPreviewHandler`, dans l'hôte | D | PDF, Word et aperçu qui se fige | ⬜ |
| FIC-26 | Propriétés | P0 | 4 | `SHObjectProperties` | D | Onglets Sécurité et Versions précédentes présents | ⬜ |
| FIC-27 | OneDrive et fichiers à la demande | P0 | 4 | Attributs `FILE_ATTRIBUTE_RECALL_*`, Cloud Files | D | Parcourir et trier sans déclencher de téléchargement | ⬜ |
| FIC-28 | Partages réseau et lecteurs | P0 | 4 | `WNetAddConnection2W`, `NetShareEnum` | D | Serveur éteint : annulation immédiate | ⬜ |
| FIC-29 | Téléphones et appareils photo | P1 | 4 | WPD par l'espace de noms du Shell | D | Copie de photos depuis Android et iPhone | ⬜ |
| FIC-30 | Archives | P1 | 4 | Espace de noms du Shell | D | ZIP parcouru et extrait ; archive piégée refusée | ⬜ |
| FIC-31 | Recherche dans un dossier | P0 | 4 | Windows Search, puis `outreverre-index` | D | Résultats progressifs, annulables | ⬜ |
| FIC-32 | Disques : éjecter, formater | P1 | 4 | `CM_Request_Device_EjectW`, `SHFormatDrive` | D | Clé USB occupée : raison affichée | ⬜ |
| FIC-33 | Menu Partager | P2 | 4 | `DataTransferManager` par fenêtre | D | Partage vers une application installée | ⬜ |
| FIC-34 | Boîtes Ouvrir et Enregistrer des applications | P2 | 4 | Fournies par Windows | D | ↗ Restent celles de Windows ; vérifiées en mode Session | ⬜ |
| FIC-35 | Être ouvert à la place de l'Explorateur | P1 | 4 | Verbe par défaut de `Folder` ; `SHOpenFolderAndSelectItems` reste interne | N | « Afficher dans le dossier » depuis un navigateur | ⬜ |
| FIC-36 | Avertissement sur les fichiers d'Internet | P0 | 2 | `IAttachmentExecute`, flux `Zone.Identifier` | D | Marque conservée par copie, avertissement à l'ouverture | ⬜ |

## 9. Raccourcis et fenêtres (RAC)

| N° | Fonction | Prio | Phase | API visée | Statut | Test qui la prouve | État |
|---|---|---|---|---|---|---|---|
| RAC-01 | `Win` seule | P0 | 3 | `WH_KEYBOARD_LL` | P | N'interfère avec aucune combinaison ; bureau à distance | ⬜ |
| RAC-02 | `Win+E` | P0 | 3 | Crochet clavier, faute de clé fiable | P | Ouvre Outreverre en mode Compagnon ; crochet retiré à la fermeture | ⬜ |
| RAC-03 | `Win+R` | P0 | 3 | Dialogue propre, `ShellExecuteExW` | D | Historique, arguments, chemins, élévation | ⬜ |
| RAC-04 | `Win+D`, `Win+M` | P0 | 3 | Voir BAR-21 | P | Aller et retour | ⬜ |
| RAC-05 | `Win+Tab` et vue des tâches | P1 | 5 | `DwmRegisterThumbnail`, bureaux internes | N | Choix d'une fenêtre sur un autre bureau | ⬜ |
| RAC-06 | `Alt+Tab` | P0 | 0 puis 5 | Fourni par le système ; à vérifier sans explorer.exe | P | En VM, session sans Explorateur | ⬜ |
| RAC-07 | `Win+1` à `Win+9` | P1 | 3 | `RegisterHotKey` ou crochet | D | Lance, active, puis fait défiler les fenêtres | ⬜ |
| RAC-08 | Ancrage par `Win+flèches` et menus d'ancrage | P0 | 0 puis 5 | Système ; à refaire si absent en mode Session | P | En VM : moitiés, quarts, passage d'un écran à l'autre | ⬜ |
| RAC-09 | Bureaux virtuels : créer, changer, déplacer | P1 | 4 | `IVirtualDesktopManager` ; le reste est interne | N | Trois versions de Windows ; repli propre sur la quatrième | ⬜ |
| RAC-10 | `Win+V`, `Win+.`, `Win+Maj+S`, `Win+L` | P1 | 0 puis 5 | Fournis par Windows ; à vérifier sans explorer.exe | P | En VM, chacun répond | ⬜ |
| RAC-11 | Touches de volume, luminosité, média | P0 | 0 puis 5 | `WM_APPCOMMAND`, `HSHELL_APPCOMMAND` | D | Indicateur affiché, action faite une seule fois | ⬜ |
| RAC-12 | Raccourcis attachés aux fichiers `.lnk` | P2 | 5 | `IShellLinkW::GetHotkey` | D | Raccourci du Bureau en mode Session | ⬜ |

## 10. Restent à Windows

Écran de verrouillage, `Ctrl+Alt+Suppr`, UAC, application Paramètres, Gestionnaire des tâches. Outreverre y renvoie, et la phase 0 vérifie qu'ils s'ouvrent sans explorer.exe.
