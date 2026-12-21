<div align="center">

<img src="src/assets/mango-logo.png" alt="Logo Mango" width="132" />

# Mango

### Votre Recomp OS tout-en-un, inspiré de Nintendo.

Tout au même endroit : une bibliothèque rapide et légère, avec réglages, mods et mises à jour, pour vos recompilations PC statiques de jeux Nintendo Switch, Switch 2, Nintendo 64, Super Nintendo et NES, et pour l'émulation.

[![Version](https://img.shields.io/badge/version-0.8.3-FF6B4A?style=for-the-badge)](https://github.com/therealshulgin/mango)
[![Plateforme](https://img.shields.io/badge/plateforme-Windows%20%7C%20Linux%20b%C3%AAta-0EA5E9?style=for-the-badge)](https://github.com/therealshulgin/mango)
[![Stack](https://img.shields.io/badge/Tauri%20v2-Rust%20%2B%20React-F59E0B?style=for-the-badge)](https://tauri.app/)
[![Licence](https://img.shields.io/badge/licence-MIT-22C58B?style=for-the-badge)](LICENSE)
[![Langues](https://img.shields.io/badge/UI-FR%20%7C%20EN-6366F1?style=for-the-badge)](#)

[English](README.md) · **Français**

<img src="docs/screenshots/home-fr.jpg" alt="Accueil de Mango : carrousel façon Switch 2, avec des jeux de six consoles" width="49%" />
<img src="docs/screenshots/catalog-fr.jpg" alt="Catalogue de Mango : recompilations pour six consoles, avec leurs jaquettes officielles" width="49%" />

</div>

---

## Qu'est-ce que Mango ?

**Mango** rassemble toutes vos recompilations PC natives (*Tears of the Kingdom*, *Donkey Kong Bananza*, *Mario Kart World*, *Super Mario Odyssey*, *Ocarina of Time*, etc.) dans une application native ultra-légère d'environ **11 Mo**.

Inspiré par l'interface Nintendo Switch 2 et pensé comme un **« Lichii pour Recomp' »**, Mango vous permet de **lancer, régler, modder, sauvegarder, préparer et mettre à jour** vos jeux sans jamais avoir à fouiller dans des dossiers, des fichiers `.ini` ou des terminaux.

---

## Fonctionnalités

### Bibliothèque Console & Détection Multi-Disques
- **Seulement les consoles que vous jouez** - La Switch et la Switch 2 par défaut. La Nintendo 64 et la Super Nintendo, leurs recomp' et leur émulation, s'activent dans **Consoles**, dans les paramètres, tout comme la NES, la GameCube, la Wii et la Wii U. Chaque console peut se désactiver.
- **Carrousel Switch 2, Grille, Favoris, Groupes, Album & Journal d'activité** - Thèmes sombre et clair, sons d'interface Switch désactivables, icônes de manette **Switch / Xbox / PlayStation** au choix, étoiles de favoris (`Y` / `F`), suivi de progression local (*À faire / En cours / Terminé / 100 %*), tirage **Au hasard**, **Groupes** personnalisés façon Switch, **Album** réunissant les captures d'écran de vos émulateurs et recomp', tri manette (**Par défaut / Récents / Temps de jeu / A–Z**), **Journal d'activité** local et interface bilingue **Français / Anglais**.
- **Premier lancement guidé** - Quelques écrans préparent Mango : le dossier d'installation, avec la place libre sur chaque disque, vos dossiers de dumps, les recomp' déjà installés, puis les consoles à émuler, parmi celles dont des jeux ont été trouvés. Mango trouve tout sur vos disques, et une manette suffit pour tout parcourir.
- **Scanner récursif universel** - Ajoutez un ou plusieurs dossiers sur n'importe quel disque (ou cliquez sur **Détecter sur les disques**) : Mango repère automatiquement vos recomp', leurs versions, exécutables, sauvegardes, mods et fichiers `.ini`.
- **Disques externes & jeux cassés** - Les jeux sur SSD débranché restent affichés avec un badge **Disque débranché** jusqu'au prochain branchement. Un jeu dont les fichiers ont disparu alors que son disque est branché (supprimés, ou mis en quarantaine par l'antivirus) affiche **Fichiers manquants**, et un bouton **Réinstaller** remet la même recomp' dans son dossier, avec son temps de jeu, sa jaquette et ses sauvegardes.
- **Lancement Windows fluide** - Prise en charge transparente de l'élévation UAC pour les exécutables administrateur, suivi du temps de jeu, et un bouton Arrêter qui laisse au jeu le temps d'écrire sa sauvegarde. Maintenir - et + sur la manette (Select et Start) fait la même chose.
- **Mode Portable, Profil PC ↔ Steam Deck & Mode Hors-ligne strict** - Créez un fichier vide `portable.txt` à côté de `Mango.exe` pour tout stocker dans `data/`, **exportez/importez votre profil en `.zip`** (réglages, groupes, préréglages graphiques, favoris, progression et jaquettes perso — sans ROMs ni clés API) et activez le **Mode hors-ligne strict (Mode Avion)** pour bloquer 100 % des requêtes réseau.

### Graphismes Globaux, Préréglages & Coffre DLSS / FSR 4
- **Réglages globaux (« Laisser le jeu » ou « Écrase »)** - Choisissez mode d'affichage, résolution, format d'image, limite FPS, V-Sync, HDR10, upscaler (DLSS / FSR 3.1 / FSR 4), **Preset DLSS (`K / J / M / L / E`)**, Frame Generation, faible latence (Reflex / Anti-Lag 2), compteur FPS, filtrage anisotrope, **langue des jeux, icônes de boutons et sortie audio** : Mango les applique automatiquement au lancement (avec exclusion possible jeu par jeu).
- **Préréglages 1 clic & personnalisés** - Passez instantanément en *4K Qualité DLSS*, *1440p 120 FPS*, *Handheld 40 FPS* ou *Laisser aux jeux*, ou enregistrez vos propres profils (ex. *TV OLED 4K HDR*).
- **Coffre Runtimes DLSS & FSR 4** - Récupérez vos DLL les plus récentes (`nvngx_dlss.dll`, `nvngx_dlssg.dll`, AMD FSR 4) depuis vos jeux installés ou importez un `.dll` local, même modifié (l'original de chaque jeu est gardé, un clic le remet), vérifiez leur version exacte et déployez-les sur toute votre bibliothèque en 1 clic.
- **Le DLSS 5 dans les émulateurs (Windows, GeForce RTX)** - Choisissez le dossier de vos propres fichiers ReShade, Deep Fried Chicken et NVIDIA : Mango les reconnaît, dit ce qui manque et s'ils conviennent à votre carte, puis fait tourner le rendu neuronal dans Lichii, Eden, Cemu, Dolphin et gopher64, en intensité légère, normale ou forte. Les fichiers ne sont à côté de l'émulateur que le temps du jeu, et son dossier redevient comme avant ensuite. Mango n'en fournit aucun.

<p align="center">
  <a href="https://therealshulgin.github.io/mango/dlss5/"><img src="docs/dlss5/comparison.webp" alt="Ocarina of Time sur Switch 2, sans puis avec DLSS 5" width="720" /></a><br />
  <sub><a href="https://therealshulgin.github.io/mango/dlss5/">Déplacer le curseur soi-même pour comparer</a></sub>
</p>

### Gestionnaire de Mods & Sauvegardes automatiques
- **Gestionnaire de Mods, Glisser-déposer & Purge Cache Shaders** - Activez/désactivez chaque mod en un clic, glissez-déposez un `.zip` ou dossier directement dans l'onglet Mods (déballage automatique des archives Atmosphere Switch 1 & 2, désactivation isolée hors de l'arborescence scannée par Lichii/Eden/Dolphin/Cemu, et ordre synchronisé avec `totk.ini`/`dkb.ini`), consultez la liste des MAJ et DLC Switch regroupés, l'espace disque et videz le cache shaders en 1 clic.
- **Sauvegardes, Protection auto & Synchro dossier partagé** - Créez des instantanés `.zip` horodatés, restaurez en toute sécurité (backup `pre-restore` automatique), profitez du **backup `pre-update`**, et synchronisez optionnellement vos sauvegardes entre PC Windows et Steam Deck via votre dossier Syncthing, OneDrive, Google Drive ou NAS (vérifié SHA-256, 100 % local).

### Jeux Nintendo 64 & Super Nintendo émulés
- **Un seul interrupteur** - Activez l'**Émulation** de la Nintendo 64 dans **Consoles**, dans les paramètres : les ROM N64 de vos dossiers de dumps rejoignent la bibliothèque, avec des titres propres et leurs boîtes d'origine, et Mango installe l'émulateur **gopher64** pour vous. Il télécharge une version épinglée et testée depuis les releases officielles de gopher64, vérifie son empreinte SHA-256 et sa signature, et la range dans son propre dossier portable. Les sauvegardes d'un gopher64 déjà utilisé sont recopiées.
- **Jamais montré, simplement joué** - Un jeu s'ouvre directement en plein écran. Les manettes branchées, manettes Switch comprises, vont aux joueurs 1 à 4, avec A et B à la place qu'ils ont sur la manette N64. Les réglages graphiques globaux s'appliquent (mode d'affichage, 16:9, synchro verticale) et la résolution interne suit l'écran. Quitter le jeu (- et +, ou Échap) ramène à Mango, temps de jeu compté.
- **La Super Nintendo avec ares** - Son interrupteur **Émulation** fait entrer dans la bibliothèque les ROM SNES de vos dossiers de dumps, `.sfc`, `.smc` ou compressées en `.zip`, avec leurs boîtes d'origine, et Mango installe l'émulateur **ares** : une version épinglée depuis ses releases officielles, vérifiée par son empreinte SHA-256, sans ses 5 000 shaders. Les manettes branchées sont liées par position (B en bas sur une manette Switch), la première aussi au clavier. Un jeu s'ouvre directement en plein écran ; - et + ensemble, Home, Guide ou Échap ramène à Mango. Chaque jeu garde ses sauvegardes dans son propre dossier, sauvegardé comme celui d'un recomp'.
- **Recomp' et émulation côte à côte** - Un jeu émulé reste visible à côté de son recomp', avec sa pastille **Émulation**, et sa fiche mène au recomp' quand le catalogue en a un, retrouvé par le code de cartouche dans toutes les régions. Les onglets de ces consoles se filtrent en **Tous / Recomp' / Émulation**.
- **Sauvegardes par jeu** - Les sauvegardes d'un jeu émulé ne contiennent que les siennes, jamais celles des autres ROM rangées à côté.
- Un seul émulateur par console, choisi par Mango : ni plugins, ni réglages par jeu. Mango ne fournit aucune ROM : utilisez les dumps de vos propres cartouches.

### NES, GameCube, Wii & Wii U
- **Éteintes par défaut** - Leurs recomp' et leur émulation ont chacune leur interrupteur dans **Consoles**, dans les paramètres. Seule l'émulation de la Switch 2 porte encore la pastille **Expérimental**.
- **La NES, en recomp' et en émulation** - Dix-sept recomp', dont *Super Mario Bros.*, *The Legend of Zelda*, *Metroid* et *Mega Man* 1 à 6. Mango trouve dans vos dossiers le dump que chacune demande, le met à sa place et lance le jeu sans son lanceur. Vos autres ROM NES, compressées ou non, rejoignent la bibliothèque avec leurs boîtes d'origine et se jouent avec **ares**, comme celles de la SNES.
- **Super Mario Galaxy 2, construit depuis votre disque (Windows)** - **FaceShip**, la première recomp' Wii, part de votre copie américaine (`.iso`, `.wbfs`, `.rvz` ou dossier extrait). Mango vérifie l'image avant d'écrire quoi que ce soit, extrait une image chiffrée avec son propre Dolphin si vous n'apportez pas de clé, suit la construction, puis ouvre le jeu en plein écran.
- **Les recomp' GameCube sur votre propre disque** - Onze projets, dont *Twilight Princess*, *Super Smash Bros. Melee*, *Luigi's Mansion* et *Paper Mario : La Porte millénaire*. Mango trouve le bon disque dans vos dossiers de dumps par son code de jeu, quel que soit son nom de fichier, dit lequel il faut quand il manque, et lance le jeu dessus. Deux d'entre elles, *Pikmin* et *Skies of Arcadia*, demandent le disque sur leur propre écran.
- **Les recomp' Wii U construites depuis votre copie** - *The Wind Waker HD* et *New Super Mario Bros. U*, à partir d'une archive `.wua` ou d'un jeu extrait. L'assistant se remplit tout seul et suit la construction, puis le jeu s'ouvre en plein écran, dans votre langue.
- **Émulées de la même façon** - Les disques GameCube (`.iso`, `.gcm`, `.rvz`, `.wia`, `.gcz`, `.ciso`), **les disques Wii** (`.iso`, `.wbfs`, `.rvz`, `.wia`, `.gcz`, `.ciso`, avec profils Wiimote + Nunchuk, Manette Classique ou Horizontale et sauvegardes NAND par jeu) et les jeux Wii U (`.wua` ou extraits) de vos dossiers de dumps rejoignent la bibliothèque. Mango installe **Dolphin** et **Cemu** pour eux (ainsi qu'**Eden** et **Lichii** pour Switch 1 & 2, en regroupant proprement les mises à jour et DLC sur le jeu de base avec des réglages d'émulateurs unifiés).
- **Les manettes par position** - Le bouton du bas valide, et les autres sont à la place qu'ils ont sur la manette d'origine. L'écran du GamePad de la Wii U s'affiche avec le bouton Capture, pour les jeux qui en ont besoin.

### Assistant de préparation, Centre de MAJ & Catalogue
- **Assistant de préparation (Prepare Wizard)** - Les recomp' téléchargés mais pas encore compilés affichent un badge **À préparer** avec un assistant visuel pour sélectionner vos dumps, mises à jour, DLC, clés et options de compilation (DLSS, FSR 4…) avec progression en direct. Indiquez où sont rangés vos dumps (plusieurs dossiers, sous-dossiers compris) et Mango trouve et remplit lui-même les bons fichiers : `.nup`, XCI/NSP, jeux extraits, ROM N64 (vérifiées par leur identifiant de cartouche et leur CRC connu) et `prod.keys`, repris aussi de Ryujinx, de Lichii ou des émulateurs dérivés de yuzu. Un recomp' installé depuis le catalogue qui doit encore être préparé ouvre aussitôt l'assistant, ses fichiers déjà trouvés. Un `.nup` Switch 2 Edition découpé en plusieurs titres (jeu, mise à jour, DLC) est d'abord extrait en un dossier de jeu complet, avec l'outil du recomp' lui-même.
- **Des constructions que l'on suit** - Les étapes et le temps restant s'affichent pendant qu'une recomp' se construit. La place sur le disque est vérifiée avant, et ses sauvegardes sont mises à l'abri. Une construction arrêtée ne passe jamais pour finie, et un échec dit ce qui s'est passé, un disque plein par exemple, avec un rapport à copier qui ne contient ni votre nom ni vos dossiers.
- **Centre de Mises à jour** - Vérifie les releases GitHub & Forgejo de vos jeux et exécute les pipelines de mise à jour un par un ou tous ensemble tout en préservant vos sauvegardes, mods et dumps. Un recomp' construit à partir de vos fichiers est ensuite préparé à nouveau tout seul, avec les fichiers et options de la dernière fois : l'assistant ne s'ouvre que s'il manque quelque chose. Les releases GitHub sont lues sur leurs pages publiques : vérifications, installations et mises à jour n'entament pas le quota de l'API GitHub (60 requêtes par heure sans compte).
- **Mango se met à jour tout seul** - Une nouvelle version de Mango est téléchargée, vérifiée par sa signature et mise en place d'elle-même. Elle démarre au lancement suivant, ou tout de suite avec **Redémarrer**. Réglage désactivé, la barre du haut la propose et un clic l'installe.
- **Les recomp' SNES, déjà réglées** - Treize des quinze recomp' SNES demandent un dump précis de leur jeu. Mango le trouve dans vos dossiers de dumps, compressé ou non, le pose là où le recomp' le cherche, donne votre manette au joueur 1 et lance le jeu sans son lanceur. Quand le dump manque, Mango dit lequel.
- **Un catalogue toujours à jour** - Parcourez **342 recomp' et portages open-source Switch, Switch 2, Nintendo 64, Super Nintendo, NES, GameCube, Wii & Wii U**, groupés par console, avec leurs jaquettes officielles ou leurs boîtes d'origine, et installez-les en un clic. La liste est lue dans ce dépôt : les nouveaux projets arrivent sans mettre à jour Mango, et la dernière liste lue reste disponible hors ligne. Un jeu proposé par plusieurs projets (Ocarina of Time, Super Mario 64…) a une seule tuile et une fiche pour choisir sa version, la recommandée en premier. Mango vérifie que chaque projet est toujours en ligne (dépôts disparus et projets sans version signalés) et choisit la bonne version Windows de chaque release. Un autre `catalog.json` public peut s'ajouter dans les paramètres : ses projets rejoignent ceux de Mango.

### Jaquettes officielles & Diagnostics
- **Jaquettes Nintendo eShop sans clé API** - Récupère automatiquement les jaquettes officielles 1:1 Switch & Switch 2 **sans aucune clé API**, complété par **SteamGridDB** (optionnel), l'import local et la création de raccourcis Bureau avec icône `.ico` HD multi-tailles.
- **Jaquettes légères, hors ligne** - Mango garde une copie allégée de chaque jaquette affichée (environ 5 fois plus légère pour les boîtes N64), et le catalogue s'affiche hors ligne après une première visite.
- **Logs & Diagnostics** - Lecteur de fichiers `.log` par jeu avec filtres Erreurs/Avertissements, vérification GPU / Vulkan / VC++ / DLSS et copie d'un rapport Markdown anonymisé en 1 clic.

---

## Démarrage rapide

> **Premier téléchargement sous Windows**
>
> `Mango.exe` est distribué sans signature Windows (Authenticode). SmartScreen peut donc afficher « application non reconnue ». Avant de lancer le fichier, ouvrez PowerShell dans son dossier et tapez `(Get-FileHash -LiteralPath .\Mango.exe -Algorithm SHA256).Hash`. Comparez les 64 caractères avec le SHA-256 de la **même version** sur la [page des versions officielles](https://github.com/therealshulgin/mango/releases). En cas de différence, ne lancez pas le fichier.
>
> Mango vérifie la signature de ses mises à jour avec sa propre clé. Pour effectuer ce contrôle dès le premier téléchargement, placez `mango-update.json` de la même version à côté de l’exécutable. Depuis une copie de confiance des sources, avec Node.js, lancez `node tools/verify-release.mjs "C:\chemin\vers\Mango.exe"`.

1. **Téléchargez** la dernière version de `Mango.exe` (ou `Mango-x86_64.AppImage` sous Linux) dans [Releases](https://github.com/therealshulgin/mango/releases/latest) (ou [compilez depuis les sources](#compiler-depuis-les-sources)).
2. **Lancez `Mango.exe`**. La première fois, quelques écrans préparent tout :
   - le **dossier d'installation** des recomp' du catalogue, avec la place libre sur chaque disque ;
   - vos **dossiers de dumps**, trouvés sur vos disques ;
   - les **recomp' déjà installés**, trouvés eux aussi sur vos disques ;
   - les **consoles à émuler**, de la NES à la Switch 2, parmi celles dont des jeux ont été trouvés : toutes éteintes jusqu'à votre choix.

   Tout se modifie ensuite dans **Paramètres** (roue crantée en haut à droite), avec les réglages globaux de l'onglet **Graphismes & DLSS**.
3. **Jouez !** Les jaquettes se téléchargent automatiquement, les mises à jour sont vérifiées en arrière-plan, et tous les outils (`.ini`, Mods, Saves, Logs) sont accessibles depuis la fiche de chaque jeu (`X` / `Espace` / clic droit).

> **Astuce - Mode Portable :** Créez un fichier vide nommé `portable.txt` dans le même dossier que `Mango.exe`. Mango stockera automatiquement toutes ses données dans `./data/`.

### Linux & Steam Deck (bêta)

Mango est fourni en AppImage Linux (`Mango-x86_64.AppImage`) directement aux côtés de `Mango.exe` dans chaque **[Release unifiée](https://github.com/therealshulgin/mango/releases/latest)** (testée automatiquement en CI sous Ubuntu & Arch). Autorisez son exécution (`chmod +x Mango-x86_64.AppImage`) et ouvrez-la : elle se met ensuite à jour toute seule depuis ces mêmes releases. Elle détecte automatiquement **Steam Proton / GE-Proton** (avec préfixes isolés par jeu) pour lancer les recomp' Windows-only sur Linux et Steam Deck, s'adapte à **Gamescope / Mode Jeu**, s'ajoute à Steam (`shortcuts.vdf`) en 1 clic, gère le combo **`-` + `+`** pour quitter un jeu via evdev, et lance l'émulation **Switch 2, Switch, Wii U, Wii, GameCube et N64** via émulateurs gérés, locaux ou Flatpak. Le coffre DLSS / FSR, le DLSS 5, *Super Mario Galaxy 2* et l'émulation SNES et NES (ares n'a pas de version Linux) restent réservés à Windows.

---

## Recompilations prises en charge

Le catalogue ([`catalog.json`](catalog.json)) recense **342 projets (34 Switch 2, 105 Switch, 157 Nintendo 64, 15 Super Nintendo, 17 NES, 11 GameCube, 2 Wii U, 1 Wii)**, tous vérifiés avec les règles d'installation de Mango ; [`tools/catalog`](tools/catalog/README.md) explique comment il est tenu à jour. Mango inclut des adaptateurs dédiés pour les principaux projets, prend automatiquement en charge **tout projet muni d'un manifeste `recomplauncher.json`**, et permet l'ajout manuel de n'importe quel exécutable :

| Projet / Jeu | Plateforme | `.ini` & Global | Mods | Backups Saves | MAJ Auto |
|---|:---:|:---:|:---:|:---:|:---:|
| **The Legend of Zelda: Tears of the Kingdom** (`totk-pc-recomp`) | Switch | Oui | Ordre `.ini` natif | Oui | Oui |
| **Donkey Kong Bananza** (`dkb-pc-recomp`) | Switch 2 | Oui | Ordre `.ini` natif | Oui | Oui |
| **Mario Kart World** (`mkw-recomp`) | Switch 2 | Oui | Par dossier | Oui | Oui |
| **Super Mario Odyssey** (`super-odyssey-pc-recomp`) | Switch | Oui | Par dossier | Oui | Oui |
| **The Legend of Zelda: Ocarina of Time** (`HeyListen` / `Longshot`) | Switch 2 | Oui | Par dossier | Oui | Oui |
| **The Legend of Zelda: Link's Awakening** (`LASRecomp`) | Switch | En jeu | - | - | Manuel |
| **Tout projet `recomplauncher.json`** | Switch / Switch 2 | Dynamique | Par dossier | Oui | Oui |

---

## Compiler depuis les sources

### Prérequis (Windows)
- [Node.js](https://nodejs.org/) 20+
- [Rust](https://rustup.rs/) (chaîne MSVC stable)
- [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) avec la charge **Développement Desktop en C++**
- Microsoft Edge WebView2 Runtime (inclus dans Windows 10/11)

### Commandes

```bash
# Installer les dépendances frontend
npm install

# Lancer en mode développement (rechargement à chaud)
npm run tauri dev

# Compiler l'exécutable autonome optimisé
npx tauri build --no-bundle
```

L'exécutable compilé est généré dans `src-tauri/target/release/mango.exe`.

Sous Linux, `libwebkit2gtk-4.1-dev` et `librsvg2-dev` remplacent les outils Visual Studio et WebView2, et `npx tauri build` produit l'AppImage.

---

## Licence

Mango est distribué sous **licence MIT** - voir le fichier [LICENSE](LICENSE) pour plus de détails. Les listes de jaquettes de `src-tauri/src/artwork` viennent de [libretro](https://github.com/libretro/libretro-database), dont la base est sous [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/deed.fr).

L'émulation N64 utilise [gopher64](https://github.com/gopher64/gopher64) (GPL-3.0), l'émulation SNES et NES [ares](https://github.com/ares-emulator/ares) (ISC), l'émulation GameCube & Wii [Dolphin](https://dolphin-emu.org) (GPL-2.0-or-later), l'émulation Wii U [Cemu](https://cemu.info) (MPL-2.0), l'émulation Switch [Eden](https://eden-emu.dev) (GPL-3.0-or-later) et l'émulation Switch 2 [Lichii](https://github.com/zortos293/Lichii) (GPL-3.0-or-later), chacun téléchargé depuis ses releases officielles ou configuré localement quand son émulation est activée, jamais livré avec Mango.

---

## Avertissement légal

Mango est un lanceur et gestionnaire open-source indépendant. **Mango n'inclut, n'héberge et ne distribue aucun fichier de jeu protégé par le droit d'auteur, aucune ROM, aucun dump, aucune clé de déchiffrement ni aucun binaire propriétaire tiers.** Vous devez fournir vos propres fichiers extraits légalement depuis votre console. Nintendo Switch, Nintendo Switch 2, Nintendo 64, Super Nintendo, Nintendo Entertainment System, Nintendo GameCube, Wii et Wii U sont des marques déposées de Nintendo Co., Ltd.
