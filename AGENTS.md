# Rexuiz

## Cible du portage

- Porter progressivement les règles QuakeC et le moteur DarkPlacesRM vers
  Rust. Linux Mint 22.3 x86_64 est la plateforme de validation prioritaire.
- `origin` pointe vers `gustavozamboni/rexuiz` et `upstream` vers
  `kasymovga/rexuiz`. Préserver le travail local et les révisions des
  sous-modules. Demander l’accord avant une fusion, un rebase ou un push.
- `rust-game/` contient les règles du jeu et `rust-engine/` les premières
  fonctions du moteur. `1vs1/` et `DarkPlacesRM/` restent les références de
  comportement pendant le portage.

## Commenter et préserver la personnalisation

- Documenter chaque interface Rust exportée, avec ses unités, ses codes de
  retour, ses entrées facultatives et les garanties de mémoire à la frontière C.
- Commenter les priorités entre règles, les valeurs sentinelles, les arrondis
  hérités et tout comportement de compatibilité qui ne se lit pas dans le code.
- Conserver les cvars, scripts, PK3, traductions et hooks de mode existants.
  Documenter les nouveaux réglages, leurs valeurs par défaut et la façon de
  désactiver une règle Rust indépendamment des autres pendant la transition.
- Passer les paramètres et l’état du jeu aux fonctions Rust. Garder les effets
  de bord et les décisions configurables distincts des calculs testables.

## Validation

- Sur Linux, macOS et Windows, utiliser `cargo test --workspace --locked`
  et `cargo build --workspace --release --locked`. Sur Linux, compléter avec
  `make -C rust-game check` pour vérifier l’interface C.
- Choisir une bibliothèque Rust correspondant au système et à l’architecture
  du processus DarkPlacesRM. Garder les tailles et l’alignement de l’interface
  C compatibles entre les plateformes. Distinguer une validation native d’une
  compilation croisée dans le compte rendu.
- Pour une règle migrée, vérifier le résultat de référence, un cas limite, le
  mode comparaison et le mode Rust. Vérifier le retour au chemin historique
  lorsque le module manque ou que son résultat est invalide.
- Pour un changement du moteur, vérifier un cas réel en plus des tests
  unitaires, par exemple le chargement d’une carte depuis un PK3 personnalisé.
- Construire les sources du jeu et du moteur dans un espace isolé. Le Makefile
  principal télécharge des fichiers et produit des artefacts dans les sources.
  Garder les binaires et les données de test générées hors des changements Git.
- Utiliser un profil temporaire et un serveur en boucle locale pour les essais.
  Indiquer les tests réalisés et les validations encore en attente.
