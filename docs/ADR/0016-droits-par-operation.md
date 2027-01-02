# 0016 : des droits d'administrateur pour une seule opération

- **État** : accepté
- **Code** : `eleve.rs` dans `outreverre-shell`, `outreverre-travail`, `fenetre/ecriture.rs` dans `outreverre-fichiers`

## Décision

- **La fenêtre ne tourne jamais en administrateur.** Quand Windows refuse un geste faute de droits, elle propose « Continuer en administrateur ». Windows demande alors lui-même l'accord.
- **C'est le programme de travail qui reçoit les droits**, pour une opération, puis il se ferme. Pas de service, pas d'objet COM élevé à enregistrer : il n'y a rien à installer ni rien qui reste.
- **Céder est une coupure choisie.** Le programme ordinaire s'arrête sans clore son journal, et celui qui a les droits reprend ce même journal. La reprise existait déjà et elle est éprouvée par les coupures brutales. L'opération garde un seul identifiant, donc une seule annulation.
- **Si l'utilisateur refuse à Windows**, le programme ordinaire reprend et la question revient : passer, réessayer ou arrêter. Rien n'est perdu.
- **Deux tuyaux nommés**, car Windows ne transmet pas les tuyaux ordinaires à travers sa demande. Leur nom est tiré au hasard et leur place réservée avant le lancement. Les accès par le réseau sont refusés. Chaque bout vérifie le numéro du processus d'en face, et le programme élevé ne se laisse pas emprunter ses droits.
- **Une fois élevé, on ne propose plus les droits** : un refus est alors un vrai refus.

## Ce que cela ne protège pas

- Un programme malveillant qui tourne déjà sous le même compte peut lancer cette même demande, ou modifier un journal. C'est vrai de tout programme qui demande des droits : la demande de Windows n'est pas une barrière entre programmes d'un même compte. Il faut refuser celle qu'on n'attend pas.
- Tant que les programmes ne sont pas signés ni rangés dans un dossier protégé, Windows affiche « Éditeur inconnu » et un autre programme du même compte pourrait les remplacer. À régler avec l'installateur.

## Ce qui manque

- Annuler une mise à la Corbeille faite avec des droits : la restauration se fait encore avec les droits ordinaires. Si Windows refuse, l'élément reste dans la Corbeille et la fenêtre le dit.
- Un compte sans droits, qui donne le mot de passe d'un autre : les éléments jetés iraient dans la Corbeille de cet autre compte.
- Une lettre de lecteur réseau peut être inconnue du programme élevé.
- Une question déjà passée peut être reposée après le changement de droits.
