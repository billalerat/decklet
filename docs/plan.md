# Decklet : le plan validé

Décisions prises avec l'utilisateur le 22 décembre 2026. Une étape à la fois : elle est vérifiée, il l'essaie, il valide, puis on passe à la suivante.

## But

Le meilleur Stream Deck pour **son** écran tactile : `JRP7006H`, 1024 × 600, à droite de l'écran principal. Un appui ne doit jamais déplacer la souris ni prendre le focus du jeu en cours.

## Étapes

- [x] **1. Écran tactile** : Git, deck en plein écran mémorisé et rouvert au démarrage, toucher natif, glisser entre les pages, icône près de l'horloge, lancement avec Windows.
- [x] **2. Nouveau look « Console »** pour le deck et l'éditeur (maquette : `docs/maquettes/directions.html`, direction B). Touches larges, barre latérale avec l'heure, les pages et les profils.
- [x] **3. Bibliothèque d'icônes** avec recherche en français : Lucide, Simple Icons, packs de `D:\icon`, icône des programmes, icônes des pages.
- [x] **4. Son, musique, PC** : volume du PC et par application (curseurs au doigt), changer de sortie audio, Apple Music, état du PC.
- [x] **5. Touches avancées** : multi-actions, appui long et double, minuteur, profil automatique selon l'application, touche épinglée sur toutes les pages, copier/coller, annuler, import `.streamDeckProfile` et `.streamDeckAction`, curseur pour le volume d'un ami sur Discord.
- [ ] **6. Profils** : Accueil, Jeux en ligne, Helldivers 2 (avec les stratagèmes), Jeux solo, Vidéo (Nuvio, Stremio, PotPlayer), Travail (Chrome, VS Code, RStudio). README et installateur 1.0.0. *À valider.*

## Choix de l'utilisateur

- Direction visuelle : **Console** (touches moulées, voyant d'état, curseurs de table de mixage).
- Retenus parmi les idées en plus : curseurs au doigt, touche épinglée, sortie audio d'un appui.
- Profils acceptés, stratagèmes Helldivers compris. Ses touches existantes ne sont jamais effacées.
- TouchIsole peut être modifié pour laisser le toucher à Decklet ; l'original est gardé dans `TouchIsole\sauvegarde-avant-decklet`.
- Le micro est toujours à la même place, dans tous les profils : à gauche des curseurs, en bas.
- Pas d'OBS : l'utilisateur n'en a pas besoin (23 décembre 2026).

## Limites

- Les packs d'icônes de `D:\icon` restent sur son PC : plusieurs licences interdisent de les redistribuer, donc jamais dans l'installateur.
- Dans les jeux en ligne autres qu'Helldivers 2, aucune touche qui joue à sa place.
- OpenDeck (GPL-3.0) : des idées, pas de code. Rien de propriétaire venant d'Elgato.
- Pas d'effort sur l'accès depuis un téléphone. Aucune action dans son vrai Discord sans son accord.
