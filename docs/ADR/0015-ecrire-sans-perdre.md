# 0015 : écrire sur le disque sans rien perdre

- **État** : accepté pour la copie, le déplacement, le renommage et la suppression définitive. La fenêtre de fichiers s'en sert.
- **Code** : `outreverre-ops`, `outreverre-travail`, et `fenetre/ecriture.rs` dans `outreverre-fichiers`

## Décision

- **Un journal par opération, inscrit avant d'agir.** Les gestes sont notés par lots de 64, avec une somme de contrôle par note. Une fin de journal abîmée est coupée à la dernière note saine.
- **Un fichier se copie sous un nom temporaire voisin**, puis prend sa place d'un seul geste. On ne voit jamais un fichier à moitié écrit sous son vrai nom.
- **Entre deux volumes, la source ne part qu'à la fin** : copie, inscription sur le disque, relecture sans cache et comparaison de chaque flux, mise en place, puis effacement. La source est tenue pendant ce temps : personne ne peut y écrire.
- **Une jonction ou un lien se copie et s'efface lui-même.** Ce qu'il montre n'est jamais touché.
- **Après une coupure**, la reprise efface ses fichiers temporaires et propose de continuer. Elle regarde le disque au lieu de croire que la dernière note est à jour. Un renommage en série revient au contraire aux noms d'avant. Une suppression s'arrête là.
- **Le journal est ouvert sans partage** : s'il s'ouvre, celui qui l'écrivait est mort.
- **Renommer une série permet d'échanger des noms.** Au premier refus, tout revient.
- **Un disque entier ne s'efface pas.**
- **Annuler lit le journal** et fait les gestes contraires, dans l'ordre inverse. L'annulation a son propre journal : l'annuler rétablit. Ce qu'une copie a créé va à la Corbeille, jamais au néant. Un fichier remplacé ne peut pas revenir, et la fenêtre le dit.
- **La Corbeille passe par Windows**, dans l'hôte jetable. Quand elle ne peut pas prendre un élément, Windows l'effacerait pour de bon : on l'en empêche, et la fenêtre demande.
- **Le travail se fait dans un programme à part**, `outreverre-travail`. Si la fenêtre se ferme, il finit, sans rien remplacer et en laissant de côté ce qui demanderait une réponse.
- **Dans la fenêtre, Entrée prend toujours le choix qui ne perd rien** : garder les deux, ne pas supprimer. Échap arrête. Une touche tenue ne répond pas à une question.
- **Les questions et l'avancement se montrent sous la liste**, jamais par-dessus : on peut continuer à parcourir. Une opération de moins de 0,4 s ne montre rien.
- **L'historique appartient à une fenêtre.** Une annulation attend la fin de la précédente, et se refuse pendant une opération neuve.
- **Lâcher sur le même disque déplace, ailleurs copie.** Ctrl copie, Maj déplace, comme l'Explorateur.
- **Venus d'un autre programme, les fichiers se copient**, même sur un seul disque : GPUI n'annonce que « copie » à l'autre programme et à son curseur. Maj déplace.
- **Partis vers un autre programme, celui-ci fait le travail.** S'il nous laisse le soin d'effacer les originaux, nous ne le faisons pas : une copie de trop plutôt qu'une de moins. Windows mène ce geste dans une boucle, sur un fil à part relié à la souris de la fenêtre.
- **Les essais qui effacent demandent un disque jetable**, désigné par `OUTREVERRE_JETABLE`. Sans cette variable, ils ne font rien : sur un poste de travail, leur réussite ne prouve donc rien.

## Ce qui est démontré

- Contenu, flux secondaires, dates, attributs, droits propres, jonctions et liens : comparés avant et après, en copie et en déplacement.
- Journal coupé à n'importe quel octet, octet abîmé, octets au hasard : jamais de fausse lecture.
- Programme tué en pleine opération, 1 670 fois environ pendant la mise au point, dont 497 avec la version actuelle : aucun fichier perdu ni incomplet, et la reprise va au bout.
- Disque plein, fichier occupé, annulation en cours : la source est intacte et rien ne reste à destination.
- Machine virtuelle éteinte d'un coup pendant le déplacement de 400 fichiers entre deux disques, 12 fois : à chaque redémarrage, chaque fichier existait entier d'un côté au moins. Les deux séries sont allées au bout, sans fichier temporaire oublié. Cet essai date d'avant l'ajout de l'annulation.
- Annulation : 40 suites de douze opérations au hasard (copies, déplacements, noms échangés), défaites une à une, rétablies, puis défaites encore. Noms et contenus sont comparés à chaque pas. Dates et attributs le sont sur un arbre complet, déplacé et remis cinq fois.
- Fenêtre simulée, avec les vrais programmes : chaque geste va de la touche au disque et en revient. Les gestes qui enlèvent, le presse-papiers et la Corbeille ne sont essayés que sur un disque jetable.
- Vraie fenêtre, sur des fichiers d'essai : renommer, annuler, glisser avec Ctrl, doublon, avancement d'une copie de 4 Go.
- Corbeille : dossier, nom accentué et jonction jetés puis restaurés. Une place reprise entre-temps n'est pas écrasée.

## Ce qui manque

- Deux noms d'un même fichier (liens physiques) deviennent deux fichiers.
- Le propriétaire n'est pas conservé. Un volume FAT n'a ni droits ni flux secondaires, et cette perte n'est pas encore annoncée.
- Pendant la copie, le fichier temporaire porte un court moment les droits hérités du dossier d'arrivée.
- Recevoir des fichiers qui n'existent pas encore sur le disque (pièce jointe, archive), renommer en série, et agir avec les droits d'administrateur.
- Les vieux journaux ne sont pas encore effacés.
- Le refus d'effacer là où la Corbeille n'existe pas n'a pas été essayé : la machine d'essai n'a pas de partage réseau.
- Une vraie panne de courant peut aussi vider le cache du disque lui-même. Une machine virtuelle éteinte ne reproduit pas ce cas.
