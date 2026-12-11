# Feuille de route de Mango

Mango reste un lanceur simple, léger et efficace pour les recompilations Switch, Switch 2 et
Nintendo 64. Il accueille aussi l'émulation, console par console, à une condition : un émulateur
mûr, piloté sans jamais se montrer. Son esthétique est propre et très Nintendo, inspirée de
Lichii. Chaque ajout doit servir le joueur sans alourdir l'application.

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
  3. **Le reste** : une trentaine de trouvailles de gravité basse, traitées à l'étape 8.
- **Découpage des fichiers trop gros (fait)** : `App.tsx`, `lib.rs`, `updater.rs`, `scanner.rs`,
  `dumps.rs`, `i18n.ts`, `GraphicsView.tsx` et, avec l'étape 5, `artwork.rs` sont répartis en
  modules, sans rien changer au comportement. Les derniers gros fichiers l'ont été à l'étape 11.
- **Textes de l'interface (fait)** : impersonnels, sobres et courts, sans tutoiement ni
  parenthèses explicatives.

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
4. **Les .nup Switch 2 Edition (fait).**
   - Un `.nup` Switch 2 Edition est reconnu comme le jeu, et plus comme un contenu additionnel.
   - Quand il est découpé en plusieurs titres (jeu, mise à jour, contenu additionnel), Mango en
     extrait un dossier complet avec l'outil de la recomp' avant la préparation.
   - Une préparation qui échoue dit pourquoi.

### Émulation N64

La règle : une console n'entre dans Mango que si un émulateur mûr peut être piloté sans se
montrer. Le jeu se lance en un clic, directement en plein écran. Les manettes, Switch comprises,
marchent sans réglage. Quitter le jeu rend la main à Mango. Pour la N64, c'est gopher64 (Rust,
GPL-3.0), essayé avec succès.

5. **Vignettes N64 allégées (fait).** Les tuiles du catalogue et de la bibliothèque affichent une
   copie des jaquettes faite par Mango, à la taille des tuiles de l'écran, et gardée sur disque.
   Les boîtes libretro, des PNG de 370 Ko en moyenne, pèsent 5 fois moins sur un écran 4K et
   8 à 15 fois moins sur un écran ordinaire. Le catalogue s'affiche hors ligne après une première
   visite.
6. **Émulation N64 (fait)**, en trois livraisons. Elle ajoute des jeux sans rien retirer : les
   recomp' restent prioritaires et le catalogue garde tous ses projets N64.
   1. **Moteur.** Une version épinglée de gopher64, installée par Mango et vérifiée par empreinte
      et par signature. Les manettes sont assignées à chaque lancement, et Mango écrit lui-même
      les réglages.
   2. **Bibliothèque.**
      - Les ROM des dossiers de dumps deviennent des jeux, avec des noms propres et leurs boîtes
        d'origine.
      - Une recomp' installée garde la place du jeu. Sinon, la page du jeu émulé propose la
        recomp' quand elle existe.
      - Le catalogue gagne les codes cartouche, pour un rapprochement exact : 121 projets N64
        sur 157.
      - L'onglet N64 se filtre en Recomp' / Émulation.
   3. **Finitions.** Sauvegardes jeu par jeu, réglages graphiques globaux, jusqu'à quatre
      manettes. Les jaquettes téléchargées sont gardées telles quelles, sans réencodage en PNG.

### Release 0.5.0

7. **README et version (fait).** Le README présente l'émulation N64, les vignettes allégées, les
   `.nup` Switch 2 Edition et les nouveaux textes. La version passe de 0.4.1 à 0.5.0 dans
   `package.json`, `tauri.conf.json`, `Cargo.toml` et le badge du README, et la barre du haut
   la lit désormais dans le build. Cette version n'a pas été publiée : la 0.6.0 la remplace.

### Qualité : solder la dette

8. **Les dernières trouvailles de la revue (fait)**, et les petits défauts relevés depuis :
   - les trouvailles de gravité basse de la revue adverse sont corrigées : réseau et catalogue
     distant, scan et fichiers, sauvegardes et mods, interface et manette, lancement élevé, mises
     à jour annulées proprement en cas d'échec. La bannière de progression, restée en français,
     suit la langue depuis l'étape 9 ;
   - un dossier n'a plus qu'une entrée dans la bibliothèque, même quand une release apporte un
     manifeste ou qu'une installation vise un dossier déjà suivi ;
   - une release trouvée par le flux public garde son titre et sa date ;
   - l'eShop ne donne plus qu'une boîte du même jeu, et jamais pour un jeu N64 ;
   - l'assistant ne propose plus le dossier du jeu lui-même comme dump.
9. **Messages de progression traduits (fait).** Pendant une installation, une mise à jour ou une
   préparation, la bannière suit la langue choisie, nombres compris : le backend envoie une clé et
   ses valeurs, l'interface rédige le message. Les erreurs de ces opérations et du réseau sont des
   codes, traduits par un seul tableau. Un test vérifie que chaque clé et chaque code a son texte.
10. **Messages d'erreur traduits, partout (fait).** Les erreurs que Mango écrit lui-même sont
    toutes des codes, traduits par le tableau de l'interface : sauvegardes, mods, jaquettes,
    raccourcis, lancement, DLL d'upscaling, éditeur .ini, écriture des fichiers. Un test refuse
    toute nouvelle erreur écrite comme une phrase.
11. **Découpage des derniers gros fichiers (fait)** : `SettingsModal.tsx` et `GameDetailDrawer.tsx`
    sont répartis en sections dans `settings/` et `drawer/`, `catalog.rs` devient le dossier
    `catalog/`. Rien ne change à l'écran : les captures de chaque section et de chaque onglet sont
    identiques avant et après.
12. **Remonter à l'auteur de Wondershot le cas des `.nup` en plusieurs titres**, que Mango
    contourne depuis l'étape 4.

### Expérience console

13. **Manette dans le catalogue (fait).** La manette et les flèches du clavier passent d'une tuile
    à l'autre, par lignes et par colonnes, au lieu de traverser chaque bouton. A active la tuile, X
    ouvre la fiche du jeu, et la tuile choisie porte le halo de la bibliothèque. Direction gardée
    enfoncée, la page suit la tuile, dans le catalogue comme dans la bibliothèque.
14. **Premier lancement guidé (fait)**, en trois écrans déjà remplis, que la manette suffit à
    parcourir :
    - le dossier d'installation, avec la place libre sur chaque disque ;
    - les dossiers de dumps, trouvés sur les disques, et les jeux N64 émulés s'il y a des ROM ;
    - les recomp' déjà installées, trouvées elles aussi.

    Au passage, la fenêtre de Mango s'ouvre tout de suite, sans attendre la lecture des disques.

### Catalogue

15. **Catalogue distant par défaut (fait).** Mango lit le `catalog.json` de la branche `main` du
    dépôt GitHub : un projet ajouté là arrive chez tous les joueurs, sans nouvelle version.
    - La liste la plus récente l'emporte entre celle du dépôt et celle de l'application, et la
      dernière lue reste disponible hors ligne.
    - Une liste ajoute, présente autrement ou retire des projets. Elle n'envoie jamais un projet
      connu vers une autre adresse ni vers un autre dossier.
    - Le catalogue qu'un joueur ajoute dans les paramètres complète celui de Mango, au lieu de le
      remplacer.
    - L'outil de curation est dans le dépôt, avec son mode d'emploi : `tools/catalog`. Son premier
      passage ajoute cinq projets et trois codes cartouche.
    - La version du moteur d'émulation reste fixée par l'application, qui connaît les réglages de
      celle-là et pas d'une autre.
16. **Un champ `recommended` dans le catalogue (fait)**, pour imposer la version recommandée d'un
    jeu quand le choix automatique ne convient pas.
    - Deux jeux sur 64 en avaient besoin : Super Mario 64, où un mod multijoueur passait devant le
      jeu lui-même, et Pokémon Stadium, où le projet le plus suivi est arrêté.
    - Il se change dans la liste publiée, donc sans nouvelle version de Mango.

### Release 0.6.0

17. **Préparer la 0.6.0 (fait).** Elle réunit les étapes 1 à 11 et 13 à 16.
    - Tout ce qui a changé depuis la 0.5.0 a été relu, et cinq défauts corrigés : version d'un jeu
      perdue à l'analyse, jeux ajoutés à la main depuis un même dossier confondus, recommandation
      prise par un catalogue ajouté, et deux plus petits.
    - Les README et leurs captures sont à jour.
18. **Deuxième revue adverse, puis publication de la 0.6.0 (fait).** Tout ce qui a changé depuis la
    première revue a été attaqué par quatre équipes, puis vérifié et corrigé par quatre autres :
    40 trouvailles prouvées. Les plus gênantes pour un joueur, toutes corrigées :
    - deux Mango ouverts effaçaient l'un pour l'autre réglages, jeux et temps de jeu ;
    - « Arrêter » tuait un jeu au milieu de sa sauvegarde ;
    - une manette Xbox avait A et B inversés dès le premier lancement ;
    - après certaines mises à jour, la nouvelle version s'affichait et l'ancienne se lançait ;
    - un jeu retiré revenait au lancement suivant, à zéro heure.

    La release v0.6.0 est sur GitHub, et le push a mis le catalogue en ligne. Les essais avec une
    vraie manette se font sur cette version ; ce qu'ils montrent ira dans une 0.6.1.

### Distribution

19. **Tests automatiques à chaque push.** GitHub Actions lancerait `tsc` et les tests Rust, sous
    Windows, pour qu'aucune version ne parte avec un test en échec.
20. **Mise à jour automatique de Mango.** L'application proposerait la nouvelle version et
    l'installerait, sans repasser par GitHub.
    - Chaque version serait signée, et Mango refuserait un fichier dont la signature ne correspond
      pas. La clé privée reste hors du dépôt.
    - À trancher au début de l'étape : le greffon updater de Tauri passe par un installeur sous
      Windows, alors que Mango est un simple `Mango.exe`, portable ou non. Mango pourrait aussi
      remplacer son propre exe.

### Au-delà des recomp'

21. **SNES émulée.** D'abord un essai, comme pour la N64 : l'émulateur choisi doit ouvrir le jeu en
    plein écran, reconnaître une manette Switch et rendre la main à Mango. Sans cela, la SNES
    n'entre pas dans Mango.
22. **Préparation relancée toute seule après une mise à jour.** Mango retiendrait les fichiers et
    les options de la dernière préparation, au lieu de rouvrir l'assistant.
23. **ROM compressées.** Les dumps rangés dans un `.zip` ou un `.7z` seraient trouvés eux aussi. Une
    traduction rangée à côté de sa ROM d'origine aurait alors sa propre entrée.

### Reliquat de la deuxième revue

24. **Les trouvailles laissées de côté**, sans perte pour le joueur, mais à régler :
    - le proxy choisi dans Windows, aujourd'hui ignoré : derrière un proxy, rien ne se télécharge
      (correctif prêt) ;
    - les mises à jour des projets sans numéro de version, jamais proposées : Mango retiendrait la
      release installée ;
    - les jeux qui rangent leurs sauvegardes à plusieurs endroits, comme les profils de Savage Wind :
      le backup n'en prend qu'un ;
    - un jeu lancé en administrateur, encore arrêté sans pouvoir sauvegarder ;
    - le temps de jeu, perdu si Mango est fermé pendant la partie.

## Plus tard

- **Les clés de Lichii dans la détection automatique (fait).** Lichii, dérivé d'Eden, range ses
  clés dans `%APPDATA%\lichii\keys`, comme yuzu et Eden. L'assistant les y trouve désormais.
- **D'autres consoles** que la N64 et la SNES, seulement si leur émulateur se pilote sans jamais se
  montrer.

## Ce que Mango ne fera pas

- **Pas de synchronisation cloud, de boutique de mods intégrée ni de comptes.** Ce serait tout ce
  qui ferait de Mango une usine à gaz.
- **Pas de choix d'émulateur, de plugins, de shaders ni de réglages par jeu pour l'émulation.**
  Un seul moteur par console, choisi par Mango et jamais montré au joueur.
