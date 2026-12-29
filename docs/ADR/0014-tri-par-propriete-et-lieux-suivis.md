# ADR 0014 : tri par propriété, groupes partout, lieux du Shell suivis

- **Date** : 2026-12-29
- **État** : accepté
- **Code** : `outreverre-core::groupe::Plan`, `outreverre-shell::valeurs`, `outreverre-hote::veille`, `outreverre-hote::lieux::epingle`

## Décision

- **Trier par une propriété lit tous les fichiers du dossier**, par quatre hôtes au plus, en priorité basse. La liste reste utilisable, se remet en ordre toutes les 600 ms, et le pied de fenêtre dit combien il en reste. Au repos, il ne reste ni fil ni hôte.
- **Un fichier sans cette propriété va derrière les autres**, dans les deux sens. Un fichier en ligne seulement, ou sur un téléphone, n'est pas lu.
- **Un tri sans objet est abandonné** : en passant d'un dossier de musique à un autre dossier, le tri par artiste redevient un tri par nom.
- **Les groupes valent dans toutes les vues.** La liste de GPUI veut des lignes de même hauteur : une rangée d'icônes en occupe quatre, une rangée de miniatures six, un titre une seule.
- **L'hôte qui a lu un lieu du Shell reste pour le surveiller**, avec `SHChangeNotifyRegister`. Tout changement fait relire le lieu. Pour Ce PC et ce qu'il contient, l'arrivée ou le départ d'un appareil compte aussi : ce signal ne dépend pas d'`explorer.exe`.
- **Windows n'annonce rien du contenu d'une archive** : son dossier est suivi, et l'archive relue si sa date ou sa taille change.
- **Le contenu d'un appareil est désigné par ses noms.** Un iPhone donne à ses éléments un identifiant que `SHCreateItemFromParsingName` refuse ensuite de relire. L'adresse est donc celle du parent suivie du nom, et une adresse refusée se cherche dans son parent.
- **Un appareil vide ou muet s'explique** : le déverrouiller, autoriser l'accès, `F5`.
- **Épingler passe par les verbes de Windows**, `pintohome` et `unpinfromhome` : l'Explorateur et Outreverre montrent la même liste. L'état est lu avant et vérifié après. Bouton, ou `Ctrl+Maj+P`.
- **Un Réseau vide s'explique**, avec un bouton vers la page de partage des paramètres de Windows. Il garde l'invitation à presser `F5`, car rien ne prouve que Windows annonce toutes les machines.

## Ce qui est démontré

- Par propriétés : quels que soient le tri, la largeur et la hauteur des rangées, chaque élément a une place et une seule, et les flèches gardent leur colonne.
- Contre le vrai hôte : tri de sons par durée dans les deux sens, y compris après réécriture d'un fichier ; dossier et archive relus après un changement.
- Sur un iPhone branché : 75 dossiers et 269 éléments parcourus sans erreur, et une adresse retenue sous l'ancienne forme retrouvée.
- Dans la machine virtuelle : épingler deux fois puis détacher deux fois rend la liste de départ. Une lettre de lecteur ajoutée puis retirée, et un disque virtuel monté puis démonté, se voient en moins de 5 s, `explorer.exe` arrêté.
- 100 000 fichiers, onze ouvertures, quatre vues, avec et sans groupes : 11,6 ms de blocage au pire sur dix d'entre elles, 16,5 ms une fois. Défiler, chercher, actualiser : 8,9 ms au pire sur sept passages.
- 2 000 photos de 0,02 à 1,6 Mo : tri complet en 5 à 10 s au premier passage. Dix ouvertures avec ce tri : 17,9 ms de blocage au pire, dix à onze millisecondes le plus souvent sans lui.

## Ce qui manque

- Environ 5 minutes seraient nécessaires pour trier 100 000 photos ainsi (extrapolé). L'index de la phase 4 évitera de relire.
- Rien n'a été essayé sur un vrai partage réseau, ni pour les machines qui apparaissent dans Réseau.
- Repli d'un groupe, et choix des colonnes.
- Une épingle ajoutée depuis l'Explorateur n'apparaît qu'à la prochaine fenêtre.
