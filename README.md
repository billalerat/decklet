# Decklet

Alternative open source, légère et modulaire à Elgato Stream Deck.
Cœur en Rust (Tauri 2), interface en React, TypeScript et Tailwind.

## Installer

`npm run build` crée l'installateur dans `src-tauri/target/release/bundle/nsis/`. Il installe Decklet pour l'utilisateur
Windows, sans droits d'administrateur, et garde les touches d'une version précédente.

Première fois : **Réglages** pour choisir l'écran du deck, puis glisser une action sur une case. Sans touche sélectionnée,
le panneau de droite règle la page et les applications qui affichent le profil.

## Commandes

Prérequis pour développer : Node 22+, Rust stable et, sous Windows, les outils de compilation C++ de Visual Studio.

| Commande | Rôle |
| --- | --- |
| `npm install` | Installe les dépendances de l'interface |
| `npm run dev` | Lance l'application avec rechargement à chaud |
| `npm run build` | Compile l'application et son installateur |
| `npm run clean` | Efface les fichiers de compilation, sauf les installateurs. `npm run build` le fait seul au-delà de 8 Go |
| `npm run icons` | Met à jour le catalogue d'icônes libres (`library/icons.zip`) |
| `npm run typecheck` | Vérifie les types de l'interface |
| `npm test` | Tests du cœur Rust |
| `npm run test:e2e` | Compile, puis pilote la vraie application (Windows), avec de vrais touchers |

## Organisation

```
src-tauri/src/
  model.rs     données, commandes et événements
  core.rs      état, appuis de touches, enregistrement ; ne dépend d'aucune fenêtre
  press.rs     appui, double appui, appui long
  store/       profils, pages, dossiers, touches → JSON
    history.rs   annuler, rétablir, copier, coller
  timers.rs    minuteurs et chronomètres
  auto_profile.rs  profil selon l'application au premier plan
  elgato.rs    lecture des profils et des touches du logiciel Elgato
  imports.rs   ce que l'éditeur peut importer
  actions/     actions natives
  server.rs    HTTP + WebSocket du deck virtuel
  discord/     pilotage local de Discord
    ipc.rs       canal local et messages
    oauth.rs     accord de l'utilisateur (PKCE, sans mot de passe d'application)
    vault.rs     jetons chiffrés pour l'utilisateur Windows
    icons.rs     ce que montrent les touches
    picker.rs    choix d'un écran dans la fenêtre de partage
  plugins/     hôte de plugins Stream Deck
    manifest.rs  lecture de manifest.json, images, traductions
    mod.rs       protocole du SDK, états, Property Inspectors
    process.rs   lancement et arrêt des programmes
    server.rs    WebSocket et fichiers donnés aux plugins
    install.rs   paquets .streamDeckPlugin
  lib.rs       fenêtres, icône près de l'horloge et commandes Tauri
  deck_window.rs  fenêtre du deck : ordinaire, ou plein écran sur l'écran choisi
  touch.rs     toucher natif du deck (Windows)
  library/     bibliothèque d'icônes
    mod.rs       catalogue : icônes libres et packs de l'utilisateur
    search.rs    recherche, avec le dictionnaire `french.txt`
    packs.rs     `.streamDeckIconPack`, `.sdIconPack`, `.streamDeckAction`, dossiers d'images
  pc/          son, musique et capteurs du PC
    mod.rs       surveillance, seulement pour ce que montrent les touches du profil
    keys.rs      ce que ces touches affichent et font
    audio.rs     volumes et périphériques (Core Audio)
    media.rs     musique en cours, comme Windows la montre au-dessus du volume
    sensors.rs   processeur, mémoire, disques, réseau, carte NVIDIA (NVML)
    helper.rs    lu en administrateur : processeur (PawnIO), images par seconde
    frames.rs    images par seconde d'un jeu, annoncées par Windows (ETW)
    hwinfo.rs    capteurs partagés par HWiNFO
    readings.rs  un capteur, et comment sa valeur s'écrit
    monitor.rs   touche « État du PC » et tableau de bord
    fake.rs      faux PC pour les tests, absent de la version finale
  pictures.rs  style d'une image, icône d'un programme
  screens.rs   écrans du PC, et lequel est tactile
  preferences.rs  réglages de l'application
  startup.rs   lancement avec Windows
src/shared/    types partagés de l'interface
src/renderer/  éditeur et page du deck virtuel
plugins/       plugins livrés avec l'application, dont l'exemple « Compteur »
```

Pour ajouter une action native : `actions/builtin.rs`, un module dans `actions/`,
`src/shared/actions.ts`, puis son formulaire dans `action-settings.tsx`.

## Écran tactile

**Réglages**, puis **Écran du deck** : le deck remplit cet écran, revient au prochain démarrage, et suit l'écran s'il est
débranché puis rebranché. Un doigt appuie, glisser change de page, plusieurs doigts appuient sur plusieurs touches.

Windows transforme d'habitude un toucher en souris : le curseur saute sous le doigt et sort du jeu en cours. Une fenêtre
invisible, posée sur la page du deck (`touch.rs`), reçoit donc les doigts avant lui et les transmet à la page. Elle ne
prend jamais le focus. Le deck porte la marque `DeckletDeck` : [TouchIsole](docs/plan.md) la reconnaît et lui laisse la place.

Fermer l'éditeur laisse Decklet près de l'horloge. Clic droit sur l'icône, puis **Quitter**, pour tout arrêter.

## Apparence

Look « Console » : touches moulées, voyant d'état, barre latérale avec l'heure, les pages et les profils. L'éditeur montre
le deck aux proportions de l'écran choisi, avec les mêmes composants (`src/renderer/src/components`).

- `styles.css` mesure tout avec `--u`, un pixel d'un deck de 1024 × 600, et `--k`, un centième d'une case.
- Une action intégrée décrit sa touche avec un dessin, un voyant (`off`, `on`, `alert`) et une seconde ligne : voir `Display` dans `model.rs`.
- Une touche peut couvrir plusieurs cases (`size`). Deux touches ne se recouvrent jamais.

## Icônes

La recherche comprend le français (« épée » trouve « sword ») grâce à `library/french.txt`, à compléter librement.

- **Dessins** et **Logos** sont livrés avec Decklet. Les logos dont la licence interdit la redistribution sont écartés par `scripts/icons.mjs`.
- **Mes packs** lit les dossiers choisis par l'utilisateur, là où ils sont, ainsi que les packs installés par le logiciel d'Elgato.
  Rien n'en est jamais copié dans l'installateur : la plupart de leurs licences l'interdisent.
- Une icône choisie est copiée dans `config/images`. Un dessin d'une seule couleur prend celle du texte de la touche
  (`ink`), une image détourée est posée sur le plastique (`cutout`), une image pleine remplit la touche (`tile`).

## Son, musique et état du PC

- **Curseurs de volume** : tout le PC, le micro, une application, ou celle au premier plan (le jeu en cours). Glisser règle
  le volume, toucher le nom coupe le son. Aussi pour un ami sur Discord (100 % au milieu), choisi ou le premier du salon.
- **Sortie audio** : Windows n'a pas de fonction documentée pour en changer. `audio.rs` utilise celle dont se servent tous
  les outils de ce genre, inchangée depuis Windows 7. Un appareil USB qui change de prise ou de mode (UAC 1, UAC 2) reçoit
  un autre identifiant et un autre numéro : `find_device` le retrouve par son nom.
- **Musique en cours** : Apple Music, Spotify, navigateurs, tout ce qui se déclare à Windows.
- **État du PC** : un capteur au choix, quatre jauges, ou un tableau de bord avec des vumètres (3 × 2 cases au moins).
  Charge et fréquence du processeur, mémoire, disques, réseau et carte NVIDIA sont lus sans pilote ni droits d'administrateur.
- **Température et puissance du processeur** (Intel) : seul un administrateur peut les lire, avec le pilote libre
  [PawnIO](https://pawnio.eu), installé à part. Decklet reste un programme ordinaire. Le bouton **Activer** copie Decklet dans
  « Program Files » et crée la tâche planifiée « Decklet capteurs », qui ne fait que cela : à chaque demande, elle lit quelques
  registres et laisse deux nombres dans une mémoire que personne d'autre ne peut écrire (`helper.rs`). **Arrêter** enlève
  tout. Si Decklet est désinstallé sans l'avoir fait, la tâche s'efface seule au démarrage suivant du PC.
- **Images par seconde** : **Réglages**, puis « Images par seconde sous l'heure ». La même tâche écoute ce que Windows
  annonce pour chaque image (ETW, fournisseur DXGI) : rien n'entre dans le jeu. « 1 % low » est la moyenne du centième
  d'images le plus lent, sur 30 secondes. Les jeux Direct3D 10, 11 et 12 sont comptés, pas ceux en OpenGL ou en Vulkan pur.
  Personne ne demande : la tâche dort, et n'écoute plus.
- **HWiNFO** apporte tous les autres capteurs, tant qu'il est ouvert. `hwinfo.rs` lit les deux partages
  décrits dans son manuel : « Shared Memory Support » (tout, 12 heures dans la version gratuite) ou « HWiNFO Gadget » (les
  capteurs cochés). Une touche retient un capteur par son nom : elle marche avec l'un comme avec l'autre.

Une touche vivante décrit ce qu'elle montre avec `Widget` (`model.rs`), dessiné par `components/widgets.tsx`. Les gestes
sont dans `deck/use-deck-gestures.ts` : `data-slider` pour un curseur, `data-button` pour un bouton dans une touche.
Les tests ne touchent jamais au vrai son : `DECKLET_FAKE_PC=1`.

## Touches avancées

- **Appui, double appui, appui long** : `press.rs` n'attend que pour les touches qui ont un autre geste, les autres agissent
  tout de suite. Pour les actions intégrées seulement.
- **Multi-action** : à la suite (avec une pause réglable), une par appui, ou au hasard. Deux suites ne se mélangent jamais.
- **Touche épinglée** : elle reste sur sa page (`pinned`) et s'affiche sur les autres là où sa place est libre. `visible_keys`
  (Rust) et `visibleKeys` (TypeScript) font le même calcul.
- **Profil automatique** : chaque profil a sa liste d'applications. Seul un changement d'application compte : l'utilisateur
  peut choisir un autre profil pendant un jeu et le garder. Dans un même profil, chaque application peut afficher sa page.
- **Import Elgato** : profils et touches des versions 6 à 8, et profils présents sur le PC. Les actions sans équivalent sont
  gardées telles quelles : elles marchent si leur plugin est installé.

## Plugins Stream Deck

Decklet lance les plugins faits pour le SDK officiel : Node.js (Node 20+ doit être installé), programmes
Windows et anciennes pages HTML. Bouton **Plugins**, puis **Installer un plugin** (`.streamDeckPlugin`),
ou copie d'un dossier `*.sdPlugin` dans `%APPDATA%\Decklet\plugins`.

Pris en charge : `registerPlugin`, `registerPropertyInspector`, `willAppear`, `willDisappear`, `keyDown`,
`keyUp`, `titleParametersDidChange`, `deviceDidConnect`, `deviceDidChange`, `propertyInspectorDidAppear`,
`propertyInspectorDidDisappear`, `setTitle`, `setImage`, `setState`, `showOk`, `showAlert`, `openUrl`,
`logMessage`, `setSettings`, `getSettings`, `setGlobalSettings`, `getGlobalSettings`, `setResources`,
`getResources`, `sendToPlugin`, `sendToPropertyInspector`.

Pas encore : molettes et écrans tactiles, plugins dans une multi-action, `switchToProfile`, `applicationDidLaunch`,
`systemDidWakeUp`, liens `streamdeck://`. Les plugins du Marketplace protégés par DRM ne marchent que dans
le logiciel d'Elgato.

Chaque plugin a son journal dans `%APPDATA%\Decklet\logs`.

## Discord

Actions intégrées : micro, son, salon vocal, volume, volume d'une personne, mode de voix, périphérique audio,
partage d'écran, caméra, soundboard. Ces trois dernières utilisent des commandes que Discord ne documente pas
(voir [Discord Userdoccers](https://discord-userdoccers.pages.dev/topics/rpc)) : elles peuvent cesser de marcher. Decklet parle à
l'application Discord ouverte sur le même PC. Discord réserve ce pilotage au propriétaire (et aux testeurs) d'une
application déclarée sur son portail : chaque utilisateur crée donc la sienne, une fois. L'assistant s'ouvre avec
le bouton **Connecter Discord** des réglages d'une touche Discord.

Réglages de l'application, page OAuth2 : **Public Client** activé, `http://localhost` dans **Redirects**.

Discord annule les réglages de voix faits par une application quand elle se ferme.

Le partage direct d'un écran (Windows) n'a pas de commande chez Discord : `discord/picker.rs` choisit l'écran dans sa
fenêtre de partage par l'accessibilité de Windows. Il la reconnaît à sa forme, sans dépendre de la langue.

## Données

Sous Windows : `%APPDATA%\Decklet\config` (`settings.json`, `profiles/`, `images/`, `plugin-settings/`, `discord.json`).
La variable `DECKLET_HOME` permet de choisir un autre dossier.
Un profil ajouté à la main dans `profiles/` apparaît au démarrage suivant, après les autres.
Un fichier au contenu invalide est renommé en `.invalid-<date>`, jamais écrasé.
Les réglages des actions sont enregistrés en clair, y compris les en-têtes HTTP.

## Avancement

- [x] Grille, profils, pages, deck virtuel
- [x] Actions natives, dossiers
- [x] Plugins Stream Deck SDK, Discord

La suite est dans [docs/plan.md](docs/plan.md) :

- [x] Étape 1 : écran tactile
- [x] Étape 2 : look « Console »
- [x] Étape 3 : bibliothèque d'icônes
- [x] Étape 4 : son, musique, état du PC
- [x] Étape 5 : touches avancées
- [ ] Étape 6 : profils sur mesure et version 1.0.0 (à valider)

## Crédits

Lecture des processeurs Intel : module `IntelMSR` de [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules), non modifié (licence LGPL 2.1, voir `src-tauri/pawnio`).

Icônes : [Lucide](https://lucide.dev) (licence ISC) et [Simple Icons](https://simpleicons.org) (CC0). Les logos sont des marques de leurs propriétaires. Police : [Archivo](https://fonts.google.com/specimen/Archivo) (licence OFL 1.1).
