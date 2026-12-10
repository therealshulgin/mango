# Feuille de route de Mango

Mango reste un lanceur simple, léger et efficace pour les recompilations Switch, Switch 2 et
Nintendo 64. Son esthétique est propre et très Nintendo, inspirée de Lichii. Chaque ajout doit
servir le joueur sans alourdir l'application.

## En cours

- **Correctifs de la revue adverse du code.** La revue, menée en red team / blue team, a relevé
  51 trouvailles, toutes prouvées : 4 de gravité haute, 10 moyenne, aucune critique. Elles sont
  traitées par lots.
  1. **Sécurité (fait).**
     - Les chemins donnés par un manifeste sont confinés au dossier du jeu ou à son propre
       dossier.
     - Seules les DLL DLSS / FSR signées par NVIDIA ou AMD sont acceptées.
     - Une installation n'écrase plus un dossier ou un raccourci existant.
  2. **Bugs gênants (fait)** :
     - la fiche de jeu impossible à fermer après une préparation ;
     - le plantage du scan sur certains noms de fichiers ;
     - le temps de jeu et la jaquette perdus ;
     - les mises à jour reproposées sans fin, ou suivies d'une préparation à l'aveugle.
  3. **Le reste** (une trentaine de trouvailles basses), au fil de l'eau.
- **Découpage des fichiers trop gros (fait)** : `App.tsx`, `lib.rs`, `updater.rs`, `scanner.rs`,
  `dumps.rs`, `i18n.ts` et `GraphicsView.tsx` sont répartis en modules, sans rien changer au
  comportement. Restent gros, à découper quand on y retouchera : `SettingsModal.tsx`,
  `GameDetailDrawer.tsx`, `catalog.rs` et `artwork.rs`.

## Prochaines étapes

### Fiabilité : petits chantiers, gros effet

1. **Mises à jour sans l'API GitHub (fait).** Au démarrage, chaque jeu est vérifié sur sa page
   publique de releases, sans quota. Le fichier à télécharger est choisi de même, sur la page
   publique `expanded_assets` de la release, pour une installation, une mise à jour ou une
   réinstallation. L'API, limitée à 60 requêtes par heure, ne sert plus qu'en secours, quand ces
   pages ne disent rien.
2. **Enchaîner installation et préparation (fait).** Une recomp' installée depuis le catalogue qui
   doit être préparée ouvre directement l'assistant, avec les dumps pré-remplis. On va du
   catalogue au jeu en un seul parcours.
3. **Réparer un jeu cassé (fait).** Un jeu dont les fichiers ont disparu alors que son disque est
   branché affiche « Fichiers manquants » au lieu de « Disque débranché ». Un bouton « Réinstaller »
   remet la même recomp' dans son dossier, avec son temps de jeu, sa jaquette et ses sauvegardes,
   puis ouvre l'assistant de préparation si le jeu doit être préparé.

### Expérience console

4. **Manette dans le catalogue.** La navigation se fait aujourd'hui bouton par bouton. Elle
   passerait en grille, par lignes et par colonnes.
5. **Premier lancement guidé**, en trois écrans : dossier d'installation, dossiers de dumps,
   recomp' déjà installées. La détection automatique des disques existe déjà.
6. **Vignettes N64 allégées.** Les boîtes libretro pèsent environ 300 Ko chacune. Un cache de
   vignettes réduites, fait avec la bibliothèque d'images déjà présente, les rendrait environ
   10 fois plus légères et disponibles hors ligne.

### Catalogue

7. **Catalogue distant par défaut.**
   - On publierait `catalog.json` dans le dépôt GitHub, et Mango pointerait dessus. Les nouveaux
     projets arriveraient sans mettre à jour l'application. Le mécanisme existe déjà : le catalogue
     distant est assaini et mis en cache.
   - Il faudrait aussi versionner les scripts de curation du catalogue, aujourd'hui gardés hors du
     dépôt.
8. **Un champ `recommended` dans le catalogue**, pour imposer la version recommandée d'un jeu
   quand le choix automatique ne convient pas.

## Plus tard

- **Les clés de Lichii dans la détection automatique (fait).** Lichii, dérivé d'Eden, range ses
  clés dans `%APPDATA%\lichii\keys`, comme yuzu et Eden. L'assistant les y trouve désormais.
- **Intégration continue et mise à jour automatique de Mango.**
  - L'intégration continue lancerait `tsc` et les tests Rust à chaque push.
  - La mise à jour automatique passerait par le greffon updater de Tauri, avec des releases
    signées.
  - Les deux sont utiles dès que Mango est distribué, mais demandent de publier sur GitHub.

## Ce que Mango ne fera pas

- **Pas de synchronisation cloud, de boutique de mods intégrée ni de comptes.** Ce serait tout ce
  qui ferait de Mango une usine à gaz.
