# Feuille de route de Mango

Mango reste un lanceur simple, léger et efficace pour les recompilations Switch, Switch 2 et
Nintendo 64. Son esthétique est propre et très Nintendo, inspirée de Lichii. Chaque ajout doit
servir le joueur sans alourdir l'application.

## En cours

- **Correctifs de la revue adverse du code.** La revue, menée en red team / blue team, a relevé
  51 trouvailles, toutes prouvées : 4 de gravité haute, 10 moyenne, aucune critique. Elles sont
  traitées par lots.
  1. **Sécurité.**
     - Les chemins donnés par un manifeste sont désormais confinés au dossier du jeu ou à son
       propre dossier (fait).
     - Seules les DLL DLSS / FSR signées par NVIDIA ou AMD seront acceptées.
     - Une installation ne pourra plus écraser un dossier ou un raccourci existant.
  2. **Bugs gênants** :
     - une fiche de jeu impossible à fermer après une préparation ;
     - un plantage du scan sur certains noms de fichiers ;
     - des métadonnées perdues au réenregistrement d'un dossier ;
     - des mises à jour reproposées sans fin…
  3. **Le reste**, au fil de l'eau.
- **Découpage des fichiers trop gros** : `App.tsx`, `lib.rs`, `updater.rs`, `scanner.rs`, `i18n.ts`
  et `GraphicsView.tsx`, sans rien changer au comportement.

## Prochaines étapes

### Fiabilité : petits chantiers, gros effet

1. **Mises à jour sans l'API GitHub.**
   - Le problème : à chaque lancement, Mango vérifie les mises à jour via l'API GitHub anonyme,
     limitée à 60 requêtes par heure. Avec une dizaine de jeux, la limite est atteinte après
     quelques lancements, et les installations échouent ensuite pendant une heure.
   - La solution : les adresses web publiques que le catalogue utilise déjà suffisent à savoir s'il
     y a du nouveau. Ce sont la redirection `/releases/latest` et le flux `releases.atom`. L'API ne
     servirait plus qu'au téléchargement.
2. **Enchaîner installation et préparation.** Une recomp' installée depuis le catalogue qui doit
   être préparée ouvrirait directement l'assistant, avec les dumps pré-remplis. On irait du
   catalogue au jeu en un seul parcours.
3. **Réparer un jeu cassé.** Un bouton « Réinstaller » apparaîtrait pour une entrée dont l'exe a
   disparu. Il faudrait aussi un badge juste, au lieu de « disque débranché » quand le disque est
   bien branché.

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

- **Les clés de Lichii dans la détection automatique.**
  - Lichii, dérivé d'Eden, range ses données dans `%APPDATA%\lichii` et ses clés dans
    `%APPDATA%\lichii\keys`. C'est la disposition de yuzu et d'Eden, déjà détectés.
  - L'ajout tient en une ligne dans la liste des dossiers d'émulateurs.
- **Intégration continue et mise à jour automatique de Mango.**
  - L'intégration continue lancerait `tsc` et les tests Rust à chaque push.
  - La mise à jour automatique passerait par le greffon updater de Tauri, avec des releases
    signées.
  - Les deux sont utiles dès que Mango est distribué, mais demandent de publier sur GitHub.

## Ce que Mango ne fera pas

- **Pas de synchronisation cloud, de boutique de mods intégrée ni de comptes.** Ce serait tout ce
  qui ferait de Mango une usine à gaz.
